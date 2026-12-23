//! Объекты листа в том порядке, в каком они лежат друг на друге.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use egui::{Color32, ColorImage, Painter, Rect, Stroke, StrokeKind, Vec2};
use ro_calc::Value;
use ro_sheets::{ChartObject, SheetFigure, SheetLayout, Workbook};
use ro_view_kit::{FigureBrush, Kit, Vectors, paint_chart};

use crate::picture::ObjectId;
use crate::view::SheetsView;

/// Чем рисовать фигуры листа.
#[derive(Default)]
pub(crate) struct Figures {
    vectors: RefCell<Vectors>,
    /// Изображения заливок, готовые к этому кадру.
    pub images: HashMap<String, Arc<ColorImage>>,
}

/// Снизу вверх. Новые объекты лежат над теми, что уже записаны в файле.
pub(crate) fn stacked(layout: &SheetLayout) -> Vec<ObjectId> {
    let place = |origin: Option<usize>| origin.unwrap_or(usize::MAX);
    let charts = layout.charts.iter();
    let charts = charts.map(|own| (place(own.place), ObjectId::Chart(own.id)));
    let pictures = layout.pictures.iter();
    let pictures = pictures.map(|own| (place(own.origin), ObjectId::Picture(own.id)));
    let figures = layout.figures.iter();
    let figures = figures.map(|own| (place(own.origin), ObjectId::Figure(own.id)));
    let slicers = layout.slicers.iter();
    let slicers = slicers.map(|own| (place(own.origin), ObjectId::Slicer(own.id)));
    let all = charts.chain(pictures).chain(figures).chain(slicers);
    let mut all: Vec<(usize, ObjectId)> = all.collect();
    all.sort_by_key(|(place, _)| *place);
    all.into_iter().map(|(_, id)| id).collect()
}

impl SheetsView {
    /// `place` — угол сетки на экране и точек экрана в пункте.
    pub(crate) fn paint_objects(
        &self,
        painter: &Painter,
        (book, layout): (&Workbook, &SheetLayout),
        place: (Vec2, f32),
        kit: &mut Kit,
    ) {
        for id in stacked(layout) {
            match id {
                ObjectId::Chart(id) => {
                    let mut all = layout.charts.iter();
                    if let Some(own) = all.find(|own| own.id == id) {
                        self.paint_sheet_chart(painter, own, place, kit);
                    }
                }
                ObjectId::Picture(id) => {
                    let mut all = layout.pictures.iter();
                    if let Some(own) = all.find(|own| own.id == id) {
                        self.paint_picture(painter, own, place, kit);
                    }
                }
                ObjectId::Figure(id) => {
                    let mut all = layout.figures.iter();
                    if let Some(own) = all.find(|own| own.id == id) {
                        self.paint_figure(painter, book, own, place, kit);
                    }
                }
                ObjectId::Slicer(id) => {
                    let mut all = layout.slicers.iter();
                    if let Some(own) = all.find(|own| own.id == id) {
                        self.paint_slicer(painter, book, own, place, kit);
                    }
                }
            }
        }
    }

    fn paint_sheet_chart(
        &self,
        painter: &Painter,
        own: &ChartObject,
        (origin, scale): (Vec2, f32),
        kit: &Kit,
    ) {
        let rect = self.chart_rect(own, scale).translate(origin);
        if !rect.intersects(painter.clip_rect()) {
            return;
        }
        let language = kit.language;
        let number = |value: f64| {
            let value = Value::Number(ro_calc::numeric::round15(value));
            let text = ro_calc::coerce::to_text(&value, language);
            text.unwrap_or_default().to_string()
        };
        painter.rect_filled(rect, 2.0, Color32::WHITE);
        let border = Stroke::new(1.0, Color32::from_rgb(0xC8, 0xC8, 0xC4));
        painter.rect_stroke(rect, 2.0, border, StrokeKind::Inside);
        paint_chart(painter, rect, scale, &own.chart, &number);
        self.paint_grips(painter, (ObjectId::Chart(own.id), rect), kit);
    }

    fn paint_figure(
        &self,
        painter: &Painter,
        book: &Workbook,
        own: &SheetFigure,
        (origin, scale): (Vec2, f32),
        kit: &mut Kit,
    ) {
        let rect: Rect = self.figure_rect(own, scale).translate(origin);
        let image = |name: &str| self.figures.images.get(name).cloned();
        let mut brush = FigureBrush {
            painter,
            fonts: &mut kit.fonts,
            vectors: &mut self.figures.vectors.borrow_mut(),
            theme: &book.scheme,
            image: &image,
            scale,
        };
        brush.paint(&own.art, rect);
        self.paint_grips(painter, (ObjectId::Figure(own.id), rect), kit);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ro_calc::SheetId;
    use ro_sheets::{ChartAnchor, Corner, FigureId, Placement, figures};

    fn figure(id: u32, origin: Option<usize>) -> SheetFigure {
        SheetFigure {
            id: FigureId(id),
            name: String::new(),
            description: String::new(),
            anchor: ChartAnchor::Sized {
                from: Corner::default(),
                width: 10.0,
                height: 10.0,
            },
            placement: Placement::Move,
            art: figures::Art::Figure(Box::default()),
            origin,
        }
    }

    #[test]
    fn new_objects_lie_above_the_ones_from_the_file() {
        let mut layout = SheetLayout::new(SheetId::default());
        layout.figures = vec![figure(1, None), figure(2, Some(3)), figure(3, Some(0))];
        let order = [3, 2, 1].map(|id| ObjectId::Figure(FigureId(id)));
        assert_eq!(stacked(&layout), order);
    }
}
