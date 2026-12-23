//! Документы для измерений открываются и имеют обещанный размер.

use ro_documents::{OpenDocument, OpenOptions};
use ro_fixtures::load;

#[test]
fn load_documents_have_the_promised_size() {
    for (kind, name, bytes) in load::documents() {
        let size = bytes.len();
        let document = OpenDocument::open(bytes, &OpenOptions::default()).unwrap();
        assert_eq!(document.kind(), kind, "{name}");
        assert_eq!(document.read_only(), None, "{name}");
        match document {
            OpenDocument::Writer(opened) => {
                let paragraphs = opened.session.model().paragraphs().len();
                assert_eq!(paragraphs, load::PAGES * 12);
            }
            OpenDocument::Sheets(opened) => {
                let model = opened.session.model();
                let sheet = model.first_sheet().unwrap();
                let total = ro_calc::CellKey::new(sheet, ro_calc::Cell { row: 0, column: 11 });
                assert_eq!(model.book.value(total), ro_calc::Value::Number(4_455_000.0));
            }
            OpenDocument::Slides(opened) => {
                let shapes = opened.session.model().slides[0].shapes.len();
                assert_eq!(shapes, load::SHAPES);
            }
            OpenDocument::Markdown(_) | OpenDocument::Latex(_) => assert!(size >= load::SOURCE),
            OpenDocument::Pdf(opened) => {
                let pages = &opened.session.model().pages;
                assert_eq!(pages.len(), load::PAGES);
                assert_eq!(pages[99].text.len(), 40);
            }
        }
    }
}
