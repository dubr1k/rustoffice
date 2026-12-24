//! Исходные данные для правки диаграмм и переноса между презентациями.

use ro_drawing::{
    Palette,
    chart::{Sources, apply_appearance},
};
use ro_opc::Package;
use ro_slides::shapes::Theme;
use ro_slides::{ShapeKind, Slide};

type Colors = ([[u8; 3]; 12], [u8; 12]);

pub(crate) fn attach<'a>(package: &Package, slides: impl Iterator<Item = (&'a mut Slide, Colors)>) {
    let mut sources = Sources::new(package);
    for (slide, (colors, map)) in slides {
        let mut palette = None;
        let mut pending: Vec<_> = slide.shapes.iter_mut().collect();
        while let Some(shape) = pending.pop() {
            if let Some(group) = &mut shape.group {
                pending.extend(&mut group.shapes);
            }
            if shape.kind == ShapeKind::Chart
                && let Some(part) = &shape.resource
            {
                shape.chart_source = sources.get(part);
                if let (Some(chart), Some(source)) =
                    (&mut shape.chart, shape.chart_source.as_deref())
                    && (source.style.is_some() || source.colors.is_some())
                {
                    let palette = palette.get_or_insert_with(|| {
                        Palette::of(&Theme {
                            colors,
                            map,
                            ..Theme::default()
                        })
                    });
                    apply_appearance(chart, source, palette, package.limits());
                }
            }
        }
    }
}
