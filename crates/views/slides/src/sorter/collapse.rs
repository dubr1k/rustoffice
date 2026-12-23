//! Сворачивание меняет только вид вкладки. При перестановке секций
//! по-прежнему узнаём их по идентификаторам презентации.

use std::collections::HashSet;

use egui::{CursorIcon, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, vec2};
use ro_i18n::tr;
use ro_session::Revision;
use ro_slides::{Section, SlidesSession};
use ro_view_kit::Kit;

/// Удержание пробела не должно многократно переключать секцию.
pub(super) fn space_pressed(ui: &Ui) -> bool {
    ui.input(|input| {
        input.events.iter().any(|event| {
            matches!(event,
                egui::Event::Key {
                    key: egui::Key::Space, pressed: true, repeat: false, modifiers, ..
                } if modifiers.is_none()
            )
        })
    })
}

#[derive(Default)]
pub(crate) struct Collapsed {
    ids: HashSet<String>,
    revision: Revision,
}

impl Collapsed {
    /// Убираем исчезнувшие секции. Пустую разворачиваем для перетаскивания.
    pub(super) fn sync(&mut self, session: &SlidesSession) {
        if self.revision != session.revision() && !self.ids.is_empty() {
            let present: HashSet<_> = session
                .model()
                .sections
                .iter()
                .filter(|section| section.count > 0)
                .map(|section| &section.id)
                .collect();
            self.ids.retain(|id| present.contains(id));
        }
        self.revision = session.revision();
    }

    pub(crate) fn contains(&self, section: &Section) -> bool {
        self.ids.contains(&section.id)
    }

    pub(super) fn toggle(&mut self, section: &Section) {
        if !self.ids.remove(&section.id) && section.count > 0 {
            self.ids.insert(section.id.clone());
        }
    }
}

/// Кнопка слева от названия. Справа остаётся место для двойного щелчка
/// по заголовку, который начинает переименование.
pub(super) fn button(
    ui: &Ui,
    kit: &Kit,
    section: &Section,
    rect: Rect,
    collapsed: bool,
) -> Response {
    let id = ui.scope_id().with(("collapse", &section.id));
    let response = ui.interact(rect, id, Sense::click());
    let language = kit.language;
    response.widget_info(|| {
        let name = &section.name;
        let label = if collapsed {
            tr!(
                language,
                "Развернуть секцию «{name}»",
                "Expand section “{name}”"
            )
        } else {
            tr!(
                language,
                "Свернуть секцию «{name}»",
                "Collapse section “{name}”"
            )
        };
        egui::WidgetInfo::labeled(egui::accesskit::Role::Button, true, label)
    });
    ui.ctx()
        .accesskit_node_builder(id, |node| node.set_expanded(!collapsed));
    let colors = kit.colors;
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect,
            3.0,
            Stroke::new(2.0, colors.focus),
            StrokeKind::Inside,
        );
    }
    let arrow = Rect::from_center_size(rect.center(), vec2(12.0, 12.0));
    let angle = if collapsed {
        -std::f32::consts::FRAC_PI_2
    } else {
        0.0
    };
    let color = if response.hovered() {
        colors.accent
    } else {
        colors.text
    };
    ui.painter()
        .add(Shape::rotated_triangle(arrow, angle, color));
    let hint = if collapsed {
        language.pick("Развернуть секцию (пробел)", "Expand section (Space)")
    } else {
        language.pick("Свернуть секцию (пробел)", "Collapse section (Space)")
    };
    response
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(hint)
}
