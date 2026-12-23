//! Исходные данные для правки диаграмм и переноса между презентациями.

use ro_drawing::chart::Sources;
use ro_opc::Package;
use ro_slides::{ShapeKind, Slide};

pub(crate) fn attach<'a>(package: &Package, slides: impl Iterator<Item = &'a mut Slide>) {
    let mut sources = Sources::new(package);
    for slide in slides {
        let mut pending: Vec<_> = slide.shapes.iter_mut().collect();
        while let Some(shape) = pending.pop() {
            if let Some(group) = &mut shape.group {
                pending.extend(&mut group.shapes);
            }
            if shape.kind == ShapeKind::Chart
                && let Some(part) = &shape.resource
            {
                shape.chart_source = sources.get(part);
            }
        }
    }
}
