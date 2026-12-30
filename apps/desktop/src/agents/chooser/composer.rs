//! Поле ввода закреплено под историей. Длинное задание прокручивается отдельно.
use egui::{
    Align, Color32, Frame, Id, Key, Layout, Modifiers, Rect, RichText, ScrollArea, Sense, Stroke,
    StrokeKind, TextEdit, Ui, UiBuilder, vec2,
};
use ro_documents::OpenDocument;
use ro_host::harness::Harness;
use ro_shell::Tab;
use ro_view_kit::{Icon, Kit, icon_button, paint_icon};

use super::{Activity, direct, welcome::document_icon};

pub(super) fn show(
    ui: &mut Ui,
    kit: &Kit,
    activity: &mut Activity,
    tab: &Tab,
    view: Option<&crate::views::View>,
    agent: &Harness,
    input: Id,
) -> bool {
    let l = kit.language;
    let rect = ui.max_rect();
    let focused = ui.memory(|m| m.has_focus(input));
    let busy = activity.run.is_some();
    let contrast = kit.colors.border == kit.colors.text;
    let border = if contrast {
        kit.colors.focus
    } else if focused {
        Color32::from_rgb(57, 123, 130)
    } else {
        Color32::from_rgb(30, 45, 49)
    };
    ui.painter()
        .rect_filled(rect, 18., Color32::from_rgb(14, 14, 16));
    ui.painter()
        .rect_stroke(rect, 18., Stroke::new(4., border), StrokeKind::Inside);
    let inner = rect.shrink2(vec2(16., 14.));
    let chip = inner.with_max_y(inner.top() + 26.);
    let mut context = ui.new_child(
        UiBuilder::new()
            .max_rect(chip)
            .layout(Layout::left_to_right(Align::Center)),
    );
    let scope = if busy {
        l.pick("Задание отправлено", "Request sent").to_owned()
    } else if activity.whole_document {
        l.pick("Весь документ", "Whole document").to_owned()
    } else if let OpenDocument::Slides(opened) = &tab.document {
        let selection = opened.session.selection();
        match opened.session.model().index_of(selection.slide) {
            Ok(index) => {
                let page = index + 1;
                if selection.text.is_some_and(|span| !span.is_caret()) {
                    ro_i18n::tr!(l, "Слайд {page} · текст", "Slide {page} · text")
                } else if selection.shape.is_some() {
                    ro_i18n::tr!(l, "Слайд {page} · фигура", "Slide {page} · shape")
                } else {
                    ro_i18n::tr!(l, "Слайд {page}", "Slide {page}")
                }
            }
            Err(_) => l
                .pick("Выделение и курсор", "Selection and cursor")
                .to_owned(),
        }
    } else if let Some((first, rest)) = crate::assistant::scope(&tab.document, view).split_first() {
        if rest.is_empty() {
            first.clone()
        } else {
            format!("{first} +{}", rest.len())
        }
    } else {
        l.pick("Выделение и курсор", "Selection and cursor")
            .to_owned()
    };
    let name = format!("{} · {scope}", tab.name);
    let label = context.painter().layout_no_wrap(
        name.clone(),
        egui::FontId::proportional(12.5),
        context.visuals().weak_text_color(),
    );
    let size = vec2((label.size().x + 45.).min(chip.width()), 24.);
    let (badge, response) =
        context.allocate_exact_size(size, if busy { Sense::hover() } else { Sense::click() });
    response.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Button, !busy, &name));
    let edge = if response.has_focus() || response.hovered() {
        context.visuals().selection.stroke
    } else {
        context.visuals().widgets.noninteractive.bg_stroke
    };
    context
        .painter()
        .rect_stroke(badge, 12., edge, StrokeKind::Inside);
    context.painter().circle_filled(
        badge.left_center() + vec2(11., 0.),
        3.2,
        context.visuals().hyperlink_color,
    );
    document_icon(
        ui,
        kit,
        tab,
        Rect::from_center_size(badge.left_center() + vec2(26., 0.), vec2(15., 15.)),
    );
    context.painter().with_clip_rect(badge.shrink(5.)).galley(
        badge.left_center() + vec2(38., -label.size().y / 2.),
        label,
        context.visuals().text_color(),
    );
    response.clone().on_hover_text(name);
    let text_area = inner
        .with_min_y(chip.bottom() + 5.)
        .with_max_y(inner.bottom() - 40.);
    let mut editor = ui.new_child(UiBuilder::new().id_salt("editor").max_rect(text_area));
    editor.shrink_clip_rect(text_area);
    let enter = !busy
        && focused
        && editor
            .input_mut(|i| i.modifiers.is_none() && i.consume_key(Modifiers::NONE, Key::Enter));
    if busy {
        editor.label(RichText::new(l.pick("Выполняю задание…", "Working on your request…")).weak());
    } else {
        ScrollArea::vertical()
            .max_height(text_area.height())
            .min_scrolled_height(0.)
            .auto_shrink([false, false])
            .show(&mut editor, |ui| {
                ui.add(
                    TextEdit::multiline(&mut activity.task)
                        .id(input)
                        .desired_rows(2)
                        .desired_width(f32::INFINITY)
                        .font(egui::FontId::proportional(15.))
                        .frame(Frame::NONE)
                        .char_limit(8000)
                        .return_key(egui::KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter))
                        .hint_text(l.pick("Задание агенту", "Agent task")),
                )
                .on_hover_text(l.pick(
                    "Enter — отправить, Shift+Enter — новая строка",
                    "Enter to send, Shift+Enter for a new line",
                ));
            });
    }
    let bar = inner.with_min_y(inner.bottom() - 34.);
    let mut tools = ui.new_child(
        UiBuilder::new()
            .max_rect(bar)
            .layout(Layout::left_to_right(Align::Center)),
    );
    let plus = icon_button(
        &mut tools,
        Icon::Plus,
        l.pick("Контекст задания", "Task context"),
        !busy,
    );
    if !busy {
        for button in [&plus, &response] {
            super::chat_menu(button, kit).show(|ui| {
                ui.selectable_value(
                    &mut activity.whole_document,
                    false,
                    l.pick("Выделение и курсор", "Selection and cursor"),
                );
                ui.selectable_value(
                    &mut activity.whole_document,
                    true,
                    l.pick("Весь документ", "Whole document"),
                );
            });
        }
    }
    tools.weak(activity.run.as_ref().map_or(agent.name, |r| r.name));
    let enabled = busy || !direct(agent) || !activity.task.trim().is_empty();
    let (icon, title) = if busy {
        (Icon::Stop, l.pick("Остановить", "Stop"))
    } else if direct(agent) {
        (Icon::ArrowUp, l.pick("Отправить", "Send"))
    } else {
        (Icon::Play, l.pick("Запустить агента", "Launch agent"))
    };
    let send = tools
        .with_layout(Layout::right_to_left(Align::Center), |ui| {
            let (button, response) = ui.allocate_exact_size(
                vec2(34., 34.),
                if enabled {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            );
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::accesskit::Role::Button, enabled, title)
            });
            let fill = if !enabled {
                Color32::from_gray(104)
            } else if response.hovered() || response.has_focus() {
                ui.visuals().hyperlink_color
            } else {
                Color32::from_gray(238)
            };
            ui.painter().rect_filled(button, 10., fill);
            paint_icon(ui.painter(), button.shrink(9.), icon, Color32::BLACK);
            response.on_hover_text(title).clicked()
        })
        .inner;
    enabled && (send || enter)
}
