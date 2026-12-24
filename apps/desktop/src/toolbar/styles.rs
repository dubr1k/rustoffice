//! Быстрые команды Writer. Рисуем кисти в цветах текущей темы.
use egui::{Align2, Button, Color32, Popup, Rect, Response, StrokeKind, Ui, vec2};
use ro_shell::{Action, Command};
use ro_writer::{LayoutEdit, StyleEdit};

use super::{Tools, hint};

impl Tools<'_> {
    pub(super) fn paragraph_menu(&mut self, ui: &mut Ui) {
        let ro_documents::OpenDocument::Writer(opened) = self.document else {
            return;
        };
        let doc = opened.session.model();
        let l = self.language;
        let title = l.pick("Отступы и интервалы", "Indents and spacing");
        let enabled = self.document.read_only().is_none() && doc.protection.is_none();
        let r = ui
            .add_enabled(
                enabled,
                Button::new("")
                    .min_size(vec2(38., 28.))
                    .frame_when_inactive(false),
            )
            .on_hover_text(title);
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, title));
        let c = r.rect.center();
        let stroke = ui.style().interact(&r).fg_stroke;
        let paint = ui.painter();
        paint.vline(c.x - 11., c.y - 7. ..=c.y + 7., stroke);
        for y in [-7., 7.] {
            for x in [-3., 3.] {
                paint.line_segment([c + vec2(-11., y), c + vec2(-11. + x, y * 0.55)], stroke);
            }
        }
        for y in [-6., 0., 6.] {
            paint.hline(c.x - 5. ..=c.x + 6., c.y + y, stroke);
        }
        for x in [9., 15.] {
            paint.line_segment([c + vec2(x, -1.), c + vec2(12., 2.)], stroke);
        }
        // Внутренние списки используют общий слот меню egui. Независимое
        // состояние оставляет форму на экране при выборе значения.
        let id = r.id.with(("paragraph-form", self.document.id()));
        let mut open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or_default();
        if r.clicked() {
            open = !open;
        }
        open &= enabled && ui.is_rect_visible(r.rect);
        Popup::from_response(&r)
            .open_bool(&mut open)
            .layout(egui::Layout::top_down(egui::Align::Min))
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                let Ok(p) = doc.paragraph(opened.session.selection().head.paragraph) else {
                    return;
                };
                ui.set_width(242.);
                ui.strong(title);
                ui.separator();
                egui::ScrollArea::vertical()
                    .max_height(380.)
                    .show(ui, |ui| {
                        crate::inspector::text::paragraph_fields(
                            ui,
                            l,
                            &doc.paragraph_format(p),
                            &p.format,
                            self.output,
                        );
                    });
            });
        ui.data_mut(|d| d.insert_temp(id, open));
    }

    pub(super) fn marks(&mut self, ui: &mut Ui, on: bool) {
        let title = hint(&Command::FormattingMarks, self.language, self.is_mac);
        let button =
            Button::new(egui::RichText::new("¶").size(if self.ribbon { 17. } else { 21. }))
                .frame_when_inactive(false)
                .selected(on)
                .min_size(vec2(29.0, 28.0));
        let response = ui.add(button);
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::accesskit::Role::Button, true, on, &title)
        });
        if response.on_hover_text(title).clicked() {
            self.output.push(Command::FormattingMarks.into());
        }
    }

    pub(super) fn writer_group(&mut self, ui: &mut Ui, on: bool) {
        self.marks(ui, on);
        self.style_buttons(ui);
    }

    pub(super) fn style_buttons(&mut self, ui: &mut Ui) {
        if !self.ribbon {
            ui.separator();
        }
        let title = self.language.pick("Стили абзаца", "Paragraph styles");
        let styles = brush(ui, title, false, true);
        Popup::menu(&styles).show(|ui| {
            self.style(ui);
            let commands = [
                Command::NewStyle,
                Command::Edit(Action::Styling(StyleEdit::Adopt)),
                Command::Edit(Action::Style(None)),
            ];
            for command in commands {
                let enabled = command.is_available(Some(self.document));
                let title = hint(&command, self.language, self.is_mac);
                if ui.add_enabled(enabled, Button::new(title)).clicked() {
                    self.output.push(command.into());
                    ui.close();
                }
            }
        });
        let title = hint(&Command::NewStyle, self.language, self.is_mac);
        if brush(
            ui,
            &title,
            true,
            Command::NewStyle.is_available(Some(self.document)),
        )
        .clicked()
        {
            self.output.push(Command::NewStyle.into());
        }
        if self.ribbon {
            return;
        }
        ui.separator();
        self.table(ui, |rows, columns| {
            Action::Layout(LayoutEdit::InsertTable(rows as u32, columns as u32))
        });
    }
}

fn brush(ui: &mut Ui, title: &str, square: bool, enabled: bool) -> Response {
    let width = if square { 34.0 } else { 45.0 };
    let button = Button::new("")
        .min_size(vec2(width, 28.0))
        .frame_when_inactive(false);
    let response = ui.add_enabled(enabled, button);
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Button, enabled, title));
    let painter = ui.painter();
    let ink = if enabled {
        ui.visuals().text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    let at = response.rect.left_center() + vec2(14.0, 0.0);
    if square {
        painter.rect_stroke(
            Rect::from_center_size(at, vec2(17.0, 17.0)),
            2.0,
            (1.4, ink),
            StrokeKind::Inside,
        );
    } else {
        painter.text(
            at,
            Align2::CENTER_CENTER,
            "A",
            ro_view_kit::control_font(ui, 21.0),
            ink,
        );
        painter.text(
            at + vec2(22.0, 0.0),
            Align2::CENTER_CENTER,
            "▾",
            ro_view_kit::control_font(ui, 13.0),
            ink,
        );
    }
    let tip = at + vec2(5.0, 8.0);
    painter.line_segment([tip, tip + vec2(10.0, -13.0)], (2.4, ink));
    painter.circle_filled(
        tip,
        3.2,
        if enabled {
            Color32::from_rgb(44, 158, 237)
        } else {
            ink
        },
    );
    response.on_hover_text(title)
}

pub(crate) fn paragraph(
    ui: &mut Ui,
    l: ro_i18n::Language,
    doc: &ro_writer::Document,
    current: &str,
) -> Option<Action> {
    let styles = || {
        doc.styles
            .iter()
            .filter(|s| s.kind == ro_writer::StyleKind::Paragraph)
    };
    let mut names: Vec<_> = styles().map(|s| s.display_name(l).into_owned()).collect();
    let count = names.len();
    names.extend(
        super::missing_headings(doc)
            .map(|level| ro_writer::Style::heading_name(level, l).to_string()),
    );
    let choice = super::typeface::pick(
        ui,
        l.pick("Стиль абзаца", "Paragraph style"),
        &names,
        current,
        false,
    )?;
    let index = names.iter().position(|name| name == &choice)?;
    if index < count {
        Some(Action::Style(Some(styles().nth(index)?.id.clone())))
    } else {
        Some(Action::Heading(
            super::missing_headings(doc).nth(index - count)?,
        ))
    }
}
