//! Готовые фигуры вычисляются по формулам стандарта.

use std::sync::Arc;

use ro_shapes::{
    Definition, Geometry, Outline, PathDefinition, Segment, Shade, Step, preset_names,
};

fn bounds(outline: &Outline) -> [f64; 4] {
    let mut area = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    let mut add = |x: f64, y: f64| {
        area = [
            area[0].min(x),
            area[1].min(y),
            area[2].max(x),
            area[3].max(y),
        ];
    };
    for segment in outline.figures.iter().flat_map(|figure| &figure.segments) {
        match segment {
            Segment::Move(x, y) | Segment::Line(x, y) => add(*x, *y),
            Segment::Cubic([_, _, _, _, x, y]) => add(*x, *y),
            Segment::Close => {}
        }
    }
    area
}

#[test]
fn every_preset_is_drawn_near_its_frame() {
    let names = preset_names();
    assert_eq!(names.len(), 187);
    for name in names {
        for (width, height) in [(300.0, 200.0), (200.0, 300.0), (1.0, 1.0), (0.0, 0.0)] {
            let outline = Geometry::preset(name).outline(width, height);
            assert!(!outline.figures.is_empty(), "{name}");
            let area = bounds(&outline);
            assert!(area.iter().all(|side| side.is_finite()), "{name} {area:?}");
            // Выноски по умолчанию выходят за рамку, но не дальше её размера.
            let reach = width.max(height) + 1.0;
            assert!(area[0] >= -reach && area[1] >= -reach, "{name} {area:?}");
            assert!(
                area[2] <= width + reach && area[3] <= height + reach,
                "{name} {area:?}"
            );
        }
    }
}

#[test]
fn rounded_rectangle_follows_its_adjustment() {
    let shape = Geometry::Preset {
        name: "roundRect".into(),
        adjust: vec![("adj".into(), 50_000)],
    };
    let outline = shape.outline(200.0, 100.0);
    let segments = &outline.figures[0].segments;
    assert_eq!(segments[0], Segment::Move(0.0, 50.0));
    let Segment::Cubic([.., x, y]) = segments[1] else {
        panic!("{segments:?}");
    };
    assert!((x - 50.0).abs() < 1e-6 && y.abs() < 1e-6, "{x} {y}");
    let sides = bounds(&outline).map(|side| (side * 1e6).round() / 1e6 + 0.0);
    assert_eq!(sides, [0.0, 0.0, 200.0, 100.0]);
    // Текст не заходит на скругления.
    assert!(outline.text[0] > 14.0 && outline.text[2] < 186.0);
}

#[test]
fn ellipse_arc_stays_on_the_ellipse() {
    let outline = Geometry::preset("ellipse").outline(400.0, 100.0);
    let mut count = 0;
    for segment in &outline.figures[0].segments {
        if let Segment::Cubic([.., x, y]) = segment {
            let place = ((x - 200.0) / 200.0).powi(2) + ((y - 50.0) / 50.0).powi(2);
            assert!((place - 1.0).abs() < 1e-9, "{x} {y}");
            count += 1;
        }
    }
    assert_eq!(count, 4);
}

#[test]
fn handle_is_dragged_to_the_pointer() {
    let shape = Geometry::preset("rightArrow");
    let (width, height) = (300.0, 100.0);
    let handles = shape.handles(width, height);
    assert_eq!(handles.len(), 2);
    let moved = shape.adjusted(0, (0.0, 10.0), width, height);
    let found = moved.handles(width, height)[0];
    assert!((found.1 - 10.0).abs() < 0.5, "{found:?}");
    // Предел формулы не даёт вывести точку за фигуру.
    let moved = shape.adjusted(0, (0.0, -500.0), width, height);
    assert!(moved.handles(width, height)[0].1.abs() < 0.5);
}

#[test]
fn numbers_of_a_custom_shape_are_in_emu() {
    let point = |x: &str, y: &str| [x.to_owned(), y.to_owned()];
    let path = |side: Option<i64>| PathDefinition {
        width: side,
        height: side,
        shade: Shade::Normal,
        is_stroked: true,
        steps: vec![
            Step::Move(point("0", "0")),
            Step::Line(point("12700", "25400")),
            Step::Line(point("r", "b")),
        ],
    };
    let shape = |side| {
        Geometry::Custom(Arc::new(Definition {
            text: Some(["12700", "0", "r", "254000"].map(str::to_owned)),
            paths: vec![path(side)],
            ..Definition::default()
        }))
    };
    // Без своего размера контур живёт в размерах фигуры.
    let own = shape(None).outline(40.0, 20.0);
    assert_eq!(own.text, [1.0, 0.0, 40.0, 20.0]);
    let segments = &own.figures[0].segments;
    assert_eq!(segments[1], Segment::Line(1.0, 2.0));
    assert_eq!(segments[2], Segment::Line(40.0, 20.0));
    // Свой размер растягивается на всю фигуру.
    let own = shape(Some(25_400)).outline(40.0, 20.0);
    assert_eq!(own.figures[0].segments[1], Segment::Line(20.0, 20.0));
    // В других единицах контур тот же.
    let own = shape(None).outline_in((508_000.0, 254_000.0), 1.0);
    assert_eq!(own.text, [12_700.0, 0.0, 508_000.0, 254_000.0]);
}
