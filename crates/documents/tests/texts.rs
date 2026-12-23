//! Текстовые документы других форматов открываются во Writer.

use ro_documents::{Foreign, OpenDocument, OpenOptions};

fn lines(document: &OpenDocument) -> Vec<String> {
    let OpenDocument::Writer(opened) = document else {
        panic!("ожидался документ");
    };
    let paragraphs = opened.session.model().paragraphs().iter();
    paragraphs
        .map(|paragraph| paragraph.visible_text())
        .collect()
}

#[test]
fn rtf_and_pages_become_documents() {
    let options = OpenOptions::default();
    // RTF узнаётся по содержимому: его часто называют `.doc`.
    let rtf = br"{\rtf1\ansi\ansicpg1251 \'cf\'f0\'e8\'e2\'e5\'f2\par two\par}";
    let document = OpenDocument::open_named(rtf.as_slice(), "doc", &options).unwrap();
    assert_eq!(document.origin().unwrap().format, Foreign::Rtf);
    assert_eq!(lines(&document), ["Привет", "two"]);

    let html = "<h1>Привет</h1><ul><li>раз<li>два</ul>";
    let document = OpenDocument::open_named(html.as_bytes(), "html", &options).unwrap();
    assert_eq!(document.origin().unwrap().format, Foreign::Html);
    assert_eq!(lines(&document), ["Привет", "раз", "два"]);
    // Дальше это обычный новый документ Word.
    let again = OpenDocument::open(document.write().unwrap(), &options).unwrap();
    assert_eq!(lines(&again), lines(&document));
}

#[test]
fn an_open_document_is_known_by_its_content() {
    let text = concat!(
        "<?xml version=\"1.0\"?><office:document ",
        "xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" ",
        "xmlns:text=\"urn:oasis:names:tc:opendocument:xmlns:text:1.0\" ",
        "office:mimetype=\"application/vnd.oasis.opendocument.text\"><office:body><office:text>",
        "<text:p>Привет</text:p></office:text></office:body></office:document>"
    );
    let options = OpenOptions::default();
    let document = OpenDocument::open_named(text.as_bytes(), "xml", &options).unwrap();
    assert_eq!(document.origin().unwrap().format, Foreign::Odt);
    assert_eq!(lines(&document), ["Привет"]);
}

#[test]
fn an_old_word_document_becomes_an_ordinary_one() {
    let bytes = include_bytes!("../../../fixtures/families/text.doc");
    let options = OpenOptions::default();
    // Расширение не нужно: вид документа виден внутри контейнера.
    let document = OpenDocument::open(bytes.as_slice(), &options).unwrap();
    assert_eq!(document.origin().unwrap().format, Foreign::Doc);
    assert!(
        lines(&document)
            .iter()
            .any(|line| line.contains("Synthetic text"))
    );
    let again = OpenDocument::open(document.write().unwrap(), &options).unwrap();
    assert_eq!(lines(&again), lines(&document));
}
