//! Изображение страницы и её области.

use std::fmt::Write;

use ro_pdf::Rect;
use ro_render_pdf::{RenderError, Renderer};

/// Страница с чёрным прямоугольником 50×20 в точке (30, 40) от верхнего угла.
fn sample(rotation: u32) -> Vec<u8> {
    let content = "0 0 0 rg 30 340 50 20 re f";
    let objects = [
        "<</Type/Catalog/Pages 2 0 R>>".to_owned(),
        "<</Type/Pages/Count 1/Kids[3 0 R]>>".into(),
        format!(
            "<</Type/Page/Parent 2 0 R/Rotate {rotation}/MediaBox[0 0 300 400]/Contents 4 0 R>>"
        ),
        format!(
            "<</Length {}>>\nstream\n{content}\nendstream",
            content.len()
        ),
    ];
    let mut output = String::from("%PDF-1.5\n");
    let mut table = String::from("xref\n0 5\n0000000000 65535 f \n");
    for (index, body) in objects.iter().enumerate() {
        writeln!(table, "{:010} 00000 n ", output.len()).unwrap();
        write!(output, "{} 0 obj\n{body}\nendobj\n", index + 1).unwrap();
    }
    let start = output.len();
    write!(
        output,
        "{table}trailer\n<</Size 5/Root 1 0 R>>\nstartxref\n{start}\n%%EOF"
    )
    .unwrap();
    output.into_bytes()
}

/// Границы тёмных точек: слева, сверху, справа, снизу.
fn dark(image: &ro_render_pdf::Image) -> [usize; 4] {
    let gray = image.to_gray();
    assert_eq!(gray.len(), image.width * image.height);
    let mut bounds = [usize::MAX, usize::MAX, 0, 0];
    for (index, _) in gray.iter().enumerate().filter(|(_, light)| **light < 128) {
        let (x, y) = (index % image.width, index / image.width);
        bounds[0] = bounds[0].min(x);
        bounds[1] = bounds[1].min(y);
        bounds[2] = bounds[2].max(x + 1);
        bounds[3] = bounds[3].max(y + 1);
    }
    bounds
}

#[test]
fn page_and_region_share_coordinates() {
    let renderer = Renderer::open(sample(0).into()).unwrap();
    assert_eq!(renderer.page_count(), 1);
    let page = renderer.page(0, 2.0).unwrap();
    assert_eq!((page.width, page.height), (600, 800));
    assert_eq!(dark(&page), [60, 80, 160, 120]);
    let part = renderer
        .region(0, Rect::new(20.0, 30.0, 40.0, 40.0), 3.0)
        .unwrap();
    assert_eq!((part.width, part.height), (120, 120));
    assert_eq!(dark(&part), [30, 30, 120, 90]);
    assert!(part.pixels.chunks(4).all(|pixel| pixel[3] == 255));
}

#[test]
fn rotation_is_applied() {
    let renderer = Renderer::open(sample(90).into()).unwrap();
    let page = renderer.page(0, 1.0).unwrap();
    assert_eq!((page.width, page.height), (400, 300));
    assert_eq!(dark(&page), [340, 30, 360, 80]);
}

#[test]
fn wrong_requests_are_errors() {
    let renderer = Renderer::open(sample(0).into()).unwrap();
    assert_eq!(renderer.page(1, 1.0), Err(RenderError::UnknownPage));
    let region = |rect, scale| renderer.region(0, rect, scale).unwrap_err();
    let empty = Rect::new(0.0, 0.0, 0.0, 10.0);
    assert_eq!(region(empty, 1.0), RenderError::InvalidSize);
    let wrong = Rect::new(f32::NAN, 0.0, 10.0, 10.0);
    assert_eq!(region(wrong, 1.0), RenderError::InvalidSize);
    let page = Rect::new(0.0, 0.0, 300.0, 400.0);
    assert_eq!(region(page, 1000.0), RenderError::InvalidSize);
    assert_eq!(region(page, f32::NAN), RenderError::InvalidSize);
    assert!(Renderer::open(b"not a pdf".to_vec().into()).is_err());
}
