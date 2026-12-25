//! Направляющие поверх исходного скана показывают строки, которые
//! после выпрямления будут горизонтальными.
use egui::{Color32, Pos2, Rect, Shape, Slider, Stroke, Ui, pos2};
use ro_export::PdfProcess;
use ro_i18n::Language;

#[derive(Default)]
pub(super) struct Book {
    right: bool,
    bend: f32,
    start: Option<f32>,
}

impl Book {
    fn action(&self) -> PdfProcess {
        PdfProcess::Book {
            right: self.right,
            bend: self.bend,
        }
    }

    fn drag(&mut self, paper: Rect, press: Option<Pos2>, end: Option<Pos2>, down: bool) {
        if let (Some(anchor), Some(cursor)) = (press, end) {
            self.right = anchor.x > paper.center().x;
            let start = *self.start.get_or_insert(self.bend);
            let shift = (cursor.y - anchor.y) / paper.height() * 100.;
            let limit = PdfProcess::MAX_BOOK_BEND;
            self.bend = ((start + shift).clamp(-limit, limit) * 10.).round() / 10.;
        }
        if !down || press.is_none() {
            self.start = None;
        }
    }

    pub(super) fn show(
        &mut self,
        ui: &Ui,
        paper: Rect,
        press: Option<Pos2>,
        end: Option<Pos2>,
        down: bool,
    ) {
        self.drag(paper, press, end, down);
        let pen = ui.painter();
        let accent = ui.visuals().selection.stroke.color;
        let action = self.action();
        let point = |x: f32, row: f32| {
            let y = action.book_source_y(x, row).unwrap_or(row);
            pos2(
                paper.left() + paper.width() * x,
                paper.top() + paper.height() * y,
            )
        };
        let spine = if self.right { 1. } else { 0. };
        pen.line_segment(
            [point(spine, 0.), point(spine, 1.)],
            Stroke::new(3., accent),
        );
        for row in [0.2, 0.35, 0.5, 0.65, 0.8] {
            let path: Vec<_> = (0..=32).map(|i| point(i as f32 / 32., row)).collect();
            let width = if row == 0.5 { 2. } else { 1. };
            pen.add(Shape::line(
                path.clone(),
                Stroke::new(width + 1.5, Color32::BLACK),
            ));
            pen.add(Shape::line(path, Stroke::new(width, accent)));
        }
        let mut handle = point(spine, 0.5);
        // Оставляем маркер внутри миниатюры, даже если она у края панели.
        let inset = 5_f32.min(paper.width() / 2.);
        handle.x += if self.right { -inset } else { inset };
        pen.circle_filled(handle, 5., accent);
        pen.circle_stroke(handle, 5., Stroke::new(1.5, Color32::WHITE));
    }

    pub(super) fn edit(&mut self, ui: &mut Ui, l: Language) -> PdfProcess {
        ui.horizontal_wrapped(|ui| {
            ui.label(l.pick("Корешок", "Spine"));
            ui.selectable_value(&mut self.right, false, l.pick("Слева", "Left"));
            ui.selectable_value(&mut self.right, true, l.pick("Справа", "Right"));
        });
        let limit = PdfProcess::MAX_BOOK_BEND;
        ui.add(
            Slider::new(&mut self.bend, -limit..=limit)
                .step_by(0.1)
                .suffix("%")
                .text(l.pick("Изгиб", "Bend")),
        );
        ui.weak(l.pick(
            "Перетащите точку вдоль корешка, чтобы линии повторили изгиб строк. Плюс — изгиб вниз, минус — вверх. В копии линии станут прямыми.",
            "Drag the dot along the spine to match the curved lines of text. Positive bends point down, negative bends point up. The copy straightens these lines.",
        ));
        ui.weak(l.pick(
            "Сторона и изгиб в процентах высоты одинаковы для всех выбранных страниц.",
            "The same side and bend as a percentage of page height apply to all selected pages.",
        ));
        if ui
            .add_enabled(
                self.bend != 0.,
                egui::Button::new(l.pick("Сбросить изгиб", "Reset bend")),
            )
            .clicked()
        {
            self.bend = 0.;
        }
        self.action()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn book_drag_tracks_the_chosen_spine_and_accepts_a_fast_release() {
        let paper = Rect::from_min_max(pos2(0., 0.), pos2(100., 200.));
        let mut book = Book::default();
        assert!(book.action().validate().is_err());
        let anchor = Some(pos2(99., 100.));
        book.drag(paper, anchor, Some(pos2(90., 116.)), false);
        assert_eq!(
            book.action(),
            PdfProcess::Book {
                right: true,
                bend: 8.
            }
        );
        let left = Some(pos2(1., 116.));
        book.drag(paper, left, Some(pos2(5., 100.)), true);
        book.drag(paper, left, Some(pos2(94., 90.)), false);
        assert_eq!(
            book.action(),
            PdfProcess::Book {
                right: false,
                bend: -5.
            }
        );
        book.drag(paper, left, Some(pos2(1., -100.)), false);
        assert_eq!(book.bend, -PdfProcess::MAX_BOOK_BEND);
    }
}
