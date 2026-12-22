use pdf2audio_core::IngestError;

use crate::support::{footnotes, read, texts, titles, zip_of};

fn docx(body: &str, others: &[(&str, &str)]) -> Vec<u8> {
    let document = format!("<w:document xmlns:w=\"w\"><w:body>{body}</w:body></w:document>");
    let mut files = vec![("word/document.xml", document.as_str())];
    files.extend(others);
    zip_of(&files)
}

fn paragraph(style: &str, text: &str) -> String {
    format!("<w:p><w:pPr><w:pStyle w:val=\"{style}\"/></w:pPr><w:r><w:t>{text}</w:t></w:r></w:p>")
}

#[test]
fn finds_title_chapters_and_headings() {
    let body = [
        ("Title", "Report"),
        ("Heading1", "One"),
        ("Normal", "A."),
        ("Heading2", "Detail"),
        ("Heading1", "Two"),
        ("Normal", "B."),
    ]
    .map(|(style, text)| paragraph(style, text))
    .concat();
    let doc = read(&docx(&body, &[])).unwrap();
    assert_eq!(doc.title.as_deref(), Some("Report"));
    assert_eq!(titles(&doc), ["One", "Two"]);
    assert_eq!(texts(&doc, 0), ["One", "A.", "Detail"]);
}

#[test]
fn keeps_a_lone_chapter_after_the_title() {
    let body = paragraph("Title", "Report") + &paragraph("Heading1", "One") + &paragraph("", "A.");
    let doc = read(&docx(&body, &[])).unwrap();
    assert_eq!(texts(&doc, 0), ["One", "A."]);
}

/// Word translates style ids, but not the names behind them.
#[test]
fn understands_translated_style_ids() {
    let styles = "<w:styles><w:style w:styleId=\"berschrift1\"><w:name w:val=\"heading 1\"/></w:style>\
                  <w:style w:styleId=\"Titel\"><w:name w:val=\"Title\"/></w:style></w:styles>";
    let body = paragraph("Titel", "Bericht")
        + &paragraph("berschrift1", "One")
        + &paragraph("berschrift1", "Two");
    let doc = read(&docx(&body, &[("word/styles.xml", styles)])).unwrap();
    assert_eq!(doc.title.as_deref(), Some("Bericht"));
    assert_eq!(titles(&doc), ["One", "Two"]);
}

#[test]
fn falls_back_to_the_title_in_the_file_properties() {
    let core = "<cp:coreProperties><dc:title>Memo</dc:title></cp:coreProperties>";
    let doc = read(&docx(&paragraph("", "A."), &[("docProps/core.xml", core)])).unwrap();
    assert_eq!(doc.title.as_deref(), Some("Memo"));
}

#[test]
fn turns_tabs_and_breaks_into_spaces() {
    let body = "<w:p><w:r><w:t>a</w:t><w:tab/><w:t>b</w:t><w:br/><w:t xml:space=\"preserve\">c </w:t></w:r>\
                <w:r><w:t>d well</w:t><w:noBreakHyphen/><w:t>known</w:t></w:r></w:p>";
    assert_eq!(
        texts(&read(&docx(body, &[])).unwrap(), 0),
        ["a b c d well-known"]
    );
}

#[test]
fn reads_footnotes_and_endnotes_where_they_are_cited() {
    let body = "<w:p><w:r><w:t>One.</w:t></w:r><w:r><w:footnoteReference w:id=\"1\"/></w:r>\
                <w:r><w:t xml:space=\"preserve\"> Two.</w:t><w:endnoteReference w:id=\"1\"/><w:footnoteReference w:id=\"0\"/></w:r></w:p>";
    let footnotes_xml = "<w:footnotes><w:footnote w:type=\"separator\" w:id=\"0\"><w:p><w:r><w:t>Line</w:t></w:r></w:p></w:footnote>\
        <w:footnote w:id=\"1\"><w:p><w:r><w:footnoteRef/><w:t>Foot.</w:t></w:r></w:p></w:footnote></w:footnotes>";
    let endnotes_xml = "<w:endnotes><w:endnote w:id=\"1\"><w:p><w:r><w:t>End.</w:t></w:r></w:p></w:endnote></w:endnotes>";
    let doc = read(&docx(
        body,
        &[
            ("word/footnotes.xml", footnotes_xml),
            ("word/endnotes.xml", endnotes_xml),
        ],
    ))
    .unwrap();
    assert_eq!(texts(&doc, 0), ["One.", "Foot.", "Two.", "End."]);
    assert_eq!(footnotes(&doc), ["Foot.", "End."]);
}

#[test]
fn leaves_out_text_the_reader_would_not_see() {
    let body = paragraph("TOC1", "One....3")
        + "<w:p><w:r><w:t>Start.</w:t><w:instrText>PAGE</w:instrText><w:delText>gone</w:delText></w:r>\
           <w:moveFrom><w:r><w:t>moved</w:t></w:r></w:moveFrom>\
           <w:r><w:rPr><w:vanish/></w:rPr><w:t>hidden</w:t></w:r>\
           <w:r><w:rPr><w:vanish w:val=\"0\"/></w:rPr><w:t xml:space=\"preserve\"> End.</w:t></w:r></w:p>\
           <w:sdt><w:sdtPr><w:docPartObj><w:docPartGallery w:val=\"Table of Contents\"/></w:docPartObj></w:sdtPr>\
           <w:sdtContent><w:p><w:r><w:t>One 3</w:t></w:r></w:p></w:sdtContent></w:sdt>\
           <w:sdt><w:sdtContent><w:p><w:r><w:t>C.</w:t></w:r></w:p></w:sdtContent></w:sdt>";
    assert_eq!(
        texts(&read(&docx(&body, &[])).unwrap(), 0),
        ["Start.", "End.", "C."]
    );
}

#[test]
fn reports_damaged_xml() {
    let bytes = zip_of(&[("word/document.xml", "<w:document><w:p>")]);
    assert!(matches!(read(&bytes), Err(IngestError::Malformed(_))));
}

#[test]
fn reads_a_text_box_once_and_keeps_the_sentence_around_it_whole() {
    let content = "<w:txbxContent><w:p><w:r><w:t>Box.</w:t></w:r></w:p></w:txbxContent>";
    let body = format!(
        "<w:p><w:r><w:t>The quick </w:t></w:r><mc:AlternateContent><mc:Choice>{content}</mc:Choice>\
         <mc:Fallback>{content}</mc:Fallback></mc:AlternateContent><w:r><w:t>brown fox.</w:t></w:r></w:p>"
    );
    let doc = read(&docx(&body, &[])).unwrap();
    assert_eq!(texts(&doc, 0), ["Box.", "The quick brown fox."]);
}

#[test]
fn ignores_formatting_from_before_a_tracked_change() {
    let body = "<w:p><w:pPr><w:pPrChange><w:pPr><w:pStyle w:val=\"Heading1\"/></w:pPr></w:pPrChange></w:pPr>\
                <w:r><w:t>Plain.</w:t></w:r></w:p>";
    let doc = read(&docx(body, &[])).unwrap();
    assert_eq!(titles(&doc), ["Start"]);
}

#[test]
fn understands_custom_styles_built_on_headings() {
    let styles = "<w:styles><w:style w:styleId=\"H\"><w:name w:val=\"heading 1\"/></w:style>\
                  <w:style w:styleId=\"A\"><w:name w:val=\"Chapter Name\"/><w:basedOn w:val=\"H\"/></w:style>\
                  <w:style w:styleId=\"B\"><w:name w:val=\"Opener\"/><w:pPr><w:outlineLvl w:val=\"0\"/></w:pPr></w:style>\
                  <w:style w:styleId=\"L\"><w:name w:val=\"Loop\"/><w:basedOn w:val=\"L\"/></w:style></w:styles>";
    let body = paragraph("A", "One") + &paragraph("L", "Hi.") + &paragraph("B", "Two");
    let doc = read(&docx(&body, &[("word/styles.xml", styles)])).unwrap();
    assert_eq!(titles(&doc), ["One", "Two"]);
}

#[test]
fn keeps_footnote_marks_out_of_the_title() {
    let body = "<w:p><w:pPr><w:pStyle w:val=\"Title\"/></w:pPr><w:r><w:t>Study</w:t><w:footnoteReference w:id=\"1\"/></w:r></w:p>"
        .to_owned() + &paragraph("", "Hi.");
    assert_eq!(
        read(&docx(&body, &[])).unwrap().title.as_deref(),
        Some("Study")
    );
}

#[test]
fn reads_the_text_even_if_the_file_properties_are_damaged() {
    let bytes = docx(
        &paragraph("", "Hi."),
        &[("docProps/core.xml", "<a><b></a>")],
    );
    assert_eq!(texts(&read(&bytes).unwrap(), 0), ["Hi."]);
}

/// Some versions of Office 365 number the main file.
#[test]
fn finds_a_renamed_main_file() {
    let bytes = zip_of(&[("word/document2.xml", "<d><w:p><w:t>Hi.</w:t></w:p></d>")]);
    assert_eq!(texts(&read(&bytes).unwrap(), 0), ["Hi."]);
}
