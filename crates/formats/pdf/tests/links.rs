//! Ссылки на сайт и страницу. Чужие элементы Annots сохраняются на месте.

use ro_codecs::Limits;
use ro_pdf::{AnnotationKind, Document, LinkAddress, LinkEdit, LinkTarget, PdfSession, Rect};
use ro_pdf_format::PdfFile;

fn sample() -> Vec<u8> {
    let objects = [
        "<</Type/Catalog/Pages 2 0 R>>",
        "<</Type/Pages/Count 2/Kids[3 0 R 4 0 R]/MediaBox[0 0 300 400]>>",
        "<</Type/Page/Parent 2 0 R/Annots 5 0 R>>",
        "<</Type/Page/Parent 2 0 R/Rotate 90/Annots[6 0 R]>>",
        "[7 0 R 6 0 R <</Subtype/Link/F 2/Rect[30 20 60 40]/Custom(hidden)>> <</Subtype/Link/Rect[30 20 60 40]/Dest[4 0 R/Fit]/Custom(inside)>>]",
        "<</Type/Annot/Subtype/Link/Rect[30 20 60 40]/Custom(web)/A<</S/URI/URI(https://example.org/old)>>>>",
        "<</Type/Annot/Subtype/Text/Rect[20 20 42 42]/Contents(Note)>>",
    ];
    let mut output = b"%PDF-1.5\n".to_vec();
    let size = objects.len() + 1;
    let mut table = format!("xref\n0 {size}\n0000000000 65535 f \n");
    for (index, body) in objects.iter().enumerate() {
        table.push_str(&format!("{:010} 00000 n \n", output.len()));
        output.extend_from_slice(format!("{} 0 obj\n{body}\nendobj\n", index + 1).as_bytes());
    }
    let start = output.len();
    let tail = format!("{table}trailer\n<</Size {size}/Root 1 0 R>>\nstartxref\n{start}\n%%EOF");
    output.extend_from_slice(tail.as_bytes());
    output
}

fn open(data: &[u8]) -> (PdfFile, Document) {
    PdfFile::open(data, Limits::default()).unwrap()
}

fn run(session: &mut PdfSession, page: usize, edit: LinkEdit) {
    let tx = session.model().edit_link(page, edit).unwrap();
    session.commit(tx).unwrap();
}

fn to_page(doc: &Document, page: usize, link: usize) -> usize {
    let Some(LinkTarget::Place(place)) = &doc.pages[page].links[link].target else {
        panic!("переход на страницу");
    };
    doc.locate(place).unwrap().0
}

#[test]
fn shared_and_direct_links_survive_mixed_edits() {
    let source = sample();
    let (file, doc) = open(&source);
    assert_eq!(doc.pages[0].links.len(), 2);
    let mut session = PdfSession::new(doc.clone());
    let rect = Rect::new(42., 28., 77., 12.);
    run(
        &mut session,
        0,
        LinkEdit::Set {
            index: 0,
            rect: Some(rect),
            to: Some(LinkAddress::Page(1)),
        },
    );
    let web = "https://example.com/a(b)?x=1&y=2#p";
    run(
        &mut session,
        0,
        LinkEdit::Set {
            index: 1,
            rect: None,
            to: Some(LinkAddress::Web(web.into())),
        },
    );
    let note = session
        .model()
        .annotate(0, AnnotationKind::Note, rect, "Новая", "")
        .unwrap();
    session.commit(note).unwrap();
    let saved = file.write(session.model()).unwrap();
    assert!(saved.starts_with(&source));
    let tail = String::from_utf8_lossy(&saved[source.len()..]);
    for value in ["(web)", "(hidden)", "(inside)"] {
        assert!(tail.contains(value), "{tail}");
    }
    let (file, changed) = open(&saved);
    assert_eq!(changed.pages[0].annotations.len(), 2);
    assert_eq!(changed.pages[0].links[0].rect, rect);
    assert_eq!(to_page(&changed, 0, 0), 1);
    assert_eq!(
        changed.pages[0].links[1].target,
        Some(LinkTarget::Web(web.into()))
    );
    assert_eq!(changed.pages[1].links, doc.pages[1].links);
    let mut removed = PdfSession::new(changed.clone());
    run(&mut removed, 0, LinkEdit::Remove(0));
    let (_, copy) = open(&file.write(removed.model()).unwrap());
    assert_eq!(copy.pages[0].links.len(), 1);
    assert_eq!(
        copy.pages[0].links[0].target,
        changed.pages[0].links[1].target
    );
    assert_eq!(copy.pages[1].links, changed.pages[1].links);
    assert!(removed.undo());
    assert_eq!(removed.model(), &changed);
    assert!(removed.redo());
    assert_eq!(removed.model().pages[0].links.len(), 1);
}

#[test]
fn a_new_link_follows_the_destination_after_moving_pages() {
    let (file, doc) = open(&sample());
    let mut session = PdfSession::new(doc.clone());
    let rect = Rect::new(42., 28., 77., 12.);
    run(
        &mut session,
        1,
        LinkEdit::Add {
            rect,
            to: LinkAddress::Page(0),
        },
    );
    let edit = session.model().move_pages(1..2, 0).unwrap();
    session.commit(edit).unwrap();
    let (_, copy) = open(&file.write(session.model()).unwrap());
    assert_eq!(to_page(&copy, 0, 1), 1);
    assert_eq!(to_page(&copy, 1, 1), 0);
    assert_eq!(copy.pages[0].links[1].rect, rect);
    assert!(session.undo() && session.undo());
    assert_eq!(session.model(), &doc);
}

#[test]
fn web_links_validate_addresses_and_escape_non_ascii_bytes() {
    let (file, doc) = open(&sample());
    let mut session = PdfSession::new(doc);
    let web = |url: &str| LinkEdit::Add {
        rect: Rect::new(10., 10., 60., 20.),
        to: LinkAddress::Web(url.into()),
    };
    for bad in [
        "javascript:alert(1)",
        "file:///tmp/x",
        "https://",
        "http://u:p@bad.example",
        "https://a/b\nc",
    ] {
        assert!(session.model().edit_link(0, web(bad)).is_err());
    }
    run(&mut session, 0, web("https://example.org/Я"));
    let (_, copy) = open(&file.write(session.model()).unwrap());
    assert_eq!(
        copy.pages[0].links[2].target,
        Some(LinkTarget::Web("https://example.org/%D0%AF".into()))
    );
}

#[test]
fn deleting_a_note_does_not_shift_the_source_slots_of_links() {
    let source = sample();
    let (file, doc) = open(&source);
    let note = doc.pages[0].annotations[0].id;
    let mut session = PdfSession::new(doc);
    let remove = session.model().remove_annotation(0, note).unwrap();
    session.commit(remove).unwrap();
    run(&mut session, 0, LinkEdit::Remove(0));
    let rect = Rect::new(10., 20., 80., 16.);
    run(
        &mut session,
        0,
        LinkEdit::Set {
            index: 0,
            rect: Some(rect),
            to: None,
        },
    );
    let saved = file.write(session.model()).unwrap();
    let (_, copy) = open(&saved);
    assert_eq!(copy.pages[0].links.len(), 1);
    assert_eq!(copy.pages[0].links[0].rect, rect);
    assert_eq!(to_page(&copy, 0, 0), 1);
    assert!(copy.pages[0].annotations.is_empty());
    assert_eq!(copy.pages[1].links.len(), 1);
}

#[test]
fn an_imported_page_can_link_back_to_the_main_document() {
    use std::sync::Arc;
    let source = sample();
    let (file, doc) = open(&source);
    let import = Arc::new(ro_pdf::Import {
        bytes: source.into(),
        pages: doc.pages.clone(),
    });
    let mut session = PdfSession::new(doc);
    let insert = session
        .model()
        .import_pages(2, &[(import, vec![0, 1])])
        .unwrap();
    session.commit(insert).unwrap();
    run(
        &mut session,
        2,
        LinkEdit::Set {
            index: 0,
            rect: None,
            to: Some(LinkAddress::Page(0)),
        },
    );
    let (_, copy) = open(&file.write(session.model()).unwrap());
    assert_eq!(to_page(&copy, 2, 0), 0);
    assert_eq!(to_page(&copy, 2, 1), 3);
    assert_eq!(copy.pages[0].links[0].target, copy.pages[3].links[0].target);
}
