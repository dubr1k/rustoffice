//! Один жест обрезки выделенного рисунка. До отпускания показываем только контур.
use super::{Address, Mark, Objects};
use crate::view::{WriterView, commit};
use egui::{CursorIcon, Key, Painter, Pos2, Rect, Response, Stroke, Ui, Vec2, vec2};
use ro_session::Revision;
use ro_writer::shapes::{Crop, CropFrame, CropRule};
use ro_writer::{Document, LayoutEdit, PictureLook, WriterSession};

type Grip = (i8, i8);
const GRIPS: [Grip; 8] = [
    (-1, -1),
    (0, -1),
    (1, -1),
    (1, 0),
    (1, 1),
    (0, 1),
    (-1, 1),
    (-1, 0),
];

pub(super) struct Drag {
    revision: Revision,
    address: Address,
    grip: Grip,
    frame: CropFrame,
    from: Pos2,
    preview: Crop,
}

fn frame(mark: Mark, document: &Document) -> Option<CropFrame> {
    let look = document.picture_look(&mark.address.selection())?;
    let size = mark.address.object(document)?.size?;
    let scale = mark.rect.width() / look.bounds(size).0.max(0.01);
    Some(CropFrame {
        size: [size.0, size.1].map(|n| f64::from(n * scale)),
        rotation: look.rotation,
        flips: look.flips,
        crop: look.crop.into(),
    })
}

fn handle(mark: Mark, frame: CropFrame, grip: Grip, preview: Crop) -> Option<Pos2> {
    let [x, y] = frame.handle(grip, preview)?;
    Some(mark.rect.center() + vec2(x as f32, y as f32))
}

impl Objects {
    pub(crate) fn crop_outline(
        &self,
        painter: &Painter,
        document: &Document,
        mark: Mark,
        line: Stroke,
    ) {
        let drag = self.crop.as_ref().filter(|d| d.address == mark.address);
        if drag.is_none() && !painter.ctx().input(|i| i.modifiers.alt) {
            return;
        }
        let Some(frame) = frame(mark, document) else {
            return;
        };
        let preview = drag.map_or(frame.crop, |d| d.preview);
        let mut points = Vec::with_capacity(8);
        for grip in GRIPS {
            let Some(point) = handle(mark, frame, grip, preview) else {
                return;
            };
            painter.rect_filled(
                Rect::from_center_size(point, Vec2::splat(8.)),
                1.,
                line.color,
            );
            points.push(point);
        }
        painter.add(egui::Shape::closed_line(points, line));
    }
}

impl WriterView {
    pub(super) fn crop_pointer(
        &mut self,
        ui: &Ui,
        session: &mut WriterSession,
        response: &Response,
        point: Pos2,
        editable: bool,
    ) -> bool {
        if let Some(mut drag) = self.objects.crop.take() {
            ui.ctx().request_repaint();
            let selection = drag.address.selection();
            if !editable
                || drag.revision != session.revision()
                || *session.selection() != selection
                || ui.input(|i| i.key_pressed(Key::Escape))
            {
                return true;
            }
            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
            let d = point - drag.from;
            drag.preview = drag
                .frame
                .drag(drag.grip, [d.x.into(), d.y.into()], CropRule::KeepScale)
                .unwrap_or(drag.frame.crop);
            if ui.input(|i| i.pointer.primary_down()) {
                self.objects.crop = Some(drag);
            } else if drag.preview != drag.frame.crop
                && ui.input(|i| i.pointer.primary_released())
                && let Some(known) = session.model().picture_look(&selection)
            {
                let look = PictureLook {
                    crop: drag.preview.sides(),
                    ..known
                };
                let edit = session
                    .model()
                    .layout_edit(&selection, &LayoutEdit::CropImage(look.shown_crop()));
                self.refuse(edit.and_then(|edit| commit(session, edit, None)));
            }
            return true;
        }
        if !editable || self.objects.held.is_some() || !ui.input(|i| i.modifiers.alt) {
            return false;
        }
        let doc = session.model();
        let Some(address) = Address::selected(doc, session.selection()) else {
            return false;
        };
        for mark in self
            .objects
            .marks
            .iter()
            .rev()
            .copied()
            .filter(|m| m.address == address)
        {
            let Some(frame) = frame(mark, doc) else {
                continue;
            };
            let near = |&grip: &Grip| {
                handle(mark, frame, grip, frame.crop).is_some_and(|p| point.distance(p) <= 7.)
            };
            let Some(grip) = GRIPS.into_iter().find(near) else {
                continue;
            };
            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
            if response.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_pressed()) {
                response.request_focus();
                self.objects.crop = Some(Drag {
                    revision: session.revision(),
                    address,
                    grip,
                    frame,
                    from: point,
                    preview: frame.crop,
                });
                self.settle();
            }
            return true;
        }
        false
    }
}
