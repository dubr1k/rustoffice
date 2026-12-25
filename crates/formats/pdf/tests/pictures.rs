//! Изображение на странице: место, поворот, прозрачность и отказы.

use std::io::Cursor;

use image::codecs::jpeg::JpegEncoder;
use image::metadata::Orientation;
use image::{DynamicImage, ImageEncoder, ImageFormat, Rgb, RgbImage, Rgba, RgbaImage};
use ro_codecs::Limits;
use ro_pdf::{AnnotationKind, PdfSession, Rect};
use ro_pdf_format::{PdfError, PdfFile, read_picture};
use ro_render_pdf::Renderer;

const COLORS: [[u8; 3]; 4] = [[220, 20, 20], [20, 180, 20], [20, 20, 220], [230, 200, 20]];

/// Четыре цветные четверти: по ним видны и поворот, и отражение.
fn quarters() -> RgbImage {
    RgbImage::from_fn(80, 40, |x, y| {
        Rgb(COLORS[usize::from(x >= 40) + 2 * usize::from(y >= 20)])
    })
}

/// EXIF с единственной записью о повороте.
fn exif(orientation: u8) -> Vec<u8> {
    let mut data = b"MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0".to_vec();
    data.extend_from_slice(&[orientation, 0, 0, 0, 0, 0, 0]);
    data
}

fn jpeg(orientation: u8) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut bytes, 95);
    encoder.set_exif_metadata(exif(orientation)).unwrap();
    encoder.encode_image(&quarters()).unwrap();
    bytes
}

fn png(image: DynamicImage) -> Vec<u8> {
    let mut bytes = Vec::new();
    let target = &mut Cursor::new(&mut bytes);
    image.write_to(target, ImageFormat::Png).unwrap();
    bytes
}

/// Пустые страницы с каждым поворотом и сдвинутым началом координат.
fn blank() -> Vec<u8> {
    let mut objects = vec![
        "<</Type/Catalog/Pages 2 0 R>>".to_owned(),
        "<</Type/Pages/Count 4/Kids[3 0 R 4 0 R 5 0 R 6 0 R]/MediaBox[10 20 310 420]>>".to_owned(),
    ];
    for turn in [0, 90, 180, 270] {
        objects.push(format!("<</Type/Page/Parent 2 0 R/Rotate {turn}>>"));
    }
    let mut output = b"%PDF-1.5\n".to_vec();
    let mut table = "xref\n0 7\n0000000000 65535 f \n".to_owned();
    for (index, body) in objects.iter().enumerate() {
        table.push_str(&format!("{:010} 00000 n \n", output.len()));
        output.extend_from_slice(format!("{} 0 obj\n{body}\nendobj\n", index + 1).as_bytes());
    }
    let start = output.len();
    let tail = format!("{table}trailer\n<</Size 7/Root 1 0 R>>\nstartxref\n{start}\n%%EOF");
    output.extend_from_slice(tail.as_bytes());
    output
}

/// Вставляет изображение, записывает файл и рисует место вставки.
fn insert(page: usize, area: Rect, bytes: Vec<u8>) -> (RgbaImage, Vec<u8>) {
    let source = blank();
    let (file, document) = PdfFile::open(source.clone(), Limits::default()).unwrap();
    let mut session = PdfSession::new(document);
    let picture = read_picture(bytes).unwrap();
    let edit = session
        .model()
        .insert_picture(page, Some(area), picture, "Печать", "Анна");
    session.commit(edit.unwrap()).unwrap();
    let saved = file.write(session.model()).unwrap();
    assert!(saved.starts_with(&source));
    let (_, reopened) = PdfFile::open(saved.clone(), Limits::default()).unwrap();
    let mark = &reopened.pages[page].annotations[0];
    let known = (mark.kind, mark.contents.as_str(), mark.author.as_str());
    assert_eq!(known, (AnnotationKind::Stamp, "Печать", "Анна"));
    let drawn = Renderer::open(saved.clone().into()).unwrap();
    let drawn = drawn.region(page, mark.rect, 1.0).unwrap();
    let (width, height) = (drawn.width as u32, drawn.height as u32);
    let drawn = RgbaImage::from_raw(width, height, drawn.pixels).unwrap();
    assert!(session.undo());
    assert_eq!(file.write(session.model()).unwrap(), source);
    (drawn, saved)
}

fn close(a: Rgba<u8>, b: Rgba<u8>) -> bool {
    a.0.iter().zip(b.0).all(|(a, b)| a.abs_diff(b) < 24)
}

#[test]
fn flattened_copy_keeps_the_stamp_on_every_rotated_page_as_page_content() {
    let area = Rect::new(44., 60., 80., 40.);
    for page in 0..4 {
        let (drawn, saved) = insert(page, area, png(DynamicImage::from(quarters())));
        let (file, _) = PdfFile::open(saved.clone(), Limits::default()).unwrap();
        let bytes = file.flattened().unwrap();
        assert_eq!(file.bytes().as_ref(), saved);
        let (flat, doc) = PdfFile::open(bytes.clone(), Limits::default()).unwrap();
        assert!(doc.pages[page].annotations.is_empty());
        assert_eq!(flat.flattened().unwrap(), bytes);
        let rendered = Renderer::open(bytes.into())
            .unwrap()
            .region(page, area, 1.)
            .unwrap();
        assert_eq!(drawn.as_raw(), &rendered.pixels);
        let raster = flat.extract_image(&doc.pages[page], 0).unwrap();
        assert_eq!(raster.size(), (80, 40));
    }
}

#[test]
fn flattening_does_not_cover_up_pending_redactions_or_discard_comments() {
    let (file, doc) = PdfFile::open(blank(), Limits::default()).unwrap();
    for kind in [AnnotationKind::Redaction, AnnotationKind::Note] {
        let mut session = PdfSession::new(doc.clone());
        let edit = doc.annotate(0, kind, Rect::new(20., 80., 55., 44.), "test", "reviewer");
        session.commit(edit.unwrap()).unwrap();
        let bytes = file.write(session.model()).unwrap();
        let (marked, _) = PdfFile::open(bytes, Limits::default()).unwrap();
        assert!(marked.flattened().is_err());
    }
}

#[test]
fn every_rotation_is_drawn_upright() {
    for page in 0..4 {
        for orientation in 1..=8 {
            let mut expected = DynamicImage::from(quarters());
            expected.apply_orientation(Orientation::from_exif(orientation).unwrap());
            let expected = expected.into_rgba8();
            let (width, height) = expected.dimensions();
            let area = Rect::new(50.0, 60.0, width as f32, height as f32);
            let (drawn, _) = insert(page, area, jpeg(orientation));
            assert_eq!(drawn.dimensions(), (width, height));
            for (x, y) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let (x, y) = (width / 4 + x * width / 2, height / 4 + y * height / 2);
                let (a, b) = (*drawn.get_pixel(x, y), *expected.get_pixel(x, y));
                assert!(close(a, b), "{page} {orientation}: {a:?} {b:?}");
            }
        }
    }
}

#[test]
fn jpeg_keeps_its_stream_without_private_data() {
    let bytes = jpeg(6);
    let (_, saved) = insert(0, Rect::new(10.0, 10.0, 100.0, 100.0), bytes.clone());
    let has = |data: &[u8], part: &[u8]| data.windows(part.len()).any(|at| at == part);
    let scan = bytes
        .windows(2)
        .position(|pair| pair == [0xFF, 0xDA])
        .unwrap();
    assert!(has(&saved, &bytes[scan..]));
    assert!(has(&bytes, b"Exif") && !has(&saved, b"Exif"));
}

#[test]
fn transparency_shows_the_page() {
    let image = RgbaImage::from_fn(40, 40, |x, _| {
        Rgba([200, 30, 30, if x < 20 { 255 } else { 0 }])
    });
    let area = Rect::new(20.0, 20.0, 40.0, 40.0);
    let (drawn, _) = insert(1, area, png(image.into()));
    assert!(close(*drawn.get_pixel(10, 20), Rgba([200, 30, 30, 255])));
    assert!(close(*drawn.get_pixel(30, 20), Rgba([255; 4])));
    let gray = image::GrayImage::from_pixel(40, 40, image::Luma([90]));
    let (drawn, _) = insert(0, area, png(gray.into()));
    assert!(close(*drawn.get_pixel(20, 20), Rgba([90, 90, 90, 255])));
}

#[test]
fn picture_is_fitted_without_distortion() {
    let (_, document) = PdfFile::open(blank(), Limits::default()).unwrap();
    let place = |area: Option<Rect>, side: (u32, u32)| {
        let image = RgbImage::new(side.0, side.1);
        let picture = read_picture(png(image.into())).unwrap();
        let mut session = PdfSession::new(document.clone());
        let edit = session.model().insert_picture(0, area, picture, "", "");
        session.commit(edit.unwrap()).unwrap();
        session.model().pages[0].annotations[0].rect
    };
    let area = Rect::new(100.0, 100.0, 60.0, 60.0);
    assert_eq!(
        place(Some(area), (80, 40)),
        Rect::new(100.0, 115.0, 60.0, 30.0)
    );
    // Без области: середина страницы 300 × 400, не больше её половины.
    assert_eq!(place(None, (80, 40)), Rect::new(120.0, 185.0, 60.0, 30.0));
    assert_eq!(
        place(None, (4000, 2000)),
        Rect::new(75.0, 162.5, 150.0, 75.0)
    );
}

#[test]
fn damaged_and_foreign_images_are_refused() {
    let whole = jpeg(1);
    let drawing = png(quarters().into());
    for bytes in [
        Vec::new(),
        b"GIF89a".to_vec(),
        b"<svg xmlns='http://www.w3.org/2000/svg'/>".to_vec(),
        whole[..whole.len() / 2].to_vec(),
        drawing[..drawing.len() / 2].to_vec(),
    ] {
        let error = read_picture(bytes).unwrap_err();
        assert!(matches!(error, PdfError::Picture(_)), "{error:?}");
    }
    // Заявленный размер не превращается в выделенную память.
    let mut bomb = drawing;
    bomb[16..24].copy_from_slice(&[0, 0, 0xFF, 0xFF, 0, 0, 0xFF, 0xFF]);
    assert!(read_picture(bomb).is_err());
}

#[test]
fn saved_picture_is_moved_and_replaced() {
    let area = Rect::new(20.0, 20.0, 40.0, 40.0);
    let bytes = png(DynamicImage::ImageRgb8(quarters()));
    for page in 0..2 {
        let (_, saved) = insert(page, area, bytes.clone());
        let (file, document) = PdfFile::open(saved, Limits::default()).unwrap();
        let mut session = PdfSession::new(document);
        let mark = session.model().pages[page].annotations[0].clone();
        let rect = Rect::new(50.0, 60.0, 20.0, 20.0);
        let edit = session.model().place_annotation(page, mark.id, rect);
        session.commit(edit.unwrap()).unwrap();
        // Объект в файле прежний, меняется только рамка.
        let moved = file.write(session.model()).unwrap();
        let (_, reopened) = PdfFile::open(moved, Limits::default()).unwrap();
        let known = &reopened.pages[page].annotations[0];
        assert_eq!(known.origin, mark.origin);
        assert!((known.rect.x - 50.0).abs() < 0.1 && (known.rect.width - 20.0).abs() < 0.1);
        let picture = read_picture(bytes.clone()).unwrap();
        let edit = session
            .model()
            .replace_picture(page, mark.id, picture, None);
        session.commit(edit.unwrap()).unwrap();
        let replaced = file.write(session.model()).unwrap();
        let (_, reopened) = PdfFile::open(replaced, Limits::default()).unwrap();
        let known = &reopened.pages[page].annotations;
        assert_eq!(known.len(), 1);
        assert_eq!(known[0].contents, "Печать");
        assert_ne!(known[0].origin, mark.origin);
    }
}

#[test]
fn copies_only_the_selected_stamp_before_and_after_saving() {
    let image = RgbaImage::from_fn(8, 4, |x, y| {
        Rgba([22 * x as u8, 50 * y as u8, 40, 35 * x as u8])
    });
    let cover = RgbaImage::from_pixel(8, 4, Rgba([40, 70, 90, 255]));
    for index in 0..4 {
        let (file, document) = PdfFile::open(blank(), Limits::default()).unwrap();
        let mut session = PdfSession::new(document);
        let area = Rect::new(25.0, 50.0, 120.0, 60.0);
        for source in [&image, &cover] {
            let picture = read_picture(png(source.clone().into())).unwrap();
            let edit = session
                .model()
                .insert_picture(index, Some(area), picture, "", "");
            session.commit(edit.unwrap()).unwrap();
        }
        let page = &session.model().pages[index];
        let copied = file.extract_stamp(page, &page.annotations[0]).unwrap();
        assert_eq!(copied.rgba(), image.as_raw());
        let saved = file.write(session.model()).unwrap();
        let (file, document) = PdfFile::open(saved, Limits::default()).unwrap();
        let mut session = PdfSession::new(document);
        let page = &session.model().pages[index];
        assert_eq!(
            file.extract_stamp(page, &page.annotations[0]).unwrap(),
            copied
        );
        let top = file.extract_stamp(page, &page.annotations[1]).unwrap();
        assert_eq!(top.rgba(), cover.as_raw());
        let edit = session.model().turn_pages(index..index + 1, 1).unwrap();
        session.commit(edit).unwrap();
        let page = &session.model().pages[index];
        let rotated = file.extract_stamp(page, &page.annotations[0]).unwrap();
        assert_eq!(rotated.size(), (4, 8));
        assert_eq!(rotated.rgba(), image::imageops::rotate90(&image).as_raw());
    }
}
