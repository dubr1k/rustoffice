//! Запись рисунков двоичных файлов Office.

mod blips;
mod contour;
mod drawing;
mod preset;
mod shape;
mod table;

use ro_codecs::bytes::Put;

pub use blips::Blips;
pub use drawing::{Numbers, drawing, group, picture_group, space};
pub use shape::{Drawn, Ink, figure, turned};
pub use table::Table;

/// Версия записей, внутри которых лежат другие записи.
pub const CONTAINER: u8 = 15;

/// Запись с заголовком.
pub fn put(output: &mut Vec<u8>, (version, instance, kind): (u8, u16, u16), data: &[u8]) {
    output.put_u16(u16::from(version) | instance << 4);
    output.put_u16(kind);
    output.put_u32(data.len() as u32);
    output.put(data);
}

/// Запись из других записей.
pub fn container(kind: u16, instance: u16, data: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(data.len() + 8);
    put(&mut output, (CONTAINER, instance, kind), data);
    output
}

#[cfg(test)]
mod tests {
    use ro_figures::{Body, Figure};
    use ro_shapes::{Color, Fill, Geometry, Gradient, GradientKind, Line, Look, Rgba, Stop};

    use super::*;
    use crate::{Bounds, Paint, Store, shapes};

    struct Plain;

    impl Ink for Plain {
        fn color(&self, color: &Color) -> Rgba {
            color.resolve(&ro_shapes::Theme::default())
        }

        fn picture(&mut self, _: &str) -> Option<u32> {
            None
        }
    }

    impl Paint for Plain {
        fn scheme(&self, _: u8) -> Option<[u8; 3]> {
            None
        }

        fn picture(&self, _: u32) -> Option<String> {
            None
        }
    }

    fn sample(name: &str) -> Figure {
        Figure {
            geometry: Geometry::Preset {
                name: name.to_owned(),
                adjust: Vec::new(),
            },
            look: Look {
                fill: Fill::Solid(Color::rgb([10, 200, 30])),
                line: Line::solid(Color::rgb([1, 2, 3]), 25_400),
                ..Look::default()
            },
            rotation: 0,
            flips: (true, false),
            is_line: false,
            is_text_box: false,
            body: Some(Body::default()),
        }
    }

    #[test]
    fn a_figure_and_a_picture_are_read_back() {
        let size = (1_270_000.0, 635_000.0);
        let mut numbers = Numbers::default();
        let root = numbers.next(1);
        let mut children = Vec::new();
        // У последней фигуры номера в двоичном формате нет: остаётся контур.
        let names = ["ellipse", "trapezoid", "cloud"];
        for name in names {
            let mut own = Vec::new();
            let drawn = figure(&sample(name), size, &mut Plain);
            drawn.put(numbers.next(1), 0, &mut own);
            children.put(&container(crate::shape::SHAPE, 0, &own));
        }
        let data = drawing(&numbers, 1, root, &children, &[]);
        let read = shapes(&data);
        assert_eq!(read.len(), names.len());
        for (shape, name) in read.iter().zip(names) {
            let back = shape.figure(size, &Plain);
            let source = sample(name);
            assert_eq!(back.look.fill, source.look.fill);
            assert_eq!(back.look.line.width, source.look.line.width);
            assert_eq!(back.flips, source.flips);
        }
        assert_eq!(
            read[0].figure(size, &Plain).geometry,
            sample("ellipse").geometry
        );

        let mut blips = Blips::default();
        let data = b"\x89PNG\r\n\x1a\nbody";
        assert_eq!((blips.add(data), blips.add(data)), (Some(1), Some(1)));
        let list = blips.list();
        let store = Store::read(&picture_group(&numbers, &blips, &list), &[]);
        assert_eq!(store.get(1).unwrap().data, data);
        assert_eq!(turned(&Bounds::default(), true), Bounds::default());
    }

    #[test]
    fn powerpoint_draws_the_back_color_at_the_gradient_center() {
        let focus = [50_000; 4];
        for kind in [
            GradientKind::Rectangle { focus },
            GradientKind::Shape { focus },
        ] {
            let mut source = sample("rect");
            source.look.fill = Fill::Gradient(Gradient {
                kind,
                stops: vec![
                    Stop {
                        at: 0,
                        color: Color::rgb([255, 0, 0]),
                    },
                    Stop {
                        at: 100_000,
                        color: Color::rgb([0, 0, 255]),
                    },
                ],
                turns: true,
            });
            let size = (635_000.0, 635_000.0);
            let mut own = Vec::new();
            figure(&source, size, &mut Plain).put(1025, 0, &mut own);
            let shape = container(crate::shape::SHAPE, 0, &own);
            let data = drawing(&Numbers::default(), 1, 1024, &shape, &[]);
            let read = shapes(&data);
            // Сверяем и отдельные свойства: обратное чтение может скрыть инверсию.
            let props = &read[0].properties;
            assert_eq!(props.number(crate::id::FILL_BACK), Some(0x0000FF));
            assert_eq!(props.number(crate::id::FILL_COLOR), Some(0xFF0000));
            assert_eq!(read[0].figure(size, &Plain).look.fill, source.look.fill);
        }
    }

    /// Переход туда и обратно хранится двумя цветами, и читается тем же.
    #[test]
    fn a_mirrored_gradient_takes_two_colors() {
        let stop = |at, color| Stop {
            at,
            color: Color::rgb(color),
        };
        let gradient = |last| {
            Fill::Gradient(Gradient {
                kind: GradientKind::Linear {
                    angle: 5_400_000,
                    scaled: true,
                },
                stops: vec![stop(0, [9; 3]), stop(50_000, [90; 3]), stop(100_000, last)],
                turns: true,
            })
        };
        for (fill, focus) in [(gradient([9; 3]), 50), (gradient([7; 3]), 0)] {
            let mut source = sample("rect");
            source.look.fill = fill.clone();
            let size = (1_270_000.0, 635_000.0);
            let drawn = figure(&source, size, &mut Plain);
            let mut own = Vec::new();
            drawn.put(1025, 0, &mut own);
            let shape = container(crate::shape::SHAPE, 0, &own);
            let data = drawing(&Numbers::default(), 1, 1024, &shape, &[]);
            let read = shapes(&data);
            assert_eq!(
                read[0].properties.signed(crate::id::FILL_FOCUS),
                Some(focus)
            );
            assert_eq!(read[0].figure(size, &Plain).look.fill, fill);
        }
    }
}
