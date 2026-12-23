//! Вкладки листов под сеткой и правка имени листа.

use egui::text::{CCursor, CCursorRange, CharIndex};
use egui::{Id, Key, Modifiers, TextEdit, Ui};
use ro_calc::{Cell, CellKey, SheetId};
use ro_i18n::{Language, tr};
use ro_sheets::{EditError, Selection, SheetVisibility, SheetsSession};
use ro_view_kit::{Kit, people_dots};

use crate::tab_menu::{Strip, TabEdit, apply, menu};
use crate::view::SheetsView;

/// Поле на вкладке листа. Для фильтра запоминаем выбранную ячейку.
pub(crate) struct SheetInput {
    sheet: SheetId,
    calendar: Option<Selection>,
    text: String,
    wants_focus: bool,
}

impl SheetsView {
    /// Открывает имя текущего листа для правки.
    pub fn rename_sheet(&mut self, session: &SheetsSession) {
        self.start_name(session, session.selection().sheet);
    }

    pub fn filter_calendar(&mut self, session: &SheetsSession) {
        let selection = session.selection();
        let sheet = selection.sheet;
        let column = selection.active.column;
        let text = session
            .model()
            .layout(sheet)
            .and_then(|layout| layout.filter.as_ref())
            .and_then(|filter| match filter.columns.get(&column)? {
                ro_sheets::ColumnFilter::Values {
                    list,
                    group: Some(_),
                } => Some(ro_sheets::folded(list).join(", ")),
                _ => None,
            })
            .unwrap_or_default();
        self.tab_input = Some(SheetInput {
            sheet,
            calendar: Some(Selection::cell(CellKey::new(sheet, selection.active))),
            text,
            wants_focus: true,
        });
    }

    fn start_name(&mut self, session: &SheetsSession, sheet: SheetId) {
        let data = session.model().book.sheet(sheet);
        self.tab_input = data.map(|data| SheetInput {
            sheet,
            calendar: None,
            text: data.name.clone(),
            wants_focus: true,
        });
    }

    pub(crate) fn sheet_tabs(
        &mut self,
        ui: &mut Ui,
        kit: &Kit,
        session: &mut SheetsSession,
        grid: Id,
        editable: bool,
    ) -> Result<(), EditError> {
        ui.painter().rect_filled(ui.max_rect(), 0.0, kit.colors.bar);
        let current = session.selection().sheet;
        let (mut chosen, mut change) = (None, None);
        // Пока ячейка ждёт ввода, листы не меняются: ввод потерял бы своё место.
        let editable = editable && self.edit.is_none();
        let mut strip = Strip::default();
        let mut result = Ok(());
        let sheets: Vec<(SheetId, String, bool)> = {
            let book = session.model();
            let is_visible = |sheet| {
                let layout = book.layout(sheet);
                layout.is_none_or(|layout| layout.visibility == SheetVisibility::Visible)
            };
            let sheets = book.book.sheets().iter();
            sheets
                .map(|sheet| (sheet.id, sheet.name.clone(), is_visible(sheet.id)))
                .collect()
        };
        egui::ScrollArea::horizontal()
            .id_salt("sheets")
            .show(ui, |ui| {
                ui.add_space(6.0);
                let book = session.model();
                if let Some(filter) = book
                    .layout(current)
                    .and_then(|layout| layout.filter.as_ref())
                    && let Some(data) = book.book.sheet(current)
                {
                    let range = filter.range;
                    let column = filter
                        .columns
                        .keys()
                        .map(|c| filter.column_label(*c, kit.language))
                        .collect::<Vec<_>>()
                        .join(", ");
                    let count = data.filtered_rows.len();
                    let title = tr!(
                        kit.language,
                        "Фильтр {range} по {column} · скрыто строк {count}",
                        "Filter {range} by {column} · {count} rows hidden"
                    );
                    ui.label(title).on_hover_ui(|ui| {
                        ui.label(book.filter_text(current, kit.language).unwrap_or_default());
                    });
                    ui.separator();
                }
                for (sheet, name, is_visible) in &sheets {
                    if self
                        .tab_input
                        .as_ref()
                        .is_some_and(|edit| edit.sheet == *sheet)
                    {
                        result = self.tab_input_field(ui, kit.language, session, grid);
                        continue;
                    }
                    if !is_visible {
                        continue;
                    }
                    let mut tab = ui.selectable_label(*sheet == current, name);
                    let others = self.others.iter();
                    let others = others.filter(|(own, _)| own.sheet == *sheet && *sheet != current);
                    let corner = tab.rect.right_top();
                    people_dots(ui.painter(), corner, others.map(|(_, person)| person));
                    if editable {
                        tab = tab.interact(egui::Sense::click_and_drag());
                        strip.add(*sheet, &tab);
                    }
                    // Формула ждёт ссылку: ввод продолжается в строке формул, а
                    // ячейку покажут на другом листе.
                    if (tab.is_pointer_button_down_on() || tab.clicked())
                        && let Some(edit) = &mut self.edit
                        && edit.accepts_reference()
                    {
                        edit.move_to_bar();
                    }
                    if tab.clicked() && *sheet != current {
                        chosen = Some(*sheet);
                    }
                    if !editable {
                        continue;
                    }
                    if tab.double_clicked() {
                        change = Some(TabEdit::Rename(*sheet));
                    }
                    change = menu(&tab, session.model(), *sheet, kit.language).or(change);
                }
                if editable {
                    let title = kit.language.pick("Добавить лист", "Add sheet");
                    let button = ui.button("+").on_hover_text(title);
                    button
                        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
                    if button.clicked() {
                        change = Some(TabEdit::Add { after: current });
                    }
                    let moved = strip.finish(ui, session.model(), kit.colors.accent);
                    change = moved.or(change);
                }
            });
        if let Some(sheet) = chosen {
            let key = CellKey::new(sheet, Cell::default());
            let known = self.visited.get(&sheet).map(|(.., selection)| *selection);
            session.select(known.unwrap_or(Selection::cell(key)));
        }
        match change {
            Some(TabEdit::Rename(sheet)) => {
                self.start_name(session, sheet);
                ui.ctx().request_repaint();
            }
            Some(edit) => {
                result = result.and(apply(session, edit));
                ui.ctx().request_repaint();
            }
            None => {}
        }
        result
    }

    /// Enter подтверждает ввод. При уходе из поля сохраняем только имя листа.
    fn tab_input_field(
        &mut self,
        ui: &mut Ui,
        language: Language,
        session: &mut SheetsSession,
        grid: Id,
    ) -> Result<(), EditError> {
        let Some(mut edit) = self.tab_input.take() else {
            return Ok(());
        };
        let calendar = edit.calendar.is_some();
        let label = if calendar {
            language.pick("Периоды через запятую", "Comma-separated periods")
        } else {
            language.pick("Имя листа", "Sheet name")
        };
        if calendar {
            ui.label(label);
        }
        let field = ro_view_kit::singleline(&mut edit.text)
            .hint_text(if calendar {
                "2025, 2026-01, 2027-01-07"
            } else {
                ""
            })
            .id(grid.with("name"))
            .desired_width(if calendar { 280.0 } else { 120.0 })
            .show(ui);
        let response = field.response.response;
        response.widget_info(|| {
            let mut info = egui::WidgetInfo::text_edit(true, &edit.text, &edit.text, "");
            info.label = Some(label.to_owned());
            info
        });
        if std::mem::take(&mut edit.wants_focus) {
            response.request_focus();
            select_all(ui, response.id, &edit.text);
            response.scroll_to_me(None);
            self.tab_input = Some(edit);
            return Ok(());
        }
        if !response.lost_focus() {
            self.tab_input = Some(edit);
            return Ok(());
        }
        // Клавиша относится к полю: сетка получит фокус в этом же кадре и не
        // должна сдвинуть по ней выделение.
        let (cancelled, entered) = ui.input_mut(|input| {
            let mut take = |key| input.consume_key(Modifiers::NONE, key);
            (take(Key::Escape), take(Key::Enter))
        });
        if cancelled || entered {
            ui.memory_mut(|memory| memory.request_focus(grid));
        }
        let book = session.model();
        if cancelled {
            return Ok(());
        }
        let transaction = if let Some(selection) = &edit.calendar {
            if !entered {
                return Ok(());
            }
            book.filter_calendar(selection, &edit.text)
        } else {
            let known = book.book.sheet(edit.sheet).map(|sheet| &sheet.name);
            if known.is_none_or(|known| *known == edit.text) {
                return Ok(());
            }
            Ok(book.rename_sheet(edit.sheet, &edit.text))
        };
        let result = transaction.and_then(|edit| session.commit(edit));
        if result.is_err() && entered {
            // Значение не подошло. Его можно исправить, не набирая заново.
            edit.wants_focus = true;
            self.tab_input = Some(edit);
        }
        result
    }
}

/// Выделяет прежнее имя, чтобы новое набиралось сразу.
fn select_all(ui: &Ui, field: Id, text: &str) {
    let mut state = TextEdit::load_state(ui.ctx(), field).unwrap_or_default();
    let ends = [0, text.chars().count()].map(|place| CCursor::new(CharIndex(place)));
    let range = CCursorRange::two(ends[0], ends[1]);
    state.cursor.set_char_range(Some(range));
    state.store(ui.ctx(), field);
}
