use std::collections::HashMap;

use super::{
    archive::Archive,
    outline::{Collector, Suspended, outline},
    xml::{Element, Node, walk},
};
use crate::{error::IngestError, limits::Limits, model::RawDoc, normalize::clean};

/// How far to follow styles that build on other styles. A damaged file can make them go in circles.
const MAX_STYLE_ANCESTORS: usize = 10;

/// What each style id means. Word translates the ids, but not the names behind them.
type Styles = HashMap<String, Style>;

/// Recognizes the main text of a Word document. Some versions of Office number the file.
pub(crate) fn is_main_part(path: &str) -> bool {
    path.strip_prefix("word/document")
        .and_then(|rest| rest.strip_suffix(".xml"))
        .is_some_and(|number| number.chars().all(|c| c.is_ascii_digit()))
}

/// Reads a Word document. Chapters come from heading styles.
pub fn parse_docx(bytes: &[u8], limits: &Limits) -> Result<RawDoc, IngestError> {
    let mut archive = Archive::open(bytes, limits)?;
    let document = archive
        .find(is_main_part)
        .map(|path| archive.read(&path))
        .transpose()?
        .flatten()
        .ok_or_else(|| IngestError::Malformed("the main text is missing".into()))?;
    let styles = match archive.read("word/styles.xml")? {
        Some(xml) => read_styles(&xml, limits)?,
        None => Styles::new(),
    };

    let mut reader = Reader::new(&styles);
    for notes in ["word/footnotes.xml", "word/endnotes.xml"] {
        if let Some(xml) = archive.read(notes)? {
            walk(&xml, limits, |node| reader.visit(node))?;
        }
    }
    walk(&document, limits, |node| reader.visit(node))?;

    let Reader { mut out, title, .. } = reader;
    let (title, blocks) = outline(title, out.passages, &mut out.notes);
    let title_in_properties = || {
        let xml = archive.read("docProps/core.xml").ok()??;
        read_title(&xml, limits)
    };
    Ok(RawDoc {
        title: title.or_else(title_in_properties),
        blocks,
        cover: None,
    })
}

#[derive(Default)]
struct StyleDefinition {
    style: Option<Style>,
    based_on: Option<String>,
}

fn read_styles(xml: &[u8], limits: &Limits) -> Result<Styles, IngestError> {
    let mut definitions: HashMap<String, StyleDefinition> = HashMap::new();
    let mut id = String::new();
    let mut current = StyleDefinition::default();
    walk(xml, limits, |node| {
        let element = match node {
            Node::Open(element) => element,
            Node::Close("style") => {
                definitions.insert(std::mem::take(&mut id), std::mem::take(&mut current));
                return;
            }
            _ => return,
        };
        let value = || element.attr("val").unwrap_or_default();
        match element.name() {
            "style" => id = element.attr("styleId").unwrap_or_default(),
            "name" => current.style = Style::from_name(&value()),
            "basedOn" => current.based_on = Some(value()),
            "outlineLvl" => {
                // Counts from 0, and 9 stands for body text.
                let level = value().parse().ok().filter(|&level: &u8| level < 9);
                let heading = level.map(|level| Style::Heading(level + 1));
                current.style = current.style.or(heading);
            }
            _ => {}
        }
    })?;

    let resolve = |id: &String| {
        let mut definition = definitions.get(id)?;
        for _ in 0..MAX_STYLE_ANCESTORS {
            if definition.style.is_some() {
                break;
            }
            definition = definitions.get(definition.based_on.as_ref()?)?;
        }
        definition.style
    };
    Ok(definitions
        .keys()
        .map(|id| (id.clone(), resolve(id).unwrap_or(Style::Body)))
        .collect())
}

/// Reads the title from the file's properties. The document is fine without them, so damage there
/// is ignored.
fn read_title(xml: &[u8], limits: &Limits) -> Option<String> {
    let mut title = String::new();
    let mut in_title = false;
    walk(xml, limits, |node| match node {
        Node::Open(element) => in_title = element.name() == "title",
        Node::Text(text) if in_title => title.push_str(text),
        Node::Text(_) => {}
        Node::Close(_) => in_title = false,
    })
    .ok()?;
    Some(clean(&title)).filter(|title| !title.is_empty())
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Style {
    Body,
    Title,
    Heading(u8),
    /// A line of the table of contents that Word generates.
    Contents,
}

impl Style {
    /// Recognizes Word's own styles, by name ("heading 1") or by their usual id ("Heading1").
    fn from_name(name: &str) -> Option<Self> {
        let name = name.replace(' ', "").to_lowercase();
        if name == "title" {
            Some(Self::Title)
        } else if name.starts_with("toc") {
            Some(Self::Contents)
        } else {
            let level = name.strip_prefix("heading")?.parse().ok()?;
            Some(Self::Heading(level))
        }
    }
}

struct Reader<'a> {
    styles: &'a Styles,
    out: Collector,
    title: Option<String>,
    style: Style,
    in_text: bool,
    is_hidden: bool,
    in_contents: bool,
    /// Paragraphs interrupted by the text boxes anchored in them.
    interrupted: Vec<(Suspended, Style)>,
    /// How many elements deep we are inside something that isn't read aloud.
    skipped: usize,
}

impl<'a> Reader<'a> {
    fn new(styles: &'a Styles) -> Self {
        Self {
            styles,
            out: Collector::default(),
            title: None,
            style: Style::Body,
            in_text: false,
            is_hidden: false,
            in_contents: false,
            interrupted: Vec::new(),
            skipped: 0,
        }
    }

    fn visit(&mut self, node: Node) {
        match node {
            Node::Open(_) if self.skipped > 0 => self.skipped += 1,
            Node::Close(_) if self.skipped > 0 => self.skipped -= 1,
            Node::Text(_) if self.skipped > 0 => {}
            Node::Open(element) => self.open(element),
            Node::Text(text) => {
                if self.in_text && !self.is_hidden && self.style != Style::Contents {
                    self.out.push_text(text);
                }
            }
            Node::Close(name) => self.close(name),
        }
    }

    fn open(&mut self, element: &Element) {
        match element.name() {
            // Text boxes are stored twice, the second time for old versions of Word. Moved text
            // is kept in its old place as well, and changed formatting next to the new one.
            "Fallback" | "moveFrom" | "pPrChange" | "rPrChange" => self.skipped = 1,
            "docPartGallery" => {
                self.in_contents = element.attr("val").as_deref() == Some("Table of Contents");
            }
            "sdtContent" if self.in_contents => {
                self.in_contents = false;
                self.skipped = 1;
            }
            "txbxContent" => {
                let style = std::mem::replace(&mut self.style, Style::Body);
                self.interrupted.push((self.out.suspend(), style));
            }
            "r" => self.is_hidden = false,
            "vanish" => {
                self.is_hidden = !matches!(element.attr("val").as_deref(), Some("0" | "false"));
            }
            "p" => self.end_paragraph(),
            "pStyle" => self.set_style(&element.attr("val").unwrap_or_default()),
            "t" => self.in_text = true,
            "tab" | "br" | "cr" => self.out.push_text(" "),
            "noBreakHyphen" => self.out.push_text("-"),
            "footnoteReference" => self.cite("footnote", element),
            "endnoteReference" => self.cite("endnote", element),
            name @ ("footnote" | "endnote") => {
                // The lines that separate notes from the page are stored as notes themselves.
                let is_note = element.attr("type").is_none_or(|kind| kind == "normal");
                match element.attr("id") {
                    Some(id) if is_note => self.out.start_note(&format!("{name} {id}")),
                    _ => self.skipped = 1,
                }
            }
            _ => {}
        }
    }

    fn close(&mut self, name: &str) {
        match name {
            "t" => self.in_text = false,
            "p" => self.end_paragraph(),
            "txbxContent" => {
                if let Some((paragraph, style)) = self.interrupted.pop() {
                    self.out.resume(paragraph);
                    self.style = style;
                }
            }
            "footnote" | "endnote" => self.out.end_note(),
            _ => {}
        }
    }

    fn cite(&mut self, kind: &str, element: &Element) {
        if let Some(id) = element.attr("id") {
            self.out.cite(&format!("{kind} {id}"), "");
        }
    }

    fn set_style(&mut self, id: &str) {
        self.style = match self.styles.get(id) {
            Some(style) => *style,
            None => Style::from_name(id).unwrap_or(Style::Body),
        };
        if let Style::Heading(level) = self.style {
            self.out.start_heading(level);
        }
    }

    fn end_paragraph(&mut self) {
        let before = self.out.passages.len();
        self.out.end_passage();
        let is_title = self.style == Style::Title && self.title.is_none();
        if is_title && self.out.passages.len() > before {
            self.title = self.out.passages.pop().map(|passage| passage.plain_text());
        }
        self.style = Style::Body;
    }
}
