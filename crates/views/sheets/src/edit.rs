//! Правка ячейки: поле на месте ячейки и строка формул показывают один текст.

mod guide;

use std::ops::Range as Span;

use egui::text::{CCursor, CharIndex};
use egui::text_selection::CCursorRange;
use egui::{Context, Frame, Id, Key, Modifiers, Rect, TextEdit, Ui, vec2};
use ro_calc::{Cell, CellKey, Formula, FormulaKind, Range, SheetId};
use ro_i18n::{Language, Localize, Phrase};
use ro_sheets::{EditError, Selection, SheetsSession, Workbook};
use ro_view_kit::{Icon, Kit, icon_button};

use crate::formula;
use crate::keys::Step;
use crate::view::{Areas, SheetsView, commit};

/// Сколько функций помещается в подсказку.
const SUGGESTIONS: usize = 8;

pub(crate) struct Edit {
    pub key: CellKey,
    /// Ячейка, с которой начали. Поле ввода остаётся тем же, когда чужая
    /// правка сдвинула строки.
    first: CellKey,
    /// Сеанс следит за местом ввода.
    is_held: bool,
    /// Ячейку удалил другой участник, человек об этом ещё не знает.
    is_lost: bool,
    text: String,
    initial: String,
    /// Начата набором, а не F2: стрелки заканчивают ввод.
    is_typed: bool,
    in_bar: bool,
    /// Поле ещё не получило клавиатуру или его текст изменён снаружи.
    wants_focus: bool,
    cursor: Option<usize>,
    /// Часть текста, которую ввели указателем.
    pointed: Option<Span<usize>>,
    caret: Span<usize>,
    chosen: usize,
    /// Подсказка закрыта клавишей Escape.
    is_quiet: bool,
    error: Option<String>,
    /// Значение не подошло проверке данных, но записать его можно.
    can_force: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Finish {
    /// Записать и остаться в этой ячейке.
    Keep,
    Move(i64, i64),
    /// Записать вопреки проверке данных.
    Force,
    Cancel,
}

impl Edit {
    pub fn typed(key: CellKey, text: String) -> Self {
        Self {
            caret: text.len()..text.len(),
            cursor: Some(text.chars().count()),
            key,
            first: key,
            is_held: false,
            is_lost: false,
            text,
            initial: String::new(),
            is_typed: true,
            in_bar: false,
            wants_focus: true,
            pointed: None,
            chosen: 0,
            is_quiet: false,
            error: None,
            can_force: false,
        }
    }

    pub fn existing(session: &SheetsSession, language: Language) -> Self {
        let key = session.selection().key();
        let text = session.model().edit_text(key, language);
        Self {
            initial: text.clone(),
            is_typed: false,
            ..Self::typed(key, text)
        }
    }

    pub fn is_broken(&self) -> bool {
        self.error.is_some()
    }

    pub(super) fn refocus(&mut self) {
        self.wants_focus = true;
        self.cursor = Some(cursor_of(self));
    }

    pub fn accepts_reference(&self) -> bool {
        self.reference_position().is_some()
    }

    /// Продолжает ввод в строке формул: её видно на любом листе.
    pub fn move_to_bar(&mut self) {
        self.in_bar = true;
        self.wants_focus = true;
    }

    /// Вставляет адрес диапазона или заменяет только что вставленный.
    pub fn point(&mut self, range: Range, sheet: SheetId, book: &Workbook) {
        let mut address = range.to_string();
        if sheet != self.key.sheet
            && let Some(data) = book.book.sheet(sheet)
        {
            address = format!("{}!{address}", ro_calc::syntax::quote_sheet(&data.name));
        }
        let Some(place) = self.reference_position() else {
            return;
        };
        self.error = None;
        self.caret = place.start + address.len()..place.start + address.len();
        self.text.replace_range(place.clone(), &address);
        self.pointed = Some(place.start..place.start + address.len());
        self.refocus();
    }

    pub fn references(&self, sheet: SheetId, book: &Workbook) -> Vec<Range> {
        formula::references(&self.text, sheet == self.key.sheet, sheet, book)
    }
}

/// У каждой ячейки своё поле. Иначе отмена вернула бы текст, набранный в
/// другой ячейке.
fn cell_field(grid: Id, key: CellKey) -> Id {
    grid.with(("cell", key))
}

fn bar_field(grid: Id, key: CellKey) -> Id {
    grid.with(("formula bar", key))
}

const LOST: Phrase = Phrase::new(
    "ячейку, в которую вы вводили, удалил другой участник: Enter запишет ввод в ячейку на её месте, Esc отменит его",
    "another participant deleted the cell you were typing in: Enter puts the entry into the cell in its place, Esc drops it",
);

impl SheetsView {
    /// Переносит начатый ввод вслед за своей ячейкой, если другой участник
    /// вставил или удалил строки, столбцы или лист.
    pub(crate) fn follow_entry(&mut self, session: &mut SheetsSession, language: Language) {
        let Some(edit) = &mut self.edit else {
            if session.held().is_some() {
                session.hold(None);
            }
            return;
        };
        let held = session.held().filter(|_| edit.is_held).cloned();
        edit.is_held = true;
        let Some(held) = held else {
            return session.hold(Some(Selection::cell(edit.key)));
        };
        edit.key = held.selection.key();
        if held.is_gone {
            edit.is_lost = true;
            edit.error = Some(LOST.get(language).to_owned());
            session.hold(Some(held.selection));
        }
    }

    /// Заканчивает правку. При ошибке ввод остаётся на экране.
    pub(crate) fn finish(
        &mut self,
        session: &mut SheetsSession,
        how: Finish,
        language: Language,
    ) -> Result<(), EditError> {
        self.follow_entry(session, language);
        let Some(mut edit) = self.edit.take() else {
            return Ok(());
        };
        if edit.is_lost && how != Finish::Cancel {
            // Сначала предупреждение: ввод попал бы в чужую ячейку.
            edit.is_lost = false;
            self.edit = Some(edit);
            return Err(EditError::Refused(LOST.get(language).to_owned()));
        }
        let home = Selection::cell(edit.key);
        if how == Finish::Cancel {
            session.select(home);
            return Ok(());
        }
        // Отмена вернёт к этой ячейке, даже если ссылку выбирали на другом листе.
        let seen = *session.selection();
        session.select(home);
        if edit.text != edit.initial {
            let enter = |text: &str| session.model().enter(edit.key, text, language);
            let result = enter(&edit.text).or_else(|error| {
                let closed = formula::close_brackets(&edit.text);
                closed.map_or(Err(error), |text| enter(&text))
            });
            // Повторный Enter после предупреждения записывает значение как есть.
            let is_forced =
                how == Finish::Force || edit.can_force && matches!(how, Finish::Move(..));
            let result = result.and_then(|transaction| {
                let refusal = session
                    .model()
                    .refuses(edit.key, &transaction, language)
                    .filter(|_| !is_forced)
                    .map(|own| (own.refusal(language), own.severity.allows()));
                match refusal {
                    Some((message, allows)) => {
                        edit.can_force = allows;
                        Err(EditError::Refused(message))
                    }
                    None => commit(session, Ok(transaction)),
                }
            });
            if let Err(error) = result {
                edit.error = Some(error.localize(language));
                edit.wants_focus = true;
                self.edit = Some(edit);
                session.select(seen);
                return Err(error);
            }
        }
        if let Finish::Move(down, right) = how {
            self.step(session, Step::Cells(down, right), false);
        }
        Ok(())
    }

    /// Клавиши, которые заканчивают правку. Их нужно забрать до поля ввода.
    // Клавишу подтверждения забираем до TextEdit, а запись делаем после него,
    // когда поле уже приняло текст, пришедший в том же кадре.
    fn edit_keys(&mut self, ui: &Ui, language: Language) -> Option<Finish> {
        let edit = self.edit.as_mut().filter(|_| !self.is_behind)?;
        guide::keyboard(ui, edit);
        let found = suggestions(edit, language);
        let key = |modifiers: Modifiers, key: Key| {
            ui.input_mut(|input| input.consume_key(modifiers, key))
        };
        if !found.is_empty() {
            edit.chosen = edit.chosen.min(found.len() - 1);
            if key(Modifiers::NONE, Key::ArrowDown) {
                edit.chosen = (edit.chosen + 1) % found.len();
            }
            if key(Modifiers::NONE, Key::ArrowUp) {
                edit.chosen = (edit.chosen + found.len() - 1) % found.len();
            }
            if key(Modifiers::NONE, Key::Tab) {
                let name = found[edit.chosen].name;
                accept(edit, name);
                return None;
            }
            if key(Modifiers::NONE, Key::Escape) {
                edit.is_quiet = true;
                return None;
            }
        }
        let has_list = !found.is_empty();
        let arrows = edit.is_typed && !has_list && !edit.in_bar && !edit.text.starts_with('=');
        let how = if key(Modifiers::SHIFT, Key::Enter) {
            Finish::Move(-1, 0)
        } else if ui.input(|input| !input.modifiers.alt) && key(Modifiers::NONE, Key::Enter) {
            Finish::Move(1, 0)
        } else if key(Modifiers::SHIFT, Key::Tab) {
            Finish::Move(0, -1)
        } else if key(Modifiers::NONE, Key::Tab) {
            Finish::Move(0, 1)
        } else if key(Modifiers::NONE, Key::Escape) {
            Finish::Cancel
        } else if arrows && key(Modifiers::NONE, Key::ArrowDown) {
            Finish::Move(1, 0)
        } else if arrows && key(Modifiers::NONE, Key::ArrowUp) {
            Finish::Move(-1, 0)
        } else if arrows && key(Modifiers::NONE, Key::ArrowLeft) {
            Finish::Move(0, -1)
        } else if arrows && key(Modifiers::NONE, Key::ArrowRight) {
            Finish::Move(0, 1)
        } else {
            return None;
        };
        Some(how)
    }

    /// Поле адреса и строка формул над сеткой.
    pub(crate) fn formula_bar(
        &mut self,
        ui: &mut Ui,
        kit: &Kit,
        session: &mut SheetsSession,
        grid: Id,
        editable: bool,
    ) -> Result<(), EditError> {
        let language = kit.language;
        ui.painter().rect_filled(ui.max_rect(), 0.0, kit.colors.bar);
        ui.add_space(6.0);
        self.address_field(ui, session, language);
        let mut result = Ok(());
        let was_editing = self.edit.is_some();
        let mut finish = if self.edit.as_ref().is_some_and(|edit| edit.in_bar) {
            self.edit_keys(ui, language)
        } else {
            None
        };
        if self.edit.is_some() {
            let title = language.pick("Отменить ввод", "Cancel entry");
            if icon_button(ui, Icon::Close, title, true).clicked() {
                finish = Some(Finish::Cancel);
            }
            let title = language.pick("Записать", "Enter");
            if icon_button(ui, Icon::Check, title, true).clicked() {
                finish = Some(Finish::Keep);
            }
        } else if !was_editing {
            let title = language.pick("Вставить формулу", "Insert formula");
            let editable = editable && !session.model().is_locked(session.selection().key());
            let button = ui
                .add_enabled(
                    editable,
                    egui::Button::new(egui::RichText::new("fx").italics().strong().size(16.))
                        .min_size(egui::vec2(30., 26.))
                        .frame_when_inactive(false),
                )
                .on_hover_text(title);
            button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, editable, title));
            if button.clicked() {
                self.library_open = !self.library_open;
            }
            if !editable {
                self.library_open = false;
            }
            if self.library_open {
                let width = (ui.ctx().content_rect().width() - 32.).clamp(280., 369.);
                let mut selected = None;
                egui::Popup::from_response(&button)
                    .open_bool(&mut self.library_open)
                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                    .width(width)
                    .layout(egui::Layout::top_down(egui::Align::Min))
                    .show(|ui| {
                        ui.set_width(width);
                        selected = crate::function_library(ui, language, "", button.clicked());
                    });
                if let Some(name) = selected {
                    self.library_open = false;
                    self.start_function(session, name);
                }
            }
        }
        // Пока формула ждёт ссылку, выделенная ячейка может быть и на другом
        // листе, а поле остаётся прежним.
        let key = match &self.edit {
            Some(edit) => edit.first,
            None => session.selection().key(),
        };
        // Закрытую ячейку строка формул только показывает.
        let editable = editable && (self.edit.is_some() || !session.model().is_locked(key));
        let field = bar_field(grid, key);
        let mut shown = match &self.edit {
            Some(edit) => edit.text.clone(),
            None => session.model().edit_text(key, language),
        };
        let output = ro_view_kit::singleline(&mut shown)
            .id(field)
            .desired_width(f32::INFINITY)
            .interactive(editable)
            .lock_focus(true)
            .hint_text(language.pick("Значение или формула", "Value or formula"));
        let response = output.show(ui).response.response;
        let label = language.pick("Строка формул", "Formula bar");
        response.widget_info(|| {
            let mut info = egui::WidgetInfo::text_edit(editable, &shown, &shown, "");
            info.label = Some(label.to_owned());
            info
        });
        if response.gained_focus() || response.changed() && self.edit.is_none() {
            let mut edit = self
                .edit
                .take()
                .unwrap_or_else(|| Edit::existing(session, language));
            edit.in_bar = true;
            edit.wants_focus = false;
            edit.is_typed = false;
            self.edit = Some(edit);
        }
        if response.changed()
            && let Some(edit) = &mut self.edit
        {
            changed(edit, shown);
        }
        if let Some(edit) = self.edit.as_mut().filter(|edit| edit.in_bar)
            && !self.is_behind
        {
            focus(ui.ctx(), edit, field);
            list(ui, kit, edit, response.rect, language);
        }
        if let Some(how) = finish {
            result = self.finish(session, how, language);
        }
        if was_editing && self.edit.is_none() {
            // Ввод закончен. Сетка ещё не нарисована, и щелчок по кнопке снял бы
            // с неё фокус, поэтому клавиатуру она получит в конце кадра.
            self.returns_keyboard = true;
        }
        result
    }

    fn address_field(&mut self, ui: &mut Ui, session: &mut SheetsSession, language: Language) {
        let selection = *session.selection();
        let mut text = self
            .address
            .clone()
            .unwrap_or_else(|| range_name(&selection.range()));
        let field = ro_view_kit::singleline(&mut text).desired_width(96.0);
        let response = ui.add(field);
        response.widget_info(|| {
            let mut info = egui::WidgetInfo::text_edit(true, &text, &text, "");
            info.label = Some(language.pick("Адрес ячейки", "Cell address").to_owned());
            info
        });
        if !self.multi.previous.is_empty() {
            let addresses = self
                .multi
                .previous
                .iter()
                .map(range_name)
                .collect::<Vec<_>>()
                .join(", ");
            let width = (ui.available_width() * 0.30).clamp(0.0, 220.0);
            let label = egui::Label::new(format!("+ {addresses}")).truncate();
            ui.add_sized(
                [
                    width.min(22.0 + addresses.chars().count() as f32 * 8.0),
                    22.0,
                ],
                label,
            )
            .on_hover_text(format!(
                "{}\n{}",
                addresses,
                language.pick(
                    "Delete — очистить все области. Esc — снять выделение.\nФорматирование и копирование относятся к активной области.",
                    "Delete clears all selected ranges. Esc clears the selection.\nFormatting and copying apply to the active range."
                )
            ));
        }
        if response.has_focus() {
            self.address = Some(text.clone());
        }
        if response.lost_focus() {
            self.address = None;
            if ui.input(|input| input.key_pressed(Key::Enter))
                && let Some(target) = find(session, &text, language)
            {
                session.select(target);
            }
        }
    }

    /// Поле на месте правимой ячейки. Вызывается последним: к этому времени
    /// известно, перешла ли клавиатура в другое место.
    pub(crate) fn cell_editor(
        &mut self,
        ui: &mut Ui,
        kit: &mut Kit,
        session: &mut SheetsSession,
        areas: &Areas,
        scale: f32,
        grid: Id,
    ) -> Result<(), EditError> {
        let language = kit.language;
        let finish = if self.edit.as_ref().is_some_and(|edit| !edit.in_bar) {
            self.edit_keys(ui, language)
        } else {
            None
        };
        let Some((key, first)) = self.edit.as_ref().map(|edit| (edit.key, edit.first)) else {
            return Ok(());
        };
        let field = cell_field(grid, first);
        let shown = session.selection().sheet == key.sheet;
        let rect = self.cell_rect(session.model(), key.cell);
        let format = session.model().format(key).clone();
        let Some(edit) = &mut self.edit else {
            return Ok(());
        };
        let colors = kit.colors;
        if shown {
            let glyphs = crate::grid::glyphs(ui, kit, &format, colors.text, scale);
            let font = glyphs.font_id.clone();
            let width = ui.fonts_mut(|fonts| {
                let galley = fonts.layout_no_wrap(edit.text.clone(), font.clone(), colors.text);
                galley.size().x
            });
            let corner = areas.cells.min + rect.min.to_vec2();
            let limit = (areas.cells.right() - corner.x).max(rect.width());
            let size = vec2((width + 14.0).clamp(rect.width(), limit), rect.height());
            let place = Rect::from_min_size(corner, size);
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(place));
            child.set_clip_rect(areas.cells.expand(2.0).intersect(ui.clip_rect()));
            // Иначе поле стало бы выше строки.
            child.spacing_mut().interact_size.y = 0.0;
            let border = egui::Stroke::new(2.0, colors.focus);
            child.painter().rect_filled(place, 0.0, colors.surface);
            let mut text = edit.text.clone();
            let output = TextEdit::multiline(&mut text)
                .id(field)
                .font(font)
                .text_color(colors.text)
                .frame(Frame::NONE)
                .margin(vec2(3.0, 0.0))
                .desired_rows(1)
                .desired_width(size.x)
                .min_size(size)
                .lock_focus(true)
                .return_key(egui::KeyboardShortcut::new(Modifiers::ALT, Key::Enter))
                .show(&mut child);
            let outline = output.response.response.rect.union(place);
            ui.painter_at(areas.cells.expand(2.0)).rect_stroke(
                outline,
                0.0,
                border,
                egui::StrokeKind::Outside,
            );
            let response = output.response.response;
            ui.ctx().accesskit_node_builder(response.id, |node| {
                node.set_label(session.model().address(key));
            });
            if response.changed() {
                changed(edit, text);
            }
            if response.gained_focus() && !edit.wants_focus {
                edit.in_bar = false;
            }
            if !edit.in_bar && !self.is_behind {
                focus(ui.ctx(), edit, field);
                list(ui, kit, edit, outline, language);
            }
            if let Some(error) = &edit.error
                && note(ui, error, edit.can_force, outline, kit)
            {
                self.returns_keyboard = true;
                return self.finish(session, Finish::Force, language);
            }
        }
        if let Some(how) = finish {
            self.finish(session, how, language)?;
            ui.memory_mut(|memory| memory.request_focus(grid));
            ui.ctx().request_repaint();
            return Ok(());
        }
        let bar = bar_field(grid, first);
        let has_focus = ui.memory(|memory| memory.has_focus(field) || memory.has_focus(bar));
        if !has_focus
            && !self.is_behind
            && !ui.input(|i| i.pointer.primary_down())
            && !self.edit.as_ref().is_some_and(|edit| edit.wants_focus)
        {
            return self.finish(session, Finish::Keep, language);
        }
        Ok(())
    }
}

fn changed(edit: &mut Edit, text: String) {
    edit.caret = text.len()..text.len();
    edit.text = text;
    edit.pointed = None;
    edit.chosen = 0;
    edit.is_quiet = false;
    edit.error = None;
    edit.can_force = false;
}

/// Передаёт полю клавиатуру и ставит каретку, если её место изменилось не
/// набором. Делается после показа: щелчок мимо поля снимает с него фокус.
fn focus(ctx: &Context, edit: &mut Edit, field: Id) {
    if !edit.wants_focus {
        if ctx.memory(|m| m.has_focus(field))
            && let Some(range) =
                TextEdit::load_state(ctx, field).and_then(|state| state.cursor.char_range())
        {
            let (a, b) = (range.primary.index.0, range.secondary.index.0);
            edit.set_position(a.min(b), a.max(b));
        }
        return;
    }
    edit.wants_focus = false;
    ctx.memory_mut(|memory| memory.request_focus(field));
    if let Some(cursor) = edit.cursor.take() {
        edit.set_position(cursor, cursor);
        let mut state = TextEdit::load_state(ctx, field).unwrap_or_default();
        let cursor = CCursor::new(CharIndex(cursor));
        state.cursor.set_char_range(Some(CCursorRange::one(cursor)));
        state.store(ctx, field);
    }
    ctx.request_repaint();
}

fn cursor_of(edit: &Edit) -> usize {
    edit.text[..edit.caret.end].chars().count()
}

fn suggestions(edit: &Edit, language: Language) -> Vec<formula::Suggestion> {
    if edit.is_quiet || edit.pointed.is_some() {
        return Vec::new();
    }
    let span = formula::prefix(&edit.text, cursor_of(edit));
    span.map_or(Vec::new(), |span| {
        formula::suggestions(&edit.text[span], language, SUGGESTIONS)
    })
}

/// Ставит имя функции с открытой скобкой вместо начатого слова.
fn accept(edit: &mut Edit, name: &str) {
    let Some(span) = formula::prefix(&edit.text, cursor_of(edit)) else {
        return;
    };
    let mut name = name.to_owned();
    if !edit.text[span.end..].starts_with('(') {
        name.push('(');
    }
    edit.text.replace_range(span.clone(), &name);
    let at = span.start + name.len() + usize::from(!name.ends_with('('));
    edit.caret = at..at;
    edit.cursor = Some(edit.text[..at].chars().count());
    edit.is_quiet = true;
    edit.chosen = 0;
    edit.wants_focus = true;
}

fn list(ui: &Ui, kit: &Kit, edit: &mut Edit, below: Rect, language: Language) {
    let found = suggestions(edit, language);
    if found.is_empty() {
        return;
    }
    let area = egui::Area::new(Id::unique("function list"))
        .order(egui::Order::Foreground)
        .fixed_pos(below.left_bottom() + vec2(0.0, 2.0));
    let mut picked = None;
    area.show(ui.ctx(), |ui| {
        Frame::popup(ui.style()).show(ui, |ui| {
            ui.set_width((ui.ctx().content_rect().width() - 36.).clamp(160., 330.));
            for (index, entry) in found.iter().enumerate() {
                let mut text = egui::RichText::new(entry.name);
                if !entry.is_supported {
                    text = text.color(kit.colors.weak);
                }
                let mut label = ui.add_sized(
                    vec2(ui.available_width(), 23.),
                    egui::Button::new(text)
                        .frame_when_inactive(index == edit.chosen)
                        .selected(index == edit.chosen)
                        .shortcut_text(formula::help::category(entry.entry.category, language))
                        .truncate(),
                );
                if label.hovered() && ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO) {
                    edit.chosen = index;
                }
                if label.is_pointer_button_down_on() {
                    edit.wants_focus = true;
                }
                if !entry.is_supported {
                    label = label.on_hover_text(language.pick(
                        "Функция не вычисляется, формула сохранится в файле",
                        "This function is not calculated, the file keeps the formula",
                    ));
                }
                if label.clicked() {
                    picked = Some(entry.name);
                }
            }
            ui.separator();
            let e = found[edit.chosen.min(found.len() - 1)].entry;
            ui.strong(formula::help::signature(e, language));
            ui.label(formula::help::about(e, language));
            if let Some(s) = formula::help::example(e, language) {
                ui.monospace(s);
            }
        });
    });
    if let Some(name) = picked {
        accept(edit, name);
    }
}

/// Причина, по которой ввод не принят. `true` — значение велят записать.
fn note(ui: &Ui, text: &str, can_force: bool, below: Rect, kit: &Kit) -> bool {
    let area = egui::Area::new(Id::unique("entry error"))
        .order(egui::Order::Foreground)
        .fixed_pos(below.left_bottom() + vec2(0.0, 4.0));
    let mut is_forced = false;
    area.show(ui.ctx(), |ui| {
        Frame::popup(ui.style()).show(ui, |ui| {
            ui.set_max_width(360.0);
            ui.colored_label(kit.colors.error, text);
            if can_force {
                let language = kit.language;
                is_forced = ui
                    .button(language.pick("Записать всё равно", "Keep the value"))
                    .on_hover_text(language.pick("Enter ещё раз", "Press Enter again"))
                    .clicked();
            }
        });
    });
    is_forced
}

fn range_name(range: &Range) -> String {
    let whole_rows = range.start.column == 0 && range.end.column + 1 == ro_calc::MAX_COLUMNS;
    let whole_columns = range.start.row == 0 && range.end.row + 1 == ro_calc::MAX_ROWS;
    if whole_columns && !whole_rows {
        let name = ro_calc::column_name;
        return format!("{}:{}", name(range.start.column), name(range.end.column));
    }
    if whole_rows && !whole_columns {
        return format!("{}:{}", range.start.row + 1, range.end.row + 1);
    }
    range.to_string()
}

/// Ячейка, диапазон или имя книги.
fn find(session: &SheetsSession, text: &str, language: Language) -> Option<Selection> {
    let (book, current) = (session.model(), session.selection());
    let text = text.trim();
    let found = book.parse_range(text, current.sheet).or_else(|| {
        let home = CellKey::new(current.sheet, Cell::default());
        let kind = FormulaKind::Dynamic;
        let formula = Formula::parse(&format!("={text}"), language, kind, home.cell).ok()?;
        let areas = book.book.areas(&formula, home)?;
        areas.first().map(|area| (area.sheet, area.range))
    });
    let (sheet, range) = found?;
    Some(Selection {
        sheet,
        active: range.start,
        anchor: range.end,
    })
}
