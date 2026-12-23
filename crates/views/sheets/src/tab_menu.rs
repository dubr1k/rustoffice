//! Действия с листом из его вкладки: меню, перетаскивание и новый лист.

use egui::{Response, Ui};
use ro_calc::SheetId;
use ro_i18n::Language;
use ro_sheets::{EditError, SheetsSession, Workbook};

/// Что выбрали на вкладке.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TabEdit {
    Rename(SheetId),
    Add { after: SheetId },
    Copy(SheetId),
    Remove(SheetId),
    Hide(SheetId),
    Show(SheetId),
    Move { sheet: SheetId, to: usize },
}

/// Меню вкладки листа.
pub(crate) fn menu(
    tab: &Response,
    book: &Workbook,
    sheet: SheetId,
    language: Language,
) -> Option<TabEdit> {
    let mut chosen = None;
    tab.context_menu(|ui| {
        let mut item = |ui: &mut Ui, is_enabled: bool, title: &str, edit: TabEdit| {
            let button = ui.add_enabled(is_enabled, egui::Button::new(title));
            if button.clicked() {
                chosen = Some(edit);
                ui.close();
            }
        };
        let is_not_last = book.has_other_visible(sheet);
        let rename = language.pick("Переименовать лист", "Rename sheet");
        item(ui, true, rename, TabEdit::Rename(sheet));
        let add = language.pick("Добавить лист", "Add sheet");
        item(ui, true, add, TabEdit::Add { after: sheet });
        let copy = language.pick("Копировать лист", "Copy sheet");
        item(ui, true, copy, TabEdit::Copy(sheet));
        for (forward, title) in [
            (false, language.pick("Сдвинуть влево", "Move left")),
            (true, language.pick("Сдвинуть вправо", "Move right")),
        ] {
            let place = book.next_place(sheet, forward);
            let to = place.unwrap_or_default();
            item(ui, place.is_some(), title, TabEdit::Move { sheet, to });
        }
        let hide = language.pick("Скрыть лист", "Hide sheet");
        item(ui, is_not_last, hide, TabEdit::Hide(sheet));
        let hidden: Vec<SheetId> = book.hidden_sheets().collect();
        if !hidden.is_empty() {
            let show = language.pick("Показать лист", "Show sheet");
            ui.menu_button(show, |ui| {
                for sheet in hidden {
                    let name = book.book.sheet(sheet).map_or("", |sheet| &sheet.name);
                    item(ui, true, name, TabEdit::Show(sheet));
                }
            });
        }
        ui.separator();
        let remove = language.pick("Удалить лист", "Delete sheet");
        item(ui, is_not_last, remove, TabEdit::Remove(sheet));
    });
    chosen
}

/// Выполняет действие. Имя правит само поле на вкладке.
pub(crate) fn apply(session: &mut SheetsSession, edit: TabEdit) -> Result<(), EditError> {
    let book = session.model();
    let edit = match edit {
        TabEdit::Rename(_) => return Ok(()),
        TabEdit::Add { after } => book.add_sheet(None, Some(after)),
        TabEdit::Copy(sheet) => book.copy_sheet(sheet, None),
        TabEdit::Remove(sheet) => book.remove_sheet(sheet),
        TabEdit::Hide(sheet) => book.show_sheet(sheet, false),
        TabEdit::Show(sheet) => book.show_sheet(sheet, true),
        TabEdit::Move { sheet, to } => book.move_sheet(sheet, to),
    }?;
    session.commit(edit)
}

/// Вкладки, между которыми встанет перетаскиваемый лист.
#[derive(Default)]
pub(crate) struct Strip {
    tabs: Vec<(SheetId, egui::Rect)>,
    dragged: Option<(SheetId, bool)>,
}

impl Strip {
    pub fn add(&mut self, sheet: SheetId, tab: &Response) {
        self.tabs.push((sheet, tab.rect));
        if tab.dragged() {
            self.dragged = Some((sheet, false));
        } else if tab.drag_stopped() {
            self.dragged = Some((sheet, true));
        }
    }

    /// Рисует место вставки, а когда кнопку отпустили, возвращает перестановку.
    pub fn finish(&self, ui: &Ui, book: &Workbook, color: egui::Color32) -> Option<TabEdit> {
        let (sheet, is_released) = self.dragged?;
        let pointer = ui.input(|input| input.pointer.latest_pos())?;
        let own = self.tabs.iter().position(|(known, _)| *known == sheet)?;
        let gap = self
            .tabs
            .iter()
            .take_while(|(_, rect)| rect.center().x < pointer.x)
            .count();
        // По обе стороны от самой вкладки порядок не меняется.
        if gap == own || gap == own + 1 {
            return None;
        }
        let from = book.sheet_index(sheet)?;
        let (before, x) = match self.tabs.get(gap) {
            Some((next, rect)) => (book.sheet_index(*next)?, rect.left()),
            None => {
                let (last, rect) = self.tabs.last()?;
                (book.sheet_index(*last)? + 1, rect.right())
            }
        };
        if !is_released {
            let height = self.tabs[own].1.y_range();
            ui.painter().vline(x, height, egui::Stroke::new(2.0, color));
            return None;
        }
        let to = if from < before { before - 1 } else { before };
        Some(TabEdit::Move { sheet, to })
    }
}
