//! Заполнение бланка поверх скана. Поля PDF по-прежнему обслуживает Form.

use super::{
    Color32, CursorIcon, Drawn, FontId, Ink, Key, Kit, PagePlace, PdfSession, PdfView, Place,
    Point, Rect, Response, Selection, Spot, Stroke, StrokeKind, Ui,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlankTool {
    Text,
    Check,
    Cross,
}

#[derive(Default)]
pub(super) struct Blank {
    entry: Option<Entry>,
    ready: Option<Entry>,
}

struct Entry {
    page: usize,
    place: PagePlace,
    rect: Rect,
    text: String,
    started: bool,
    seen: bool,
}

impl PdfView {
    pub(super) fn blank_pointer(
        &mut self,
        tool: BlankTool,
        ui: &Ui,
        session: &PdfSession,
        response: &Response,
        place: Place,
    ) -> bool {
        self.grip = None;
        self.corner = None;
        if response.secondary_clicked() {
            return false;
        }
        let model = session.model();
        let Some((page, point)) = ro_view_kit::pointer_pos(ui, response)
            .or_else(|| response.hover_pos())
            .and_then(|at| self.locate(model, place, at, None))
        else {
            return true;
        };
        let sheet = &model.pages[page];
        if !sheet.bounds().contains(point)
            || sheet
                .widgets
                .iter()
                .any(|w| w.is_shown && w.rect.contains(point))
        {
            return true;
        }
        if sheet.annotation_at(point).is_some() || sheet.link_at(point).is_some() {
            return false;
        }
        ui.ctx().set_cursor_icon(if tool == BlankTool::Text {
            CursorIcon::Text
        } else {
            CursorIcon::Crosshair
        });
        if !response.clicked() {
            return true;
        }
        response.request_focus();
        self.blank.commit();
        if tool == BlankTool::Text {
            let h = ro_lettering::line_height(12.) + 4.;
            if sheet.width < 18. || sheet.height < h {
                return true;
            }
            let x = point.x.clamp(0., sheet.width - 18.);
            let y = (point.y - h * 0.5).clamp(0., sheet.height - h);
            let mut rect = Rect::new(x, y, (sheet.width - x).min(260.), h);
            for widget in sheet.widgets.iter().filter(|w| w.is_shown) {
                if rect.intersects(&widget.rect) {
                    rect.width = widget.rect.x - x;
                }
            }
            if rect.width >= 18. && !sheet.may_hide_data(&rect) {
                self.blank.entry = Some(Entry {
                    page,
                    place: sheet.place(),
                    rect,
                    text: String::new(),
                    started: false,
                    seen: false,
                });
            }
        } else if sheet.width >= 16. && sheet.height >= 16. {
            let x = point.x.clamp(8., sheet.width - 8.);
            let y = point.y.clamp(8., sheet.height - 8.);
            let p = |dx, dy| Point {
                x: x + dx,
                y: y + dy,
            };
            let strokes = match tool {
                BlankTool::Check => {
                    vec![vec![p(-5., 0.), p(-1.5, 4.)], vec![p(-1.5, 4.), p(5., -5.)]]
                }
                BlankTool::Cross => {
                    vec![vec![p(-5., -5.), p(5., 5.)], vec![p(-5., 5.), p(5., -5.)]]
                }
                BlankTool::Text => return true,
            };
            let ink = Ink {
                strokes,
                width: 1.55,
                opacity: 100,
            };
            if let Some(area) = ink.bounds()
                && !sheet.may_hide_data(&area)
                && !sheet
                    .widgets
                    .iter()
                    .any(|w| w.is_shown && area.intersects(&w.rect))
            {
                self.drawn = Some(Drawn {
                    page,
                    ink,
                    color: [25, 56, 136],
                    is_more: false,
                });
            }
        }
        true
    }
}

impl Blank {
    pub(super) fn show(&mut self, ui: &mut Ui, kit: &Kit, spot: Spot) {
        let Some(entry) = self.entry.as_mut().filter(|e| e.page == spot.page) else {
            return;
        };
        entry.seen = true;
        let rect = spot.place(&entry.rect);
        let id = ui.scope_id().with((
            "blank line",
            entry.page,
            entry.rect.x.to_bits(),
            entry.rect.y.to_bits(),
        ));
        let edit = ro_view_kit::singleline(&mut entry.text)
            .id(id)
            .font(FontId::proportional((12. * spot.scale).max(8.)))
            .text_color(Color32::BLACK)
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::symmetric(2, 0))
            .min_size(rect.size())
            .desired_width(rect.width());
        ui.painter().rect_filled(rect, 0., Color32::WHITE);
        ui.painter().rect_stroke(
            rect,
            0.,
            Stroke::new(1.5, kit.colors.focus),
            StrokeKind::Outside,
        );
        let response = ui.put(rect, edit);
        let name = kit.language.pick("Текст на бланке", "Form text");
        response.widget_info(|| {
            let mut info = egui::WidgetInfo::text_edit(true, &entry.text, &entry.text, name);
            info.label = Some(name.to_owned());
            info
        });
        if !std::mem::replace(&mut entry.started, true) {
            response.request_focus();
            return;
        }
        if response.lost_focus() {
            if ui.input(|i| i.key_pressed(Key::Escape)) {
                self.entry = None;
            } else {
                self.commit();
            }
        }
    }

    fn commit(&mut self) {
        if let Some(entry) = self.entry.take().filter(|e| !e.text.trim().is_empty()) {
            self.ready = Some(entry);
        }
    }

    pub(super) fn finish(&mut self, session: &mut PdfSession) -> Option<(usize, String)> {
        if self
            .entry
            .as_mut()
            .is_some_and(|e| !std::mem::take(&mut e.seen))
        {
            self.commit();
        }
        let Entry {
            page,
            place,
            mut rect,
            text,
            ..
        } = self.ready.take()?;
        let sheet = session.model().pages.get(page)?;
        if sheet.place() != place
            || sheet.may_hide_data(&rect)
            || session.model().read_only.is_some()
        {
            return None;
        }
        rect.width = (ro_lettering::width(&text, 12.).ceil() + 5.).clamp(18., rect.width);
        session.select(Selection {
            page,
            region: Some(rect),
            ..Selection::default()
        });
        Some((page, text))
    }
}
