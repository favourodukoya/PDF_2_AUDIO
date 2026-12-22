use quick_xml::{
    XmlVersion,
    escape::resolve_xml_entity,
    events::{BytesStart, Event},
    reader::Reader,
};

use crate::{error::IngestError, limits::Limits, normalize::decode};

/// One step through an XML document. Names come without their namespace prefix.
pub enum Node<'a> {
    Open(&'a Element<'a>),
    Text(&'a str),
    Close(&'a str),
}

pub struct Element<'a>(BytesStart<'a>);

impl Element<'_> {
    pub fn name(&self) -> &str {
        self.0.local_name().into_inner()
    }

    pub fn attr(&self, name: &str) -> Option<String> {
        // Without the duplicate check, whose cost grows with the square of the attribute count.
        let mut attributes = self.0.attributes();
        attributes
            .with_checks(false)
            .flatten()
            .find(|attribute| attribute.key.local_name().into_inner() == name)
            .map(|attribute| {
                attribute
                    .normalized_value(XmlVersion::Implicit1_0)
                    .unwrap_or_else(|_| attribute.value.clone())
                    .into_owned()
            })
    }
}

/// Visits every element and piece of text in order. Entities declared by the document itself are
/// never expanded, which rules out both "billion laughs" files and reading outside the document.
pub fn walk(xml: &[u8], limits: &Limits, mut visit: impl FnMut(Node)) -> Result<(), IngestError> {
    let xml = decode(xml);
    let mut reader = Reader::from_str(&xml);
    let config = reader.config_mut();
    config.expand_empty_elements = true;
    config.allow_dangling_amp = true;
    let mut depth = 0;

    loop {
        match reader.read_event().map_err(damaged)? {
            Event::Start(start) => {
                depth += 1;
                if depth > limits.max_xml_depth {
                    return Err(damaged("elements are nested too deeply"));
                }
                visit(Node::Open(&Element(start)));
            }
            Event::End(end) => {
                depth -= 1;
                visit(Node::Close(end.local_name().into_inner()));
            }
            Event::Text(text) => visit(Node::Text(&text.xml10_content())),
            Event::CData(text) => visit(Node::Text(&text.xml10_content())),
            Event::GeneralRef(reference) => {
                let mut buffer = [0; 4];
                let text = match reference.resolve_char_ref() {
                    Ok(Some(c)) => c.encode_utf8(&mut buffer),
                    // Mostly &nbsp; and other HTML entities, so a gap is the best guess.
                    _ => resolve_xml_entity(&reference).unwrap_or(" "),
                };
                visit(Node::Text(text));
            }
            Event::Eof if depth > 0 => return Err(damaged("the document ends early")),
            Event::Eof => return Ok(()),
            _ => {}
        }
    }
}

fn damaged(error: impl std::fmt::Display) -> IngestError {
    IngestError::Malformed(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trace(xml: &str) -> Result<String, IngestError> {
        let mut out = String::new();
        walk(xml.as_bytes(), &Limits::default(), |node| match node {
            Node::Open(e) => out.push_str(&format!("<{}>", e.name())),
            Node::Text(text) => out.push_str(text),
            Node::Close(name) => out.push_str(&format!("</{name}>")),
        })?;
        Ok(out)
    }

    #[test]
    fn visits_elements_without_their_prefixes() {
        assert_eq!(
            trace("<?xml version=\"1.0\"?><w:p xmlns:w=\"x\"><w:t>Hi</w:t><w:br/></w:p>").unwrap(),
            "<p><t>Hi</t><br></br></p>"
        );
    }

    #[test]
    fn reads_attributes() {
        let mut found = Vec::new();
        walk(
            b"<a w:val=\"1 &amp; 2\" href='x'/>",
            &Limits::default(),
            |node| {
                if let Node::Open(e) = node {
                    found = vec![e.attr("val"), e.attr("href"), e.attr("none")];
                }
            },
        )
        .unwrap();
        assert_eq!(found, [Some("1 & 2".into()), Some("x".into()), None]);
    }

    #[test]
    fn decodes_built_in_entities_and_cdata() {
        assert_eq!(
            trace("<r>a &amp; b &#8212; &#x41;<![CDATA[<c>]]></r>").unwrap(),
            "<r>a & b \u{2014} A<c></r>"
        );
    }

    #[test]
    fn never_expands_entities_the_document_declares() {
        let xml = "<!DOCTYPE r [<!ENTITY a \"boom\"><!ENTITY f SYSTEM \"file:///etc/passwd\">]>\
                   <r v=\"&a;\">x&a;&f;y</r>";
        let mut seen = String::new();
        walk(xml.as_bytes(), &Limits::default(), |node| match node {
            Node::Open(e) => seen.push_str(&e.attr("v").unwrap_or_default()),
            Node::Text(text) => seen.push_str(text),
            Node::Close(_) => {}
        })
        .unwrap();
        assert!(!seen.contains("boom"), "{seen}");
        assert!(seen.contains('x') && seen.contains('y'), "{seen}");
    }

    #[test]
    fn rejects_deep_nesting() {
        let nested = |depth: usize| "<a>".repeat(depth) + &"</a>".repeat(depth);
        assert!(trace(&nested(128)).is_ok());
        assert!(matches!(
            trace(&nested(129)),
            Err(IngestError::Malformed(_))
        ));
    }

    #[test]
    fn reports_broken_documents() {
        for xml in ["<a><b></a>", "<a>", "<a", "<a></a></b>"] {
            assert!(
                matches!(trace(xml), Err(IngestError::Malformed(_))),
                "{xml}"
            );
        }
    }
}
