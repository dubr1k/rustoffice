//! Извлечение наклонной картинки без фона страницы и скрытых пикселей.

use std::io::Cursor;

use image::{ImageFormat, RgbaImage};
use ro_codecs::Limits;
use ro_pdf::{Caption, Document, PdfSession};
use ro_pdf_format::{PdfFile, read_picture};

fn stream(head: &str, data: &str) -> String {
    format!(
        "<<{head}/Length {}>>\nstream\n{data}\nendstream",
        data.len()
    )
}

fn sample(crop: &str, clip: &str, state: &str, mask: &str, gray: &str) -> (PdfFile, Document) {
    // Картинка 10 × 10, оси [8,-6] и [6,8] на экране. Буквы и цветной
    // прямоугольник в прозрачном углу рамки в копию попасть не должны.
    let content = format!(
        "BT /F 10 Tf 52 178 Td (Neighbor) Tj ET q 1 0 0 rg 50 176 8 8 re f Q \
         q {clip} /A gs 80 60 -60 80 110 50 cm /I Do Q"
    );
    let mut alpha = String::new();
    for _ in 0..10 {
        alpha.push_str("\0\0\0\0\0PPPPP");
    }
    let head =
        "/Type/XObject/Subtype/Image/Width 10/Height 10/ColorSpace/DeviceGray/BitsPerComponent 8";
    let parts = [
        "<</Type/Catalog/Pages 2 0 R>>".to_string(),
        "<</Type/Pages/Count 1/Kids[3 0 R]/MediaBox[0 0 300 300]>>".to_string(),
        format!(
            "<</Type/Page/Parent 2 0 R{crop}/Contents 4 0 R/Resources<</Font<</F<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>>>/ExtGState<</A<</Type/ExtGState {state}>>>>/XObject<</I 5 0 R>>>>>>"
        ),
        stream("", &content),
        stream(&format!("{head}{mask}"), gray),
        stream(head, &alpha),
    ];
    let mut pdf = String::from("%PDF-1.6\n");
    let mut xref = String::from("xref\n0 7\n0000000000 65535 f \n");
    for (i, body) in parts.iter().enumerate() {
        xref.push_str(&format!("{:010} 00000 n \n", pdf.len()));
        pdf.push_str(&format!("{} 0 obj\n{body}\nendobj\n", i + 1));
    }
    let start = pdf.len();
    pdf.push_str(&format!(
        "{xref}trailer\n<</Size 7/Root 1 0 R>>\nstartxref\n{start}\n%%EOF"
    ));
    PdfFile::open(pdf.into_bytes(), Limits::default()).unwrap()
}

#[test]
fn copies_only_the_selected_pixels_to_another_pdf() {
    // Невидимая левая половина должна исчезнуть и из прямых каналов RGB.
    let (source, doc) = sample("", "", "/ca 0.5", "/SMask 6 0 R", &"dddddxxxxx".repeat(10));
    let page = &doc.pages[0];
    assert!(page.plain_text().contains("Neighbor"));
    assert_eq!(page.angled_images, [0]);
    let original = source.extract_image_for_clipboard(page, 0).unwrap();
    assert_eq!(original.size(), (10, 10));
    assert_eq!(&original.rgba()[..4], &[0; 4]);
    assert_eq!(&original.rgba()[20..24], &[120, 120, 120, 40]);
    let copied = source.extract_image(page, 0).unwrap();
    let (w, h) = copied.size();
    let raster = RgbaImage::from_raw(w, h, copied.rgba().to_vec()).unwrap();
    assert_eq!(raster.get_pixel(0, 0).0, [0; 4]);
    assert!(raster.pixels().any(|pixel| pixel[3] == 40));
    for pixel in raster.pixels() {
        let [r, g, b, a] = pixel.0;
        assert!(a <= 40);
        assert_eq!([r, g, b], if a == 0 { [0; 3] } else { [120; 3] });
    }
    assert!(source.extract_image_for_cut(page, 0).is_err());
    assert!(source.extract_image_for_edit(page, 0).is_err());
    assert!(source.extract_scan(page).is_err());

    let mut png = Cursor::new(Vec::new());
    raster.write_to(&mut png, ImageFormat::Png).unwrap();
    let picture = read_picture(png.into_inner()).unwrap();
    let original = include_bytes!("../../../../fixtures/synthetic/F01.pdf");
    let (target, doc) = PdfFile::open(original.to_vec(), Limits::default()).unwrap();
    let mut session = PdfSession::new(doc);
    let insert = session
        .model()
        .insert_picture(0, Some(page.images[0]), picture, "Photo", "")
        .unwrap();
    session.commit(insert).unwrap();
    let saved = target.write(session.model()).unwrap();
    let (file, doc) = PdfFile::open(saved, Limits::default()).unwrap();
    let page = &doc.pages[0];
    let actual = file.extract_stamp(page, &page.annotations[0]).unwrap();
    assert_eq!(actual, copied);
    assert!(session.undo());
    assert_eq!(target.write(session.model()).unwrap(), original.as_slice());
}

#[test]
fn clips_before_interpolating_and_follows_page_turns() {
    // Пиксели, центры которых левее 120, более тёмные. Ни в один
    // полупрозрачный край эти цвета попасть не должны.
    let mut gray = String::new();
    for y in 0..10 {
        for x in 0..10 {
            gray.push(if 57 + 8 * x + 6 * y < 120 { '!' } else { 'x' });
        }
    }
    for (crop, path) in [
        ("/CropBox[120 0 300 300]", ""),
        ("", "120 0 180 300 re W n"),
    ] {
        let (file, doc) = sample(crop, path, "", "", &gray);
        let mut session = PdfSession::new(doc);
        let pixels = file.extract_image(&session.model().pages[0], 0).unwrap();
        let (w, h) = pixels.size();
        assert_eq!(
            pixels,
            file.extract_image_for_clipboard(&session.model().pages[0], 0)
                .unwrap()
        );
        if path.is_empty() {
            assert!(w < h);
        } else {
            for row in pixels.rgba().chunks_exact(w as usize * 4) {
                assert!(row[..w as usize / 2 * 4].iter().all(|c| *c == 0));
            }
        }
        for pixel in pixels.rgba().as_chunks::<4>().0 {
            assert_eq!(pixel[..3], if pixel[3] == 0 { [0; 3] } else { [120; 3] });
        }
        let edit = session.model().turn_pages(0..1, 1).unwrap();
        session.commit(edit).unwrap();
        let turned = file.extract_image(&session.model().pages[0], 0).unwrap();
        assert_eq!(turned.size(), (h, w));
        let before = RgbaImage::from_raw(w, h, pixels.rgba().to_vec()).unwrap();
        assert_eq!(
            image::imageops::rotate90(&before).as_raw().as_slice(),
            turned.rgba()
        );
    }
}

#[test]
fn refuses_unknown_masks_non_rectangular_clips_and_redactions() {
    let gray = "x".repeat(100);
    for (clip, state, mask) in [
        ("", "", "/SMask<</Broken true>>"),
        ("50 80 m 220 80 l 60 290 l h W n", "", ""),
        ("", "/BM/Multiply", ""),
        ("", "/ca 0", ""),
    ] {
        let (file, doc) = sample("", clip, state, mask, &gray);
        assert!(
            file.extract_image(&doc.pages[0], 0).is_err(),
            "{clip}{state}{mask}"
        );
    }
    let (file, doc) = sample("", "", "", "", &gray);
    let mut session = PdfSession::new(doc);
    let area = session.model().pages[0].images[0];
    let mark = session.model().redact(0, area, Caption::default()).unwrap();
    session.commit(mark).unwrap();
    assert!(file.extract_image(&session.model().pages[0], 0).is_err());
}
