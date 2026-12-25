use egui::{Color32, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use ro_i18n::Language;
use ro_pdf::Page;
use ro_pdf_view::PdfView;

use super::{MM, Mode, Processing};

impl Processing {
    pub(super) fn preview(&mut self, ui: &mut Ui, view: &mut PdfView, page: &Page, l: Language) {
        let scale = (ui.available_width().min(280.) / page.width).min(178. / page.height);
        if !scale.is_finite() || scale <= 0. {
            return;
        }
        let (paper, response) = ui.allocate_exact_size(
            vec2(page.width * scale, page.height * scale),
            Sense::click_and_drag(),
        );
        let painter = ui.painter();
        painter.rect_filled(paper, 0., Color32::WHITE);
        view.thumbnail(ui, page, paper);
        let accent = ui.visuals().selection.stroke.color;
        let edge = Stroke::new(2., accent);
        let pointer = response.interact_pointer_pos().map(|p| paper.clamp(p));
        if self.mode == Mode::Split {
            if let Some(p) = pointer {
                self.split = ((p.x - paper.left()) / paper.width() * 100.).clamp(1., 99.);
            }
            let x = paper.left() + paper.width() * self.split / 100.;
            painter.line_segment([pos2(x, paper.top()), pos2(x, paper.bottom())], edge);
            painter.circle_filled(pos2(x, paper.center().y), 4., accent);
            response.on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
            return;
        }
        // При быстром жесте нажатие и отпускание попадают в один кадр.
        // К моменту отрисовки egui уже сбросил press_origin и dragged.
        let (press, end, down) = ui.input(|i| {
            let press = i.events.iter().find_map(|e| match e {
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    ..
                } => Some(*pos),
                _ => None,
            });
            (press, i.pointer.interact_pos(), i.pointer.primary_down())
        });
        if press.is_some() {
            self.anchor = press.filter(|p| {
                response.interact_rect.contains(*p)
                    && ui.ctx().layer_id_at(*p) == Some(ui.layer_id())
            });
        }
        if matches!(self.mode, Mode::Perspective | Mode::Book) {
            let cursor = if self.mode == Mode::Book {
                self.book.show(ui, paper, self.anchor, end, down);
                egui::CursorIcon::ResizeVertical
            } else {
                self.corners.show(ui, paper, self.anchor, end, down);
                egui::CursorIcon::Crosshair
            };
            if !down {
                self.anchor = None;
            }
            response.on_hover_cursor(cursor);
            return;
        }
        if let (Some(anchor), Some(p)) = (self.anchor, end.map(|p| paper.clamp(p))) {
            let crop = Rect::from_two_pos(paper.clamp(anchor), p);
            if crop.width() > 3. && crop.height() > 3. {
                self.sides = [
                    crop.left() - paper.left(),
                    crop.top() - paper.top(),
                    paper.right() - crop.right(),
                    paper.bottom() - crop.bottom(),
                ]
                .map(|px| px * MM / scale);
            }
        }
        if !down {
            self.anchor = None;
        }
        let [left, top, right, bottom] = self.sides.map(|v| v * scale / MM);
        let crop = Rect::from_min_max(paper.min + vec2(left, top), paper.max - vec2(right, bottom));
        if crop.is_positive() {
            for shade in [
                Rect::from_min_max(paper.min, pos2(paper.right(), crop.top())),
                Rect::from_min_max(pos2(paper.left(), crop.bottom()), paper.max),
                Rect::from_min_max(pos2(paper.left(), crop.top()), crop.left_bottom()),
                Rect::from_min_max(crop.right_top(), pos2(paper.right(), crop.bottom())),
            ] {
                painter.rect_filled(shade, 0., Color32::from_black_alpha(135));
            }
            painter.rect_stroke(crop, 0., edge, StrokeKind::Inside);
        }
        response.on_hover_cursor(egui::CursorIcon::Crosshair);
        ui.weak(l.pick(
            "Протяните рамку на миниатюре или задайте поля.",
            "Drag a frame on the preview or enter margins.",
        ));
    }
}
