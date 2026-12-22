use std::collections::{BTreeMap, HashMap, HashSet, btree_map::Entry};

use percent_encoding::percent_decode_str;

use super::{
    archive::Archive,
    html::{Page, read_page},
    outline::{Notes, Passage, to_block},
    xml::{Node, walk},
};
use crate::{
    assemble::skip_reason,
    error::IngestError,
    limits::Limits,
    model::{Block, BlockKind, Cover, RawDoc},
    normalize::{clean, decode},
};

/// Longest file path to accept. Real ones are far shorter, and every page's path starts with a copy
/// of the package's folder.
const MAX_PATH_BYTES: usize = 1024;

/// Reads an EPUB 2 or 3 book.
pub fn parse_epub(bytes: &[u8], limits: &Limits) -> Result<RawDoc, IngestError> {
    let mut archive = Archive::open(bytes, limits)?;
    let package_path = find_package(&mut archive, limits)?;
    let package = archive
        .read(&package_path)?
        .ok_or_else(|| IngestError::Malformed(format!("{package_path} is missing")))?;
    let package = read_package(&package, &package_path, limits)?;
    refuse_if_protected(&mut archive, &package, limits)?;

    // Pages are referred to by their place in the spine from here on.
    let numbers: PageNumbers = (0..)
        .zip(&package.spine)
        .map(|(number, item)| (item.path.as_str(), number))
        .collect();
    let mut notes = Notes::new();
    let mut pages = Vec::new();
    for (number, item) in (0..).zip(&package.spine) {
        let Some(xhtml) = archive.read(&item.path)? else {
            continue;
        };
        let mut page = read_page(&decode(&xhtml));
        for (id, note) in page.notes.drain() {
            notes.insert(format!("{number}#{id}"), note);
        }
        for citation in page.passages.iter_mut().flat_map(|p| &mut p.citations) {
            let target = resolve(&item.path, &citation.note);
            if let Some(number) = numbers.get(target.path.as_str()) {
                citation.note = format!("{number}#{}", target.fragment.unwrap_or_default());
            }
        }
        if item.is_read_in_order {
            pages.push((number, page));
        }
    }

    let contents = read_contents(&mut archive, &package, &numbers, limits)?;
    let blocks = to_blocks(pages, contents, &mut notes);
    Ok(RawDoc {
        title: package.title,
        // A cover that can't be read is no reason to refuse the book.
        cover: package
            .cover
            .and_then(|path| archive.read(&path).ok().flatten())
            .and_then(to_cover),
        blocks,
    })
}

fn find_package(archive: &mut Archive, limits: &Limits) -> Result<String, IngestError> {
    let missing = || IngestError::Malformed("the book doesn't say where its contents are".into());
    let container = archive
        .read("META-INF/container.xml")?
        .ok_or_else(missing)?;
    let mut path = None;
    walk(&container, limits, |node| {
        if let Node::Open(element) = node
            && element.name() == "rootfile"
            && path.is_none()
        {
            path = element.attr("full-path");
        }
    })?;
    path.filter(|path| path.len() <= MAX_PATH_BYTES)
        .ok_or_else(missing)
}

/// Where each page comes in the spine, by path.
type PageNumbers<'a> = HashMap<&'a str, usize>;

/// What the package file says about the book. All paths are relative to the archive's root.
struct Package {
    title: Option<String>,
    spine: Vec<SpineItem>,
    cover: Option<String>,
    /// The table of contents of EPUB 3.
    nav: Option<String>,
    /// The table of contents of EPUB 2.
    ncx: Option<String>,
}

struct SpineItem {
    path: String,
    /// False for pages only reached through links, like a page of notes.
    is_read_in_order: bool,
}

struct ManifestItem {
    path: String,
    media_type: String,
}

fn read_package(xml: &[u8], package_path: &str, limits: &Limits) -> Result<Package, IngestError> {
    let mut title = String::new();
    let mut in_title = false;
    let mut manifest: HashMap<String, ManifestItem> = HashMap::new();
    let mut spine = Vec::new();
    let mut cover = None;
    let mut cover_id = None;
    let mut nav = None;

    walk(xml, limits, |node| match node {
        Node::Open(element) => match element.name() {
            "title" => in_title = title.is_empty(),
            "meta" if element.attr("name").as_deref() == Some("cover") => {
                cover_id = element.attr("content");
            }
            "item" => {
                let (Some(id), Some(href)) = (element.attr("id"), element.attr("href")) else {
                    return;
                };
                if manifest.len() >= limits.max_archive_entries {
                    return;
                }
                let path = resolve(package_path, &href).path;
                for property in element.attr("properties").unwrap_or_default().split(' ') {
                    match property {
                        "cover-image" => cover = Some(path.clone()),
                        "nav" => nav = Some(path.clone()),
                        _ => {}
                    }
                }
                let media_type = element.attr("media-type").unwrap_or_default();
                manifest.insert(id, ManifestItem { path, media_type });
            }
            "itemref" => spine.push((
                element.attr("idref").unwrap_or_default(),
                element.attr("linear").as_deref() != Some("no"),
            )),
            _ => {}
        },
        Node::Text(text) if in_title => title.push_str(text),
        Node::Text(_) => {}
        Node::Close(_) => in_title = false,
    })?;

    let mut listed = HashSet::new();
    Ok(Package {
        title: Some(clean(&title)).filter(|title| !title.is_empty()),
        spine: spine
            .into_iter()
            .filter_map(|(id, is_read_in_order)| {
                let item = manifest.get(&id)?;
                let is_new = item.media_type.contains("html") && listed.insert(&item.path);
                is_new.then(|| SpineItem {
                    path: item.path.clone(),
                    is_read_in_order,
                })
            })
            .collect(),
        cover: cover.or_else(|| Some(manifest.get(&cover_id?)?.path.clone())),
        nav,
        ncx: manifest
            .values()
            .find(|item| item.media_type == "application/x-dtbncx+xml")
            .map(|item| item.path.clone()),
    })
}

/// Books often scramble their fonts, which is harmless. Encrypted pages mean the text is locked.
fn refuse_if_protected(
    archive: &mut Archive,
    package: &Package,
    limits: &Limits,
) -> Result<(), IngestError> {
    let Some(xml) = archive.read("META-INF/encryption.xml")? else {
        return Ok(());
    };
    let pages: HashSet<&str> = package
        .spine
        .iter()
        .map(|item| item.path.as_str())
        .collect();
    let mut is_protected = false;
    walk(&xml, limits, |node| {
        if let Node::Open(element) = node
            && element.name() == "CipherReference"
            && let Some(uri) = element.attr("URI")
        {
            is_protected |= pages.contains(resolve("", &uri).path.as_str());
        }
    })?;
    if is_protected {
        return Err(IngestError::Protected);
    }
    Ok(())
}

/// A line in the book's table of contents.
struct ContentsEntry {
    title: String,
    page: usize,
    fragment: Option<String>,
    depth: usize,
}

/// Collects table of contents entries that lead to a page of the book.
struct Contents<'a> {
    path: &'a str,
    pages: &'a PageNumbers<'a>,
    entries: Vec<ContentsEntry>,
}

impl Contents<'_> {
    fn add(&mut self, title: &str, href: &str, depth: usize) {
        let title = one_line(title);
        let target = resolve(self.path, href);
        if let Some(&page) = self.pages.get(target.path.as_str())
            && !title.is_empty()
        {
            self.entries.push(ContentsEntry {
                title,
                page,
                fragment: target.fragment,
                depth,
            });
        }
    }
}

type ContentsReader = fn(xml: &[u8], contents: &mut Contents, limits: &Limits);

fn read_contents(
    archive: &mut Archive,
    package: &Package,
    pages: &PageNumbers,
    limits: &Limits,
) -> Result<Vec<ContentsEntry>, IngestError> {
    let sources: [(_, ContentsReader); 2] = [(&package.nav, read_nav), (&package.ncx, read_ncx)];
    for (path, read) in sources {
        let Some(path) = path else { continue };
        let Some(xml) = archive.read(path)? else {
            continue;
        };
        let mut contents = Contents {
            path,
            pages,
            entries: Vec::new(),
        };
        read(&xml, &mut contents, limits);
        if !contents.entries.is_empty() {
            return Ok(contents.entries);
        }
    }
    Ok(Vec::new())
}

fn read_nav(xml: &[u8], contents: &mut Contents, limits: &Limits) {
    let mut in_contents = false;
    let mut depth = 0;
    let mut link: Option<(String, String)> = None;

    // Whatever was read before an error is still useful, and chapters can be named without it.
    let _ = walk(xml, limits, |node| match node {
        Node::Open(element) => match element.name() {
            "nav" => {
                let kinds = element.attr("type").unwrap_or_default();
                in_contents = kinds.split_whitespace().any(|kind| kind == "toc");
            }
            "ol" => depth += 1,
            "a" if in_contents => {
                link = element.attr("href").map(|href| (href, String::new()));
            }
            _ => {}
        },
        Node::Text(text) => {
            if let Some((_, title)) = &mut link {
                title.push_str(text);
            }
        }
        Node::Close("nav") => in_contents = false,
        Node::Close("ol") => depth -= 1,
        Node::Close("a") => {
            if let Some((href, title)) = link.take() {
                contents.add(&title, &href, depth);
            }
        }
        Node::Close(_) => {}
    });
}

fn read_ncx(xml: &[u8], contents: &mut Contents, limits: &Limits) {
    let mut depth = 0;
    let mut in_label = false;
    let mut title = String::new();

    let _ = walk(xml, limits, |node| match node {
        Node::Open(element) => match element.name() {
            "navPoint" => {
                depth += 1;
                title.clear();
            }
            "navLabel" => in_label = true,
            "content" if depth > 0 => {
                // Taking the label means only the first link of an entry counts. Copying a long
                // label for each of thousands of links would fill the memory.
                let title = std::mem::take(&mut title);
                contents.add(&title, &element.attr("src").unwrap_or_default(), depth);
            }
            _ => {}
        },
        Node::Text(text) if in_label => title.push_str(text),
        Node::Text(_) => {}
        Node::Close("navPoint") => depth -= 1,
        Node::Close("navLabel") => in_label = false,
        Node::Close(_) => {}
    });
}

fn one_line(text: &str) -> String {
    clean(&text.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// Titles of the chapters that start on a page, by the passage they start at.
type Starts = BTreeMap<usize, String>;

fn to_blocks(
    pages: Vec<(usize, Page)>,
    contents: Vec<ContentsEntry>,
    notes: &mut Notes,
) -> Vec<Block> {
    let has_contents = !contents.is_empty();
    let mut chapters = locate_chapters(&pages, contents);
    let mut blocks = Vec::new();
    let mut pages_read = 0;
    let mut in_skipped_chapter = false;
    // Title of a chapter whose first page has no text, like a full-page picture.
    let mut waiting_title = None;

    for (number, page) in pages {
        let mut starts = chapters.remove(&number).unwrap_or_default();
        if page.passages.is_empty() {
            waiting_title = starts.remove(&0).or(waiting_title);
            continue;
        }
        pages_read += 1;
        let waiting_title = waiting_title.take();
        if let Entry::Vacant(start) = starts.entry(0) {
            let heading = page.passages.first().filter(|first| first.level.is_some());
            if let Some(title) = waiting_title.or(heading.map(Passage::plain_text)) {
                start.insert(title);
            } else if !has_contents || page.skip.is_some() || in_skipped_chapter {
                start.insert(format!("Chapter {pages_read}"));
            }
            // Otherwise this file continues the chapter before it.
        }

        for (index, passage) in page.passages.into_iter().enumerate() {
            if let Some(title) = starts.remove(&index) {
                let skip = page.skip.filter(|_| index == 0);
                in_skipped_chapter = skip.or_else(|| skip_reason(&title)).is_some();
                blocks.push(Block::new(BlockKind::ChapterStart { title, skip }, ""));
            }
            let kind = match passage.level {
                Some(_) => BlockKind::Heading,
                None => BlockKind::Paragraph,
            };
            blocks.push(to_block(passage, kind, notes));
        }
    }
    blocks
}

/// Finds which passage each chapter starts at, by page number.
///
/// Anything listed that starts a file is a chapter. Entries that point into the middle of a file
/// may be mere sections, so they only count down to a certain level.
fn locate_chapters(
    pages: &[(usize, Page)],
    contents: Vec<ContentsEntry>,
) -> HashMap<usize, Starts> {
    let chapter_depth = find_chapter_depth(&contents);
    let pages: HashMap<usize, &Page> = pages.iter().map(|(number, page)| (*number, page)).collect();
    let mut chapters: HashMap<usize, Starts> = HashMap::new();
    for entry in contents {
        let Some(page) = pages.get(&entry.page) else {
            continue;
        };
        let index = entry
            .fragment
            .and_then(|id| page.anchors.get(&id).copied())
            .unwrap_or(0);
        if index == 0 || entry.depth <= chapter_depth {
            let starts = chapters.entry(entry.page).or_default();
            starts.entry(index).or_insert(entry.title);
        }
    }
    chapters
}

/// Chapters are on the first level that has several entries, since the level above often holds
/// nothing but the book's title. If that level divides the book into parts, they are one below.
fn find_chapter_depth(contents: &[ContentsEntry]) -> usize {
    let mut titles: BTreeMap<usize, Vec<&str>> = BTreeMap::new();
    for entry in contents {
        titles.entry(entry.depth).or_default().push(&entry.title);
    }
    let Some((depth, titles)) = titles.into_iter().find(|(_, titles)| titles.len() > 1) else {
        return usize::MAX;
    };
    let is_part = |title: &&str| {
        let word = title.split_whitespace().next().unwrap_or_default();
        ["part", "book", "volume"]
            .iter()
            .any(|part| word.eq_ignore_ascii_case(part))
    };
    // More than one, because a chapter may well be called "Part of the Family".
    if titles.into_iter().filter(is_part).count() > 1 {
        depth + 1
    } else {
        depth
    }
}

struct Target {
    path: String,
    fragment: Option<String>,
}

/// Follows a link found in the file `from`.
fn resolve(from: &str, href: &str) -> Target {
    let (path, fragment) = match href.split_once('#') {
        Some((path, fragment)) => (path, Some(percent_decode(fragment))),
        None => (href, None),
    };
    if path.is_empty() {
        return Target {
            path: from.to_owned(),
            fragment,
        };
    }
    let mut parts: Vec<&str> = from.split('/').collect();
    parts.pop();
    let path = percent_decode(path);
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    let mut path = parts.join("/");
    if path.len() > MAX_PATH_BYTES {
        // Matches no file.
        path.clear();
    }
    Target { path, fragment }
}

fn percent_decode(text: &str) -> String {
    percent_decode_str(text).decode_utf8_lossy().into_owned()
}

/// Accepts common picture formats only, going by content. A file's label can't be trusted, and an
/// SVG can carry scripts.
fn to_cover(bytes: Vec<u8>) -> Option<Cover> {
    let mime = match bytes.as_slice() {
        [0xFF, 0xD8, 0xFF, ..] => "image/jpeg",
        [0x89, b'P', b'N', b'G', ..] => "image/png",
        [b'G', b'I', b'F', b'8', ..] => "image/gif",
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => "image/webp",
        _ => return None,
    };
    Some(Cover {
        mime: mime.to_owned(),
        bytes,
    })
}
