//! Параметры сетки и набор отмеченных миниатюр. Обычное выделение
//! документа остаётся диапазоном, как в командах поиска и OCR.
use std::collections::BTreeSet;

use egui::Ui;
use ro_i18n::{Language, tr};
use ro_pdf::PdfSession;
use ro_shell::{Action, actions::PageAction};
use ro_view_kit::{Icon, icon_button, illustrated, toggle_button};

use crate::request::Request;

#[derive(Default)]
pub(super) struct Choices {
    grid: bool,
    size: i8,
    owner: Option<(ro_session::DocumentId, ro_session::Revision, usize, usize)>,
    pub(super) marked: BTreeSet<usize>,
}

impl Choices {
    pub(super) fn columns(&self, width: f32) -> usize {
        if self.grid {
            let ideal = 90. + 15. * f32::from(self.size);
            ((width / ideal).floor() as usize).clamp(2, 6)
        } else {
            1
        }
    }

    pub(super) fn factor(&self) -> f32 {
        1. + 0.15 * f32::from(self.size)
    }

    pub(super) fn toggle(&mut self, session: &PdfSession, index: usize) {
        if self.marked.is_empty() {
            self.marked.extend(session.selection().pages());
        }
        if !self.marked.remove(&index) {
            self.marked.insert(index);
        }
    }

    fn picked(&self, session: &PdfSession) -> Vec<usize> {
        if self.marked.is_empty() {
            session.selection().pages().collect()
        } else {
            self.marked.iter().copied().collect()
        }
    }

    pub(super) fn tools(
        &mut self,
        ui: &mut Ui,
        session: &PdfSession,
        language: Language,
        preview: bool,
        output: &mut Vec<Request>,
    ) {
        let selection = session.selection();
        let owner = (
            session.id(),
            session.revision(),
            selection.page,
            selection.extent,
        );
        if self.owner.replace(owner) != Some(owner) {
            self.marked.clear();
        }
        let editable = session.model().read_only.is_none();
        let duplicate = language.pick("Дублировать страницы", "Duplicate pages");
        if preview {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 2.;
                let smaller = language.pick("Уменьшить миниатюры", "Smaller thumbnails");
                let larger = language.pick("Увеличить миниатюры", "Larger thumbnails");
                if icon_button(ui, Icon::Minus, smaller, self.size > -2).clicked() {
                    self.size -= 1;
                }
                if icon_button(ui, Icon::Plus, larger, self.size < 2).clicked() {
                    self.size += 1;
                }
                let grid = language.pick("Сетка миниатюр", "Thumbnail grid");
                if toggle_button(ui, Icon::Sorter, grid, self.grid).clicked() {
                    self.grid = !self.grid;
                }
                if icon_button(ui, Icon::Copy, duplicate, editable).clicked() {
                    output.push(Action::from(PageAction::Duplicate(self.picked(session))).into());
                }
            });
        }
        let count = self.marked.len();
        if count == 0 {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 2.;
            ui.label(tr!(language, "Отмечено: {count}", "Marked: {count}"));
            if icon_button(
                ui,
                Icon::Close,
                language.pick("Снять отметки", "Clear marks"),
                true,
            )
            .clicked()
            {
                self.marked.clear();
            }
        });
        if editable && !self.marked.is_empty() {
            ui.horizontal_wrapped(|ui| {
                if !preview && icon_button(ui, Icon::Copy, duplicate, true).clicked() {
                    output.push(Action::from(PageAction::Duplicate(self.picked(session))).into());
                }
                let turn = language.pick("Повернуть отмеченные страницы", "Rotate marked pages");
                if icon_button(ui, Icon::Turn, turn, true).clicked() {
                    output.push(Action::from(PageAction::TurnMarked(self.picked(session))).into());
                }
                let remove = language.pick("Удалить отмеченные", "Delete marked");
                if ui
                    .add_enabled(
                        count < session.model().pages.len(),
                        egui::Button::new(remove),
                    )
                    .clicked()
                {
                    output
                        .push(Action::from(PageAction::RemoveMarked(self.picked(session))).into());
                }
            });
        }
    }

    pub(super) fn duplicate_menu(
        &self,
        ui: &mut Ui,
        session: &PdfSession,
        l: Language,
        output: &mut Vec<Request>,
    ) {
        let name = l.pick("Дублировать страницы", "Duplicate pages");
        if ui.add(illustrated(Icon::Copy, name)).clicked() {
            output.push(Action::from(PageAction::Duplicate(self.picked(session))).into());
            ui.close();
        }
    }
}
