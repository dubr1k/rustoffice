//! Размер рисунка задаётся в модели один раз при отпускании. При наборе
//! в строке окончательную позицию после изменения ширины выбирает вёрстка.
use super::{Address, Mark, Objects};
use crate::view::{WriterView, commit};
use egui::{
    Color32, CursorIcon, Key, Painter, Pos2, Rect, Response, Stroke, StrokeKind, Ui, Vec2, vec2,
};
use ro_session::Revision;
use ro_writer::{Document, LayoutEdit, ObjectKind, WriterSession};

pub(super) struct Resize {
    revision: Revision,
    address: Address,
    start: Pos2,
    corner: Vec2,
    rect: Rect,
    width: f32,
    factor: f32,
}

fn corners(rect: Rect) -> [(Pos2, Vec2); 4] {
    [
        (rect.left_top(), vec2(-1., -1.)),
        (rect.right_top(), vec2(1., -1.)),
        (rect.left_bottom(), vec2(-1., 1.)),
        (rect.right_bottom(), vec2(1., 1.)),
    ]
}

fn size(document: &Document, address: Address) -> Option<(f32, f32)> {
    if address.object(document)?.kind != ObjectKind::Image {
        return None;
    }
    document.image_size(&address.selection())
}

impl Objects {
    pub(crate) fn resize_outline(
        &self,
        painter: &Painter,
        document: &Document,
        mark: Mark,
        line: Stroke,
    ) {
        if self.crop.is_some()
            || (self.resize.is_none() && painter.ctx().input(|i| i.modifiers.alt))
            || size(document, mark.address).is_none()
        {
            return;
        }
        let mut rect = mark.rect;
        if let Some(drag) = self.resize.as_ref().filter(|d| d.address == mark.address) {
            let shift = rect.size() * drag.corner * ((drag.factor - 1.) / 2.);
            rect = Rect::from_center_size(rect.center() + shift, rect.size() * drag.factor);
            painter.rect_stroke(rect, 0., line, StrokeKind::Outside);
        }
        for (center, _) in corners(rect) {
            painter.rect(
                Rect::from_center_size(center, Vec2::splat(9.)),
                1.,
                Color32::WHITE,
                line,
                StrokeKind::Inside,
            );
        }
    }
}

impl WriterView {
    pub(crate) fn resize_pointer(
        &mut self,
        ui: &Ui,
        session: &mut WriterSession,
        response: &Response,
        editable: bool,
    ) -> bool {
        let doc = session.model();
        let held = self.objects.resize.take();
        if !editable
            || self.objects.crop.is_some()
            || self.objects.held.is_some()
            || ui.input(|i| i.key_pressed(Key::Escape))
        {
            return held.is_some();
        }
        let Some(address) = Address::selected(doc, session.selection()) else {
            return held.is_some();
        };
        let Some((width, height)) = size(doc, address) else {
            return held.is_some();
        };
        let (press, release) = ro_view_kit::primary_edges(ui);
        let mut drag = if let Some(drag) = held {
            if drag.revision != session.revision() || drag.address != address || press.is_some() {
                return true;
            }
            drag
        } else {
            if ui.input(|i| i.modifiers.alt) || !response.enabled() {
                return false;
            }
            let Some(point) = press.or_else(|| response.hover_pos()) else {
                return false;
            };
            if !response.interact_rect.contains(point)
                || ui.ctx().layer_id_at(point) != Some(ui.layer_id())
            {
                return false;
            }
            let found = self
                .objects
                .marks
                .iter()
                .rev()
                .filter(|m| m.address == address)
                .find_map(|m| {
                    let (_, corner) = corners(m.rect)
                        .into_iter()
                        .filter(|(p, _)| p.distance(point) <= 8.)
                        .min_by(|(a, _), (b, _)| a.distance(point).total_cmp(&b.distance(point)))?;
                    Some((m.rect, corner))
                });
            let Some((rect, corner)) = found else {
                return false;
            };
            if press.is_none() {
                if ui.input(|i| i.pointer.primary_down()) {
                    return false;
                }
                ui.ctx().set_cursor_icon(cursor(corner));
                return true;
            }
            if release.is_none() && !response.is_pointer_button_down_on() {
                return false;
            }
            response.request_focus();
            self.settle();
            Resize {
                revision: session.revision(),
                address,
                start: point,
                corner,
                rect,
                width,
                factor: 1.,
            }
        };
        ui.ctx().set_cursor_icon(cursor(drag.corner));
        let end = release.or_else(|| ui.input(|i| i.pointer.latest_pos()));
        let Some(end) = end else { return true };
        let delta = (end - drag.start) * drag.corner;
        let change = (f64::from(delta.x), f64::from(delta.y));
        let rect = drag.rect;
        let ratio =
            ro_view_kit::corner_scale((rect.width().into(), rect.height().into()), change, 0.)
                as f32;
        let least = (1. / width.min(height)).min(1.);
        let most = (1584. / width.max(height)).max(1.);
        drag.factor = if delta.length() > super::LEAST {
            ratio.clamp(least, most)
        } else {
            1.
        };
        if release.is_some() {
            let n = (drag.width * drag.factor * 20.).round() as i32;
            if n != (width * 20.).round() as i32 {
                let edit = doc.layout_edit(session.selection(), &LayoutEdit::ImageWidth(n));
                self.refuse(edit.and_then(|edit| commit(session, edit, None)));
            }
        } else if ui.input(|i| i.pointer.primary_down()) {
            self.objects.resize = Some(drag);
        }
        true
    }
}

fn cursor(side: Vec2) -> CursorIcon {
    if side.x == side.y {
        CursorIcon::ResizeNwSe
    } else {
        CursorIcon::ResizeNeSw
    }
}
