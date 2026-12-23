//! Проверка данных в сетке: кнопка со списком вариантов и подсказка у
//! выделенной ячейки.

use egui::{Area, Frame, Id, Key, Order, Pos2, Rect, ScrollArea, Sense, Ui, pos2, vec2};
use ro_calc::CellKey;
use ro_i18n::Language;
use ro_sheets::{Choice, EditError, SheetsSession};
use ro_view_kit::Kit;

use crate::view::{Areas, SheetsView, Stamp, commit};

/// Сторона кнопки со стрелкой.
const BUTTON: f32 = 18.0;
const MAX_HEIGHT: f32 = 240.0;

/// Открытый список. Правка книги, другой лист или масштаб его закрывают.
pub(crate) struct Picker {
    key: CellKey,
    stamp: Option<Stamp>,
    choices: Vec<Choice>,
    chosen: usize,
    /// Выбранный вариант нужно прокрутить на экран.
    reveals: bool,
}

impl SheetsView {
    /// Открывает список ячейки. Без списка ничего не делает.
    pub(crate) fn open_choices(&mut self, session: &SheetsSession, language: Language) {
        let (book, key) = (session.model(), session.selection().key());
        if !book.validation_at(key).is_some_and(|own| own.has_arrow()) {
            return;
        }
        let choices = book.choices(key, language);
        let value = book.book.value(key);
        let chosen = choices.iter().position(|choice| choice.value == value);
        self.picker = Some(Picker {
            key,
            stamp: self.stamp,
            choices,
            chosen: chosen.unwrap_or(0),
            reveals: true,
        });
    }

    /// Клавиши открытого списка. `false` — список закрыт, клавиши общие.
    pub(crate) fn choice_keys(
        &mut self,
        ui: &Ui,
        session: &mut SheetsSession,
        language: Language,
    ) -> Result<bool, EditError> {
        let Some(picker) = &mut self.picker else {
            return Ok(false);
        };
        let last = picker.choices.len().saturating_sub(1);
        let pressed = |key: Key| ui.input(|input| input.key_pressed(key));
        let before = picker.chosen;
        if pressed(Key::ArrowDown) {
            picker.chosen = (picker.chosen + 1).min(last);
        }
        if pressed(Key::ArrowUp) {
            picker.chosen = picker.chosen.saturating_sub(1);
        }
        if pressed(Key::Home) {
            picker.chosen = 0;
        }
        if pressed(Key::End) {
            picker.chosen = last;
        }
        // Набранная буква ведёт к следующему варианту, который с неё начинается.
        let typed = ui.input(|input| {
            input.events.iter().find_map(|event| match event {
                egui::Event::Text(text) => Some(text.to_lowercase()),
                _ => None,
            })
        });
        if let Some(typed) = typed {
            let count = picker.choices.len();
            let mut next = (1..=count).map(|step| (before + step) % count);
            let found = next.find(|at| picker.choices[*at].text.to_lowercase().starts_with(&typed));
            picker.chosen = found.unwrap_or(picker.chosen);
        }
        picker.reveals |= picker.chosen != before;
        if pressed(Key::Escape) || pressed(Key::Tab) {
            self.picker = None;
        } else if pressed(Key::Enter) {
            let chosen = picker.chosen;
            self.pick(session, chosen, language)?;
        }
        Ok(true)
    }

    fn pick(
        &mut self,
        session: &mut SheetsSession,
        index: usize,
        language: Language,
    ) -> Result<(), EditError> {
        self.returns_keyboard = true;
        let Some(picker) = self.picker.take() else {
            return Ok(());
        };
        let Some(choice) = picker.choices.get(index) else {
            return Ok(());
        };
        let transaction = session.model().choose(picker.key, choice, language);
        commit(session, transaction)
    }

    /// Кнопка, список и подсказка выделенной ячейки. Рисуются поверх сетки.
    pub(crate) fn validation(
        &mut self,
        ui: &mut Ui,
        kit: &Kit,
        session: &mut SheetsSession,
        areas: &Areas,
        grid: Id,
        editable: bool,
    ) -> Result<(), EditError> {
        let key = session.selection().key();
        let is_current = |picker: &Picker| picker.key == key && picker.stamp == self.stamp;
        if self.is_behind || self.edit.is_some() || !self.picker.as_ref().is_some_and(is_current) {
            self.picker = None;
        }
        if self.is_behind || self.edit.is_some() {
            return Ok(());
        }
        let Some(own) = session.model().validation_at(key) else {
            return Ok(());
        };
        let cell = self.cell_rect(session.model(), key.cell);
        let cell = cell.translate(areas.cells.min.to_vec2());
        if !areas.cells.intersects(cell) || cell.width() < 1.0 || cell.height() < 1.0 {
            return Ok(());
        }
        let language = kit.language;
        let has_arrow = own.has_arrow() && editable;
        let prompt = own.prompt.clone();
        let is_prompted = own.shows_prompt && !prompt.is_empty();
        let mut picked = None;
        if has_arrow {
            let button = button(cell, areas.cells);
            let response = ui.interact(button, grid.with("choices"), Sense::click());
            let title = language.pick("Открыть список вариантов", "Open the list of choices");
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, true, title.to_owned())
            });
            arrow(ui, kit, button, response.hovered());
            let was_open = self.picker.is_some();
            if response.clicked() {
                match was_open {
                    true => self.picker = None,
                    false => self.open_choices(session, language),
                }
                self.returns_keyboard = true;
            }
            if let Some(picker) = &mut self.picker {
                let shown = list(ui, kit, picker, cell);
                picked = shown.picked;
                let is_outside = ui.input(|input| {
                    let point = input.pointer.interact_pos();
                    let outside = |point: Pos2| !shown.rect.union(button).contains(point);
                    input.pointer.any_pressed() && point.is_some_and(outside)
                });
                if is_outside && was_open {
                    self.picker = None;
                } else if was_open {
                    // Прокрутка списка не должна уводить клавиатуру.
                    self.returns_keyboard = true;
                }
            }
        }
        let has_focus = ui.memory(|memory| memory.has_focus(grid));
        if is_prompted && has_focus && self.picker.is_none() {
            hint(ui, &prompt, cell);
        }
        match picked {
            Some(index) => self.pick(session, index, language),
            None => Ok(()),
        }
    }
}

/// Место кнопки: справа от ячейки, а у края сетки внутри неё.
fn button(cell: Rect, cells: Rect) -> Rect {
    let left = cell.right().min(cells.right() - BUTTON).max(cells.left());
    let bottom = cell.bottom().min(cells.bottom());
    let top = (bottom - BUTTON).max(cells.top());
    Rect::from_min_size(pos2(left, top), vec2(BUTTON, BUTTON))
}

fn arrow(ui: &Ui, kit: &Kit, rect: Rect, is_hovered: bool) {
    let colors = kit.colors;
    let painter = ui.painter();
    let fill = if is_hovered {
        colors.bar
    } else {
        colors.surface
    };
    painter.rect_filled(rect, 2.0, fill);
    let border = egui::Stroke::new(1.0, colors.focus);
    painter.rect_stroke(rect, 2.0, border, egui::StrokeKind::Inside);
    let center = rect.center();
    let points = vec![
        center + vec2(-4.0, -2.0),
        center + vec2(4.0, -2.0),
        center + vec2(0.0, 3.0),
    ];
    let shape = egui::Shape::convex_polygon(points, colors.text, egui::Stroke::NONE);
    painter.add(shape);
}

struct Shown {
    rect: Rect,
    picked: Option<usize>,
}

fn list(ui: &Ui, kit: &Kit, picker: &mut Picker, cell: Rect) -> Shown {
    let area = Area::new(Id::unique("cell choices"))
        .order(Order::Foreground)
        .fixed_pos(cell.left_bottom() + vec2(0.0, 2.0));
    let reveals = std::mem::take(&mut picker.reveals);
    let mut picked = None;
    let shown = area.show(ui.ctx(), |ui| {
        Frame::popup(ui.style()).show(ui, |ui| {
            ui.set_min_width((cell.width() - 12.0).clamp(80.0, 400.0));
            if picker.choices.is_empty() {
                ui.weak(kit.language.pick(
                    "Вариантов нет: источник списка пуст или с ошибкой",
                    "No choices: the source of the list is empty or has an error",
                ));
                return;
            }
            let height = ui.text_style_height(&egui::TextStyle::Button) + 6.0;
            let mut scroll = ScrollArea::vertical().max_height(MAX_HEIGHT);
            if reveals {
                let step = height + ui.spacing().item_spacing.y;
                let top = picker.chosen as f32 * step - MAX_HEIGHT / 2.0;
                scroll = scroll.vertical_scroll_offset(top.max(0.0));
            }
            scroll.show_rows(ui, height, picker.choices.len(), |ui, rows| {
                for index in rows {
                    let text = picker.choices[index].text.as_str();
                    let is_chosen = index == picker.chosen;
                    let size = vec2(ui.available_width(), height);
                    let row = egui::Button::selectable(is_chosen, text).truncate();
                    if ui.add_sized(size, row).clicked() {
                        picked = Some(index);
                    }
                }
            });
        });
    });
    Shown {
        rect: shown.response.rect,
        picked,
    }
}

/// Подсказка из правила. Щелчки проходят сквозь неё.
fn hint(ui: &Ui, prompt: &ro_sheets::Message, cell: Rect) {
    let area = Area::new(Id::unique("cell prompt"))
        .order(Order::Middle)
        .interactable(false)
        .fixed_pos(cell.left_bottom() + vec2(12.0, 6.0));
    area.show(ui.ctx(), |ui| {
        Frame::popup(ui.style()).show(ui, |ui| {
            ui.set_max_width(260.0);
            if !prompt.title.is_empty() {
                ui.strong(&prompt.title);
            }
            if !prompt.text.is_empty() {
                ui.label(&prompt.text);
            }
        });
    });
}
