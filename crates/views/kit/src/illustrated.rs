//! Подпись и схема составляют один элемент для указателя, клавиатуры и чтения с экрана.

use egui::{Atom, Button, IdSalt, Rect, Response, Ui, Widget, vec2};

use crate::{Icon, paint_icon};

pub struct Illustrated<'a> {
    icon: Option<Icon>,
    button: Button<'a>,
    selected: bool,
}

fn slot() -> IdSalt {
    IdSalt::new("illustration")
}

/// В списке команд у строк без схемы остаётся тот же отступ перед текстом.
pub fn illustrated(icon: impl Into<Option<Icon>>, label: &str) -> Illustrated<'_> {
    let image = Atom::custom(slot(), vec2(18., 18.));
    Illustrated {
        icon: icon.into(),
        button: Button::new((image, label)).gap(5.),
        selected: false,
    }
}

impl Illustrated<'_> {
    pub fn selected(mut self, selected: bool) -> Self {
        self.button = self.button.selected(selected);
        self.selected = selected;
        self
    }

    pub fn shortcut_text(mut self, keys: String) -> Self {
        self.button = self.button.shortcut_text(keys);
        self
    }
}

impl Widget for Illustrated<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let button = self.button.atom_ui(ui);
        if let (Some(icon), Some(rect)) = (self.icon, button.rect(slot())) {
            let color = if self.selected {
                ui.visuals().hyperlink_color
            } else {
                ui.style().interact(&button.response).fg_stroke.color
            };
            paint_icon(ui.painter(), rect, icon, color);
        }
        button.response
    }
}

/// Оставляем штатный флажок и место для рисунка после короткой подписи.
pub fn illustrated_check(ui: &mut Ui, checked: &mut bool, icon: Icon, label: &str) -> Response {
    let size = vec2(18., 18.);
    let response = menu_checkbox(ui, checked, (label, Atom::custom(slot(), size)));
    let center = response.rect.right_center() - vec2(size.x / 2., 0.);
    let color = ui.style().interact(&response).fg_stroke.color;
    paint_icon(
        ui.painter(),
        Rect::from_center_size(center, size),
        icon,
        color,
    );
    response
}

/// Флажок с видимой рамкой даже внутри меню, где `menu_style` снимает контуры кнопок.
pub fn menu_checkbox<'a>(
    ui: &mut Ui,
    checked: &'a mut bool,
    label: impl egui::IntoAtoms<'a>,
) -> Response {
    ui.scope(|ui| {
        let border = ui.visuals().widgets.noninteractive.bg_stroke;
        let fill = ui.visuals().extreme_bg_color;
        let widgets = &mut ui.visuals_mut().widgets;
        if widgets.inactive.bg_stroke.is_empty() {
            widgets.inactive.bg_stroke = border;
            widgets.inactive.bg_fill = fill;
        }
        if widgets.hovered.bg_stroke.is_empty() {
            widgets.hovered.bg_stroke = border;
        }
        ui.checkbox(checked, label)
    })
    .inner
}
