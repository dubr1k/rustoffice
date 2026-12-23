//! Правка строк и изображений самой страницы.

use ro_codecs::Limits;
use ro_pdf::{Document, LineChange, Part, PdfSession, PdfTransaction, Point, Rect};
use ro_pdf_format::PdfFile;

fn stream(head: &str, content: &str) -> String {
    let length = content.len();
    format!("<<{head}/Length {length}>>\nstream\n{content}\nendstream")
}

/// Две страницы с общей формой: строки разными шрифтами, изображение и
/// скрытый для показа текст замены.
fn sample() -> Vec<u8> {
    let objects = [
        "<</Type/Catalog/Pages 2 0 R>>".to_owned(),
        "<</Type/Pages/Count 2/Kids[3 0 R 5 0 R]/MediaBox[0 0 300 400]>>".to_owned(),
        "<</Type/Page/Parent 2 0 R/Contents 4 0 R/Resources<</Font<</F 7 0 R/G 8 0 R>>/XObject<</P 9 0 R/S 10 0 R>>>>>>".to_owned(),
        stream(
            "",
            "BT /F 20 Tf 30 300 Td (Total: 50) Tj 0 -40 Td [(Sec) -20 (ond line)] TJ ET q 80 0 0 40 100 100 cm /P Do Q q 1 0 0 1 0 0 cm /S Do Q",
        ),
        "<</Type/Page/Parent 2 0 R/Rotate 90/Contents 6 0 R/Resources<</XObject<</S 10 0 R>>>>>>".to_owned(),
        stream("", "q 1 0 0 1 0 0 cm /S Do Q"),
        "<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>".to_owned(),
        "<</Type/Font/Subtype/Type1/BaseFont/Times-Roman>>".to_owned(),
        stream(
            "/Type/XObject/Subtype/Image/Width 1/Height 1/ColorSpace/DeviceGray/BitsPerComponent 8",
            "x",
        ),
        stream(
            "/Type/XObject/Subtype/Form/BBox[0 0 300 400]/Resources<</Font<</F 8 0 R>>>>",
            "BT /F 12 Tf 40 50 Td (Shared stamp) Tj ET",
        ),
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

fn edited(edits: &[&dyn Fn(&Document) -> PdfTransaction]) -> (Document, Vec<u8>) {
    let (file, document) = PdfFile::open(sample(), Limits::default()).unwrap();
    let mut session = PdfSession::new(document);
    for edit in edits {
        let edit = edit(session.model());
        session.commit(edit).unwrap();
    }
    for page in &session.model().pages {
        file.check(page).unwrap();
    }
    let saved = file.write(session.model()).unwrap();
    let (_, reopened) = PdfFile::open(saved.clone(), Limits::default()).unwrap();
    (reopened, saved)
}

fn line(document: &Document, page: usize, text: &str) -> usize {
    let lines = &document.pages[page].text;
    let found = lines.iter().position(|line| line.text.trim() == text);
    found.unwrap_or_else(|| panic!("{text}: {lines:?}"))
}

fn rewrite(from: &'static str, to: &'static str) -> impl Fn(&Document) -> PdfTransaction {
    move |document| {
        let change = LineChange {
            text: Some(to.to_owned()),
            ..LineChange::default()
        };
        let line = line(document, 0, from);
        document.change_line(0, line, &change).unwrap()
    }
}

#[test]
fn a_changed_line_replaces_the_old_text_in_the_file() {
    let (document, saved) = edited(&[&rewrite("Total: 50", "Total: 75")]);
    let text = document.pages[0].plain_text();
    assert!(text.contains("Total: 75") && !text.contains("Total: 50"));
    let place = document.pages[0].text[line(&document, 0, "Total: 75")].rect;
    assert!((place.x - 30.0).abs() < 0.1, "{place:?}");
    assert!(!saved.windows(9).any(|part| part == b"Total: 50"));
}

#[test]
fn letters_missing_from_the_font_come_from_the_own_one() {
    let (document, _) = edited(&[&rewrite("Second line", "Вторая строка")]);
    line(&document, 0, "Вторая строка");
    line(&document, 0, "Total: 50");
}

#[test]
fn a_shared_form_changes_only_on_this_page() {
    let (document, _) = edited(&[&rewrite("Shared stamp", "Own stamp")]);
    line(&document, 0, "Own stamp");
    line(&document, 1, "Shared stamp");
}

#[test]
fn moved_and_resized_line_stands_where_it_was_put() {
    let shift = |document: &Document| {
        let change = LineChange {
            corner: Some(Point { x: 60.0, y: 200.0 }),
            size: Some(10.0),
            color: Some([200, 0, 0]),
            ..LineChange::default()
        };
        let line = line(document, 0, "Total: 50");
        document.change_line(0, line, &change).unwrap()
    };
    let (document, _) = edited(&[&shift]);
    let rect = document.pages[0].text[line(&document, 0, "Total: 50")].rect;
    assert!((rect.x - 60.0).abs() < 1.0, "{rect:?}");
    assert!((rect.height - 10.0).abs() < 1.0, "{rect:?}");
}

#[test]
fn images_move_and_disappear() {
    let place = Rect::new(20.0, 30.0, 40.0, 20.0);
    let shift = |document: &Document| document.place_image(0, 0, place).unwrap();
    let (document, _) = edited(&[&shift]);
    let rect = document.pages[0].images[0];
    assert!((rect.x - 20.0).abs() < 0.5 && (rect.height - 20.0).abs() < 0.5);
    let remove = |document: &Document| document.remove_part(0, Part::Image(0)).unwrap();
    let (document, saved) = edited(&[&remove]);
    assert!(document.pages[0].images.is_empty());
    assert!(!saved.windows(14).any(|part| part == b"/Subtype/Image"));
}
