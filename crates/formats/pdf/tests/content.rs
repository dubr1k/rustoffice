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
    assemble(&objects)
}

fn assemble(objects: &[String]) -> Vec<u8> {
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

#[test]
fn foreign_stamp_uses_active_appearance_and_inline_redaction_blocks_the_photo() {
    let bytes = assemble(&[
        "<</Type/Catalog/Pages 2 0 R>>".into(),
        "<</Type/Pages/Count 1/Kids[3 0 R]/MediaBox[0 0 300 400]>>".into(),
        "<</Type/Page/Parent 2 0 R/Contents 4 0 R/Resources<</XObject<</P 5 0 R>>>>/Annots[6 0 R <</Subtype/Redact/Rect[100 100 180 140]>>]>>".into(),
        stream("", "q 80 0 0 40 100 100 cm /P Do Q"),
        stream("/Type/XObject/Subtype/Image/Width 1/Height 1/ColorSpace/DeviceGray/BitsPerComponent 8","z"),
        "<</Subtype/Stamp/Rect[0 0 50 50]/AS/On/AP<</N<</Off 8 0 R/On 7 0 R>>>>>>".into(),
        stream("/Type/XObject/Subtype/Form/BBox[0 0 50 50]/Resources<</XObject<</P 5 0 R>>>>", "q 50 0 0 50 0 0 cm /P Do Q"),
        stream("/Type/XObject/Subtype/Form/BBox[0 0 50 50]", "q Q"),
    ]);
    let (file, doc) = PdfFile::open(bytes, Limits::default()).unwrap();
    let page = &doc.pages[0];
    assert_eq!(page.images.len(), 1);
    assert!(page.may_hide_data(&page.images[0]));
    assert!(file.extract_image(page, 0).is_err());
    let stamp = file.extract_stamp(page, &page.annotations[0]).unwrap();
    assert_eq!(stamp.rgba(), [122, 122, 122, 255]);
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

fn fallback_map(saved: Vec<u8>) -> String {
    use hayro_interpret::hayro_syntax::{
        Pdf,
        object::{Dict, Stream},
    };
    let pdf = Pdf::new(std::sync::Arc::new(saved)).unwrap();
    let fonts = &pdf.pages().first().unwrap().resources().fonts;
    let map = fonts
        .keys()
        .find_map(|name| {
            fonts
                .get::<Dict<'_>>(name.as_str())?
                .get::<Stream<'_>>("ToUnicode")
        })
        .unwrap();
    let map = map.decoded_data().unwrap();
    String::from_utf8_lossy(&map).into_owned()
}

#[test]
fn only_foreign_words_use_the_fallback_font() {
    let (document, saved) = edited(&[&rewrite("Second line", "Price Сумма 75")]);
    line(&document, 0, "Price Сумма 75");
    line(&document, 0, "Total: 50");
    line(&document, 1, "Shared stamp");
    let map = fallback_map(saved);
    assert!(map.contains("<0421>"));
    // P и 7 есть в исходном Helvetica.
    assert!(!map.contains("<0050>") && !map.contains("<0037>"), "{map}");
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

#[test]
fn extracts_native_pixels_and_tracks_an_unsaved_replacement() {
    let (file, document) = PdfFile::open(sample(), Limits::default()).unwrap();
    let mut session = PdfSession::new(document);
    let page = &session.model().pages[0];
    let original = file.extract_image(page, 0).unwrap();
    assert_eq!(original.size(), (1, 1));
    assert_eq!(original.rgba(), [120, 120, 120, 255]);
    assert!(file.extract_image(page, 1).is_err());
    let edit = session.model().turn_pages(0..1, 1).unwrap();
    session.commit(edit).unwrap();
    let image = image::RgbaImage::from_fn(6, 3, |x, y| {
        image::Rgba([30 * x as u8, 50 * y as u8, 100, 40 * x as u8])
    });
    let mut bytes = std::io::Cursor::new(Vec::new());
    image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    let picture = ro_pdf_format::read_picture(bytes.into_inner()).unwrap();
    let edit = session.model().swap_image(0, 0, picture, None).unwrap();
    session.commit(edit).unwrap();
    let copied = file.extract_image(&session.model().pages[0], 0).unwrap();
    assert_eq!(copied.rgba(), image.as_raw());
    let saved = file.write(session.model()).unwrap();
    let (other, reopened) = PdfFile::open(saved, Limits::default()).unwrap();
    assert_eq!(other.extract_image(&reopened.pages[0], 0).unwrap(), copied);
    let edit = session.model().remove_part(0, Part::Image(0)).unwrap();
    session.commit(edit).unwrap();
    assert!(file.extract_image(&session.model().pages[0], 0).is_err());
    assert!(session.undo() && session.undo() && session.undo());
    assert_eq!(
        file.extract_image(&session.model().pages[0], 0).unwrap(),
        original
    );
    assert_eq!(file.write(session.model()).unwrap(), sample());
}

#[test]
fn reads_the_imported_source_and_refuses_pending_redactions() {
    let (other, original) = PdfFile::open(sample(), Limits::default()).unwrap();
    let import = other.into_import(original).unwrap();
    let mut input = sample();
    let at = input
        .windows(5)
        .position(|bytes| bytes == b"\nx\nen")
        .unwrap();
    input[at + 1] = b'y';
    let (file, document) = PdfFile::open(input, Limits::default()).unwrap();
    let mut session = PdfSession::new(document);
    let insert = session.model().import_pages(1, &[(import.into(), vec![0])]);
    session.commit(insert.unwrap()).unwrap();
    let page = &session.model().pages[1];
    let pixels = file.extract_image(page, 0).unwrap();
    assert_eq!(pixels.rgba(), [120, 120, 120, 255]);
    let edit = session
        .model()
        .redact(1, page.images[0], ro_pdf::Caption::default());
    session.commit(edit.unwrap()).unwrap();
    assert!(file.extract_image(&session.model().pages[1], 0).is_err());
    let other = file.extract_image(&session.model().pages[0], 0).unwrap();
    assert_eq!(other.rgba(), [121, 121, 121, 255]);
}

#[test]
fn copying_a_mirrored_image_uses_visible_pixels_and_rejects_broken_masks() {
    let image =
        "/Type/XObject/Subtype/Image/Width 2/Height 1/ColorSpace/DeviceGray/BitsPerComponent 8";
    let copy = |clip: &str, mask: &str| {
        let source = assemble(&[
            "<</Type/Catalog/Pages 2 0 R>>".into(),
            "<</Type/Pages/Count 1/Kids[3 0 R]/MediaBox[0 0 300 400]>>".into(),
            "<</Type/Page/Parent 2 0 R/Contents 4 0 R/Resources<</XObject<</P 5 0 R>>>>>>".into(),
            stream("", &format!("q {clip} -80 0 0 40 180 100 cm /P Do Q")),
            stream(&format!("{image}{mask}"), "!x"),
            stream(image, "\0p"),
        ]);
        let (file, doc) = PdfFile::open(source, Limits::default()).unwrap();
        file.extract_image_for_clipboard(&doc.pages[0], 0)
    };
    let full = copy("", "/SMask 6 0 R").unwrap();
    assert_eq!(full.size(), (2, 1));
    assert_eq!(full.rgba(), [120, 120, 120, 112, 0, 0, 0, 0]);
    let unmasked = copy("", "/SMask/None/SMaskInData 0").unwrap();
    assert_eq!(unmasked.rgba(), [120, 120, 120, 255, 33, 33, 33, 255]);
    assert!(copy("", "/SMask<</Broken true>>").is_err());
    assert!(copy("100 100 m 180 100 l 180 140 l h W n", "").is_err());
}

#[test]
fn clipboard_applies_the_axis_aligned_clip_and_soft_mask_before_copying() {
    let image =
        "/Type/XObject/Subtype/Image/Width 4/Height 1/ColorSpace/DeviceGray/BitsPerComponent 8";
    let source = assemble(&[
        "<</Type/Catalog/Pages 2 0 R>>".into(),
        "<</Type/Pages/Count 1/Kids[3 0 R]/MediaBox[0 0 300 400]>>".into(),
        "<</Type/Page/Parent 2 0 R/Contents 4 0 R/Resources<</XObject<</P 5 0 R>>>>>>".into(),
        stream("", "q 120 100 60 40 re W n 80 0 0 40 100 100 cm /P Do Q"),
        stream(&format!("{image}/SMask 6 0 R"), "!!xx"),
        stream(image, "p\0pp"),
    ]);
    let (file, doc) = PdfFile::open(source, Limits::default()).unwrap();
    let page = &doc.pages[0];
    let copied = file.extract_image_for_clipboard(page, 0).unwrap();
    assert!(file.extract_image_for_cut(page, 0).is_err());
    let pixels = copied.rgba().as_chunks::<4>().0;
    assert_eq!(pixels[0], [0; 4]);
    assert!(
        pixels
            .iter()
            .all(|pixel| *pixel == [0; 4] || pixel[..3] == [120; 3])
    );
    assert!(pixels.iter().any(|pixel| pixel[3] == 112));
    let mut session = PdfSession::new(doc);
    let moved = session
        .model()
        .place_image(0, 0, Rect::new(20., 30., 80., 40.))
        .unwrap();
    session.commit(moved).unwrap();
    assert!(
        file.extract_image_for_clipboard(&session.model().pages[0], 0)
            .is_err()
    );
    assert!(session.undo());
    session
        .commit(session.model().turn_pages(0..1, 1).unwrap())
        .unwrap();
    let saved = file.write(session.model()).unwrap();
    let (file, opened) = PdfFile::open(saved, Limits::default()).unwrap();
    let turned = file
        .extract_image_for_clipboard(&opened.pages[0], 0)
        .unwrap();
    let (w, h) = copied.size();
    let before = image::RgbaImage::from_raw(w, h, copied.rgba().to_vec()).unwrap();
    assert_eq!(image::imageops::rotate90(&before).as_raw(), turned.rgba());
}

#[test]
fn edit_keeps_the_external_opacity_on_the_page_only_once() {
    let bytes = assemble(&[
        "<</Type/Catalog/Pages 2 0 R>>".into(),
        "<</Type/Pages/Count 1/Kids[3 0 R]/MediaBox[0 0 300 400]>>".into(),
        "<</Type/Page/Parent 2 0 R/Contents 4 0 R/Resources<</ExtGState<</Half<</Type/ExtGState/ca 0.5>>>>/XObject<</P 5 0 R>>>>>>".into(),
        stream("", "q /Half gs 80 0 0 80 100 100 cm /P Do Q"),
        stream("/Type/XObject/Subtype/Image/Width 1/Height 1/ColorSpace/DeviceGray/BitsPerComponent 8","z"),
    ]);
    let (file, doc) = PdfFile::open(bytes, Limits::default()).unwrap();
    let page = &doc.pages[0];
    assert_eq!(file.extract_image(page, 0).unwrap().rgba()[3], 128);
    assert_eq!(file.extract_image_for_edit(page, 0).unwrap().rgba()[3], 255);
    let mut png = std::io::Cursor::new(Vec::new());
    let image = image::RgbaImage::from_pixel(1, 1, image::Rgba([90, 120, 110, 128]));
    image.write_to(&mut png, image::ImageFormat::Png).unwrap();
    let picture = ro_pdf_format::read_picture(png.into_inner()).unwrap();
    let mut session = PdfSession::new(doc);
    let edit = session.model().swap_image(0, 0, picture, None).unwrap();
    session.commit(edit).unwrap();
    let pending = &session.model().pages[0];
    let copied = file.extract_image(pending, 0).unwrap();
    assert_eq!(copied.rgba(), [90, 120, 110, 64]);
    assert_eq!(
        file.extract_image_for_edit(pending, 0).unwrap().rgba(),
        image.as_raw()
    );
    let saved = file.write(session.model()).unwrap();
    let (file, doc) = PdfFile::open(saved, Limits::default()).unwrap();
    assert_eq!(file.extract_image(&doc.pages[0], 0).unwrap(), copied);
    assert_eq!(
        file.extract_image_for_edit(&doc.pages[0], 0)
            .unwrap()
            .rgba()[3],
        128
    );
}

#[test]
fn incomplete_masks_block_edit_and_interpolated_masks_preserve_opacity_inside_a_form() {
    let sample = |mask: &str| {
        let source = assemble(&[
            "<</Type/Catalog/Pages 2 0 R>>".into(),
            "<</Type/Pages/Count 1/Kids[3 0 R]/MediaBox[0 0 300 400]>>".into(),
            "<</Type/Page/Parent 2 0 R/Contents 4 0 R/Resources<</XObject<</Fm 7 0 R>>>>>>".into(),
            stream("", "q 1 0 0 1 80 50 cm /Fm Do Q"),
            stream(
                &format!(
                    "/Type/XObject/Subtype/Image/Width 4/Height 1/ColorSpace/DeviceGray/BitsPerComponent 8/SMask {mask}"
                ),
                "ABCD",
            ),
            stream(
                "/Type/XObject/Subtype/Image/Width 2/Height 1/ColorSpace/DeviceGray/BitsPerComponent 8/Interpolate true",
                "\0x",
            ),
            stream(
                "/Type/XObject/Subtype/Form/BBox[0 0 100 100]/Resources<</XObject<</Pic 5 0 R>>>>",
                "q 80 0 0 40 10 10 cm /Pic Do Q",
            ),
        ]);
        PdfFile::open(source, Limits::default()).unwrap()
    };
    let (file, doc) = sample("<</Broken true>>");
    let page = &doc.pages[0];
    assert!(file.extract_image_for_edit(page, 0).is_err());
    assert!(file.extract_image(page, 0).is_err());
    let (file, doc) = sample("<</Broken true>>/Mask[65 65]");
    assert!(file.extract_image_for_clipboard(&doc.pages[0], 0).is_err());
    let (file, doc) = sample("6 0 R");
    let copied = file.extract_image_for_clipboard(&doc.pages[0], 0).unwrap();
    assert_eq!(
        copied.rgba(),
        [0, 0, 0, 0, 66, 66, 66, 30, 67, 67, 67, 90, 68, 68, 68, 120]
    );
}

#[test]
fn a_missing_narrow_space_does_not_replace_the_preceding_words_font() {
    let (document, saved) = edited(&[&rewrite("Second line", "Price 12\u{202f}345")]);
    line(&document, 0, "Price 12\u{202f}345");
    let text = fallback_map(saved);
    assert!(text.contains("<202F>"));
    assert!(
        !text.contains("<0031>") && !text.contains("<0032>"),
        "{text}"
    );
}
