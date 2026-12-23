//! Координаты страницы: файл ↔ экран.

use hayro_interpret::TransformExt;
use hayro_interpret::hayro_syntax::page::Page;
use hayro_interpret::kurbo::{self, Affine, Point};
use ro_pdf::Rect;

/// Переводит координаты файла в пункты от левого верхнего угла страницы.
pub(crate) fn to_page(page: &Page<'_>) -> Affine {
    page.initial_transform(true).to_kurbo()
}

pub(crate) fn bounds(transform: Affine, rect: kurbo::Rect) -> Rect {
    let rect = transform.transform_rect_bbox(rect);
    let side = |value: f64| value as f32;
    Rect::new(
        side(rect.x0),
        side(rect.y0),
        side(rect.width()),
        side(rect.height()),
    )
}

/// Тот же перевод после поворота страницы на `turns` четвертей по часовой
/// стрелке. `size` — стороны страницы до поворота.
pub(crate) fn turned(base: Affine, size: (f32, f32), turns: u8) -> Affine {
    let (mut width, mut height) = size;
    let mut output = base;
    for _ in 0..turns % 4 {
        output = Affine::new([0.0, 1.0, -1.0, 0.0, f64::from(height), 0.0]) * output;
        (width, height) = (height, width);
    }
    output
}

/// Углы области в координатах файла: верхние, затем нижние, слева направо.
pub(crate) fn corners(to_page: Affine, rect: &Rect) -> [Point; 4] {
    let back = to_page.inverse();
    [
        (rect.x, rect.y),
        (rect.right(), rect.y),
        (rect.x, rect.bottom()),
        (rect.right(), rect.bottom()),
    ]
    .map(|(x, y)| back * Point::new(f64::from(x), f64::from(y)))
}
