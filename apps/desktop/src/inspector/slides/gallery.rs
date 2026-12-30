//! Два явных действия: сменить тему образца или создать отдельную презентацию.
use crate::{popover, request::Request, templates::Origin};
use egui::{Align2, Rect, Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use ro_i18n::{Language, Phrase};
use ro_shell::actions::SlideAction;
use ro_slides::{
    shapes::{Slot, Theme},
    themes,
};
use ro_templates::{Mark, Template};
use ro_view_kit::{control_font, rgb};
use std::sync::LazyLock;

static THEMES: LazyLock<Vec<(&str, Phrase, Theme)>> = LazyLock::new(themes);

fn same(a: &Theme, b: &Theme) -> bool {
    a.colors == b.colors && a.major == b.major && a.minor == b.minor
}

fn preview(ui: &Ui, r: Rect, theme: &Theme, marks: &[Mark]) {
    let painter = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    let [ink, paper, _, _, one, two, three, ..] = theme.colors.map(rgb);
    painter.rect_filled(r, 3., paper);
    let point = |x: f32, y: f32| pos2(r.left() + x * r.width(), r.top() + y * r.height());
    let block = |x: f32, y: f32, w: f32, h: f32, color| {
        painter.rect_filled(
            Rect::from_min_max(point(x, y), point(x + w, y + h)),
            1.,
            color,
        );
    };
    if marks.is_empty() {
        block(0.08, 0.12, 0.16, 0.06, one);
        for (i, (height, color)) in [(0.23, one), (0.52, two), (0.38, three)]
            .into_iter()
            .enumerate()
        {
            block(0.59 + 0.12 * i as f32, 0.83 - height, 0.085, height, color);
        }
        block(0.08, 0.72, 0.39, 0.035, ink.gamma_multiply(0.65));
        block(0.08, 0.82, 0.27, 0.035, ink.gamma_multiply(0.5));
        painter.text(
            point(0.08, 0.43),
            Align2::LEFT_CENTER,
            "Aa",
            control_font(ui, r.height() * 0.43),
            ink,
        );
    } else {
        for mark in marks {
            let [x, y, w, h] = mark.rect.map(|v| v as f32);
            let Some(slot) = Slot::parse(mark.ink) else {
                continue;
            };
            let tone = rgb(theme.color(slot));
            let rect = Rect::from_min_size(
                point(x / 960., y / 540.),
                vec2(
                    (w * r.width() / 960.).max(1.),
                    (h * r.height() / 540.).max(1.),
                ),
            );
            if mark.circle {
                painter.circle_filled(rect.center(), rect.width() / 2., tone);
            } else {
                painter.rect_filled(rect, 0., tone);
            }
        }
        painter.text(
            r.center(),
            Align2::CENTER_CENTER,
            "Aa",
            control_font(ui, r.height() * 0.36),
            ink,
        );
        block(0.33, 0.72, 0.34, 0.025, ink.gamma_multiply(0.65));
    }
}

fn card(
    ui: &mut Ui,
    width: f32,
    title: &str,
    theme: &Theme,
    marks: &[Mark],
    active: bool,
) -> Response {
    let height = width * 9. / 16.;
    let (rect, response) = ui.allocate_exact_size(vec2(width, height + 19.), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), active, title)
    });
    let r = Rect::from_min_size(rect.min, vec2(width, height));
    preview(ui, r.shrink(2.), theme, marks);
    let lit = active || response.hovered() || response.has_focus();
    let stroke = if lit {
        Stroke::new(2., ui.visuals().hyperlink_color)
    } else {
        ui.visuals().widgets.noninteractive.bg_stroke
    };
    ui.painter().rect_stroke(r, 4., stroke, StrokeKind::Inside);
    ui.painter().text(
        rect.center_bottom() - vec2(0., 2.),
        Align2::CENTER_BOTTOM,
        title,
        control_font(ui, 12.),
        if lit {
            ui.visuals().hyperlink_color
        } else {
            ui.visuals().text_color()
        },
    );
    response
}

pub(crate) fn strip(ui: &mut Ui, l: Language, current: &Theme, output: &mut Vec<Request>) {
    for (_, title, theme) in THEMES.iter() {
        let active = same(theme, current);
        let response = card(ui, 74., title.get(l), theme, &[], active);
        if response
            .on_hover_ui(|ui| {
                ui.strong(title.get(l));
                ui.label(format!("{} / {}", theme.major, theme.minor));
                ui.label(l.pick("Для слайдов этого образца", "For slides using this master"));
            })
            .clicked()
            && !active
        {
            super::ask(output, SlideAction::Theme(Box::new(theme.clone())));
        }
    }
}

/// Одна галерея для конструктора и чата. Действие при выборе задаёт вызывающая панель.
pub(crate) fn templates(
    ui: &mut Ui,
    l: Language,
    width: f32,
    selected: Option<&str>,
) -> Option<&'static Template> {
    let mut clicked = None;
    ui.horizontal_wrapped(|ui| {
        for template in ro_templates::all() {
            let Some(design) = ro_templates::design(template.id) else {
                continue;
            };
            let Some((_, _, theme)) = THEMES.iter().find(|t| t.0 == design.theme) else {
                continue;
            };
            let response = card(
                ui,
                width,
                template.title.get(l),
                theme,
                design.marks,
                selected == Some(template.id),
            );
            if response.on_hover_text(template.about.get(l)).clicked() {
                clicked = Some(template);
            }
        }
    });
    clicked
}

pub(crate) fn show(
    ui: &mut Ui,
    button: &Response,
    l: Language,
    current: &Theme,
    output: &mut Vec<Request>,
) {
    let width = (ui.ctx().content_rect().width() - 42.).clamp(236., 536.);
    let columns = if width < 440. { 2 } else { 4 };
    let size = (width - 10. * (columns - 1) as f32) / columns as f32;
    popover::show(ui, button, Some(width), |ui| {
        egui::ScrollArea::vertical()
            .max_height((ui.ctx().content_rect().height() - 138.).max(150.))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(9., 6.);
                ui.strong(l.pick("Темы этой презентации", "Themes for this presentation"));
                ui.weak(l.pick(
                    "Цвета и шрифты всех слайдов текущего образца",
                    "Colors and fonts for all slides using this master",
                ));
                for row in THEMES.chunks(columns) {
                    ui.horizontal(|ui| {
                        for (_, name, theme) in row {
                            let active = same(theme, current);
                            let response = card(ui, size, name.get(l), theme, &[], active);
                            if response
                                .on_hover_text(format!("{} / {}", theme.major, theme.minor))
                                .clicked()
                            {
                                if !active {
                                    super::ask(output, SlideAction::Theme(Box::new(theme.clone())));
                                }
                                ui.close();
                            }
                        }
                    });
                }
                ui.separator();
                ui.strong(l.pick(
                    "Новая презентация по шаблону",
                    "New presentation from a template",
                ));
                ui.weak(l.pick("Четыре слайда в новой вкладке", "Four slides in a new tab"));
                if let Some(template) = templates(ui, l, size, None) {
                    output.push(Request::Create(Origin::Ready(template)));
                    ui.close();
                }
            });
    });
}
