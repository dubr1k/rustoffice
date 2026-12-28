//! Быстрый выбор и создание стилей абзаца в Writer.
use egui::{Button, Rect, Response, Ui, vec2};
use ro_shell::{Action, Command};
use ro_view_kit::{Icon, paint_icon};
use ro_writer::{LayoutEdit, StyleEdit};

use super::{Tools, hint};

impl Tools<'_> {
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
        let styles = style_button(
            ui,
            title,
            self.ribbon.then_some(self.language.pick("Стили", "Styles")),
            Icon::ParagraphStyles,
            true,
        );
        crate::popover::show(ui, &styles, None, |ui| {
            self.style(ui);
            ui.add_space(4.);
            let commands = [
                Command::NewStyle,
                Command::Edit(Action::Styling(StyleEdit::Adopt)),
                Command::Edit(Action::Style(None)),
            ];
            for command in commands {
                let enabled = command.is_available(Some(self.document));
                let title = hint(&command, self.language, self.is_mac);
                let button = Button::new(title)
                    .frame_when_inactive(false)
                    .min_size(vec2(ui.available_width(), 26.));
                if ui.add_enabled(enabled, button).clicked() {
                    self.output.push(command.into());
                    ui.close();
                }
            }
        });
        let title = hint(&Command::NewStyle, self.language, self.is_mac);
        if style_button(
            ui,
            &title,
            self.ribbon.then_some(self.language.pick("Новый", "New")),
            Icon::NewStyle,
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

fn style_button(
    ui: &mut Ui,
    title: &str,
    label: Option<&str>,
    icon: Icon,
    enabled: bool,
) -> Response {
    let menu = matches!(icon, Icon::ParagraphStyles);
    let font = ro_view_kit::control_font(ui, 12.);
    let caption = label.map(|name| {
        ui.painter()
            .layout_no_wrap(name.to_owned(), font, egui::Color32::PLACEHOLDER)
    });
    let content =
        18. + caption.as_ref().map_or(0., |text| text.size().x + 4.) + if menu { 14. } else { 0. };
    let width = if label.is_some() {
        (content + 10.).max(if menu { 79. } else { 70. })
    } else {
        content + 12.
    };
    let button = Button::new("")
        .min_size(vec2(width, 28.))
        .frame_when_inactive(label.is_some());
    let response = ui.add_enabled(enabled, button);
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Button, enabled, title));
    let ink = if enabled {
        ui.visuals().text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    let start = response.rect.center() - vec2(content * 0.5, 0.);
    let accent = if enabled && (response.hovered() || response.has_focus()) {
        ui.visuals().hyperlink_color
    } else {
        ink
    };
    paint_icon(
        ui.painter(),
        Rect::from_center_size(start + vec2(9., 0.), vec2(18., 18.)),
        icon,
        accent,
    );
    if let Some(text) = caption {
        ui.painter()
            .galley(start + vec2(22., -text.size().y * 0.5), text, ink);
    }
    if menu {
        paint_icon(
            ui.painter(),
            Rect::from_center_size(start + vec2(content - 6., 0.), vec2(12., 12.)),
            Icon::ChevronDown,
            ink,
        );
    }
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
