//! Презентации других программ открываются как новые файлы PowerPoint.

use ro_documents::{Foreign, OpenDocument, OpenOptions};

#[test]
fn a_libreoffice_presentation_becomes_an_ordinary_one() {
    let bytes = include_bytes!("../../../fixtures/families/deck.odp");
    let options = OpenOptions::default();
    let document = OpenDocument::open_named(bytes.as_slice(), "odp", &options).unwrap();
    assert_eq!(document.origin().unwrap().format, Foreign::Odp);
    let again = OpenDocument::open(document.write().unwrap(), &options).unwrap();
    let (OpenDocument::Slides(own), OpenDocument::Slides(again)) = (&document, &again) else {
        panic!("ожидалась презентация");
    };
    let (own, again) = (own.session.model(), again.session.model());
    assert_eq!(own.slides.len(), 2);
    assert_eq!(own.slides[1].title(), "Heading");
    let titles = |deck: &ro_slides::Presentation| -> Vec<String> {
        deck.slides.iter().map(|slide| slide.title()).collect()
    };
    assert_eq!(titles(own), titles(again));
}
