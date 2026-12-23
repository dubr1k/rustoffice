//! Строгий документ становится обычным, текст не меняется.

use ro_codecs::Limits;
use ro_opc::Package;
use ro_strict::{is_strict, relaxed};

const TYPES: &str = "<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/></Types>";
const RELATIONS: &str = "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://purl.oclc.org/ooxml/officeDocument/relationships/officeDocument\" Target=\"word/document.xml\"/><Relationship Id=\"rId2\" Type=\"http://purl.oclc.org/ooxml/officeDocument/relationships/extendedProperties\" Target=\"app.xml\"/></Relationships>";

fn converted(body: &str) -> String {
    let document = format!(
        "<w:document xmlns:w=\"http://purl.oclc.org/ooxml/wordprocessingml/main\" xmlns:a='http://purl.oclc.org/ooxml/drawingml/main' w:conformance=\"strict\">{body}</w:document>"
    );
    let parts = [
        ("[Content_Types].xml", TYPES.to_owned()),
        ("_rels/.rels", RELATIONS.to_owned()),
        ("word/document.xml", document),
    ];
    let parts = parts.map(|(name, text)| (name.to_owned(), text.into_bytes()));
    let package = Package::from_parts(parts, Limits::default()).unwrap();
    assert!(is_strict(&package).unwrap());
    let package = Package::open(relaxed(&package).unwrap(), Limits::default()).unwrap();
    assert!(!is_strict(&package).unwrap());
    let kinds = package.relationships("").unwrap();
    assert!(
        kinds[1]
            .kind
            .ends_with("2006/relationships/extended-properties")
    );
    let text = package.part("word/document.xml").unwrap().to_vec();
    let text = String::from_utf8(text).unwrap();
    let start = "<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" xmlns:a='http://schemas.openxmlformats.org/drawingml/2006/main'>";
    let body = text.strip_prefix(start).expect(&text);
    body.strip_suffix("</w:document>").unwrap().to_owned()
}

#[test]
fn values_are_translated() {
    for (strict, usual) in [
        ("<w:jc w:val=\"end\"/>", "<w:jc w:val=\"right\"/>"),
        (
            "<w:ind w:start=\"1in\" w:endChars=\"5\"/>",
            "<w:ind w:left=\"1440\" w:rightChars=\"5\"/>",
        ),
        ("<w:sz w:val=\"12pt\"/>", "<w:sz w:val=\"24\"/>"),
        (
            "<w:tcMar><w:start w:w=\"50%\"></w:start></w:tcMar>",
            "<w:tcMar><w:left w:w=\"2500\"></w:left></w:tcMar>",
        ),
        (
            "<w:textDirection w:val=\"rl\"/>",
            "<w:textDirection w:val=\"tbRl\"/>",
        ),
        ("<a:lumMod val=\"62.5%\"/>", "<a:lumMod val=\"62500\"/>"),
        (
            "<a:graphicData uri=\"http://purl.oclc.org/ooxml/drawingml/table\"/>",
            "<a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/table\"/>",
        ),
    ] {
        assert_eq!(converted(strict), usual);
    }
}

#[test]
fn text_and_names_stay() {
    let body = "<w:bookmarkStart w:id=\"0\" w:name=\"12pt\"/><w:t>jc=\"end\" \"http://purl.oclc.org/ooxml/a/b\" 50%</w:t><a:cNvPr name=\"50%\"/>";
    assert_eq!(converted(body), body);
}
