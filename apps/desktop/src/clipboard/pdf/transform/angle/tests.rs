use super::super::{Task, apply as transform};
use super::*;
use ro_documents::{OpenDocument, OpenOptions};
use ro_pdf::{Part, Selection};
use ro_shell::actions;

const L: Language = Language::Russian;

#[test]
fn ignores_hidden_color_and_multiplies_existing_alpha() {
    let source = RgbaImage::from_fn(2, 1, |x, _| {
        if x == 0 {
            Rgba([233, 27, 0, 180])
        } else {
            Rgba([0, 255, 255, 0])
        }
    });
    assert_eq!(sample(&source, 0.5, 0., 0.5), Rgba([233, 27, 0, 45]));
    let rect = Rect::new(0., 0., 40., 20.);
    let (result, area) = apply(source.clone(), rect, rect, 0, 50, L).unwrap();
    assert_eq!(area, rect);
    assert_eq!(result.get_pixel(0, 0).0, [233, 27, 0, 90]);
    assert_eq!(result.get_pixel(1, 0).0, [0, 255, 255, 0]);
    let (rotated, _) = apply(source, rect, rect, 450, 100, L).unwrap();
    assert!(rotated.pixels().any(|pixel| pixel[3] == 0));
    for pixel in rotated.pixels().filter(|p| p[3] != 0) {
        assert_eq!(&pixel.0[..3], &[233, 27, 0]);
    }
}

#[test]
fn right_angles_keep_exact_pixels_and_fit_the_page() {
    let raw = RgbaImage::from_fn(8, 3, |x, y| Rgba([x as u8, y as u8, 217, 180]));
    let bounds = Rect::new(0., 0., 100., 60.);
    let rect = Rect::new(0., 0., 80., 30.);
    for (angle, expect) in [
        (900, imageops::rotate90(&raw)),
        (-900, imageops::rotate270(&raw)),
        (1800, imageops::rotate180(&raw)),
    ] {
        let (image, area) = apply(raw.clone(), rect, bounds, angle, 100, L).unwrap();
        assert_eq!(image, expect);
        if angle == 1800 {
            assert_eq!(area, rect);
        } else {
            assert_eq!(area, Rect::new(28.75, 0., 22.5, 60.));
        }
    }
}

#[test]
fn rotates_the_printed_shape_even_when_the_source_is_square() {
    let raw = RgbaImage::from_pixel(120, 120, Rgba([124, 74, 20, 255]));
    let rect = Rect::new(80., 120., 120., 60.);
    let bounds = Rect::new(0., 0., 500., 500.);
    let (result, area) = apply(raw, rect, bounds, -300, 70, L).unwrap();
    assert!((area.width - 133.92305).abs() < 0.01);
    assert!((area.height - 111.96152).abs() < 0.01);
    assert!((area.x + area.width / 2. - 140.).abs() < 0.01);
    assert!((area.y + area.height / 2. - 150.).abs() < 0.01);
    assert_eq!(result.dimensions(), (268, 224));
    assert_eq!(result.get_pixel(0, 0)[3], 0);
    assert!((178..=179).contains(&result.get_pixel(134, 112)[3]));
    assert!(result.get_pixel(50, 165)[3] > 0);
    assert_eq!(result.get_pixel(50, 55)[3], 0);
}

#[test]
fn checks_expanded_bitmap_before_allocating_and_rejects_bad_inputs() {
    let rect = Rect::new(0., 0., 16384., 1.);
    let task = |a, opacity, area| apply(RgbaImage::new(16384, 1), area, rect, a, opacity, L);
    assert!(task(450, 100, rect).is_err());
    assert!(task(90, 0, rect).is_err());
    assert!(task(1801, 100, rect).is_err());
    assert!(task(0, 100, rect).is_err());
    assert!(task(10, 101, rect).is_err());
    assert!(task(10, 100, Rect::new(0., 0., f32::NAN, 50.)).is_err());
    assert!(!fits(16385, 1));
    assert!(!fits(0, 10));
}

#[test]
fn page_image_survives_save_and_undo_restores_the_original() {
    let bytes = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/synthetic/F01.pdf"
    ));
    let mut doc = OpenDocument::open(bytes.as_slice(), &OpenOptions::default()).unwrap();
    let OpenDocument::Pdf(opened) = &mut doc else {
        unreachable!()
    };
    opened.session.select(Selection {
        page: 2,
        part: Some(Part::Image(0)),
        ..Selection::default()
    });
    let (place, rect) = actions::pdf_picture(&opened.session).unwrap();
    let page = &opened.session.model().pages[2];
    let original = opened.file.extract_image(page, 0).unwrap();
    let (w, h) = original.size();
    let raw = RgbaImage::from_raw(w, h, original.rgba().to_vec()).unwrap();
    let task = Task::Adjust {
        tenths: 225,
        opacity: 60,
    };
    let (picture, area) = transform(raw, rect, page.bounds(), task, L).unwrap();
    let expected = (picture.width, picture.height);
    actions::change_pdf_picture(&mut doc, place, picture, Some(area), L).unwrap();
    let saved = doc.write().unwrap();
    let OpenDocument::Pdf(reopened) = OpenDocument::open(saved, &OpenOptions::default()).unwrap()
    else {
        unreachable!()
    };
    let raster = reopened
        .file
        .extract_image(&reopened.session.model().pages[2], 0)
        .unwrap();
    assert_eq!(raster.size(), expected);
    let pixels = raster.rgba().as_chunks::<4>().0;
    assert!(pixels.iter().any(|p| p[3] == 0));
    assert!(pixels.iter().any(|p| p[3] == 153));
    assert!(doc.undo());
    let OpenDocument::Pdf(opened) = &doc else {
        unreachable!()
    };
    assert_eq!(
        opened
            .file
            .extract_image(&opened.session.model().pages[2], 0)
            .unwrap(),
        original
    );
}
