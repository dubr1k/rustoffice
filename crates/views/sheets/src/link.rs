//! Гиперссылки в сетке: подсказка и переход с Ctrl.

use egui::{CursorIcon, Pos2, Response, Ui};
use ro_calc::CellKey;
use ro_i18n::{Language, Phrase};
use ro_sheets::{EditError, Hyperlink, LinkTarget, Selection, SheetsSession};

use crate::view::{Areas, SheetsView};

const FOREIGN: Phrase = Phrase::new(
    "ссылка ведёт к файлу или программе, RustOffice такие ссылки не открывает",
    "the link points to a file or a program, RustOffice does not open such links",
);
const LOST: Phrase = Phrase::new(
    "места, к которому вела ссылка, в книге больше нет",
    "the place the link pointed to is no longer in the workbook",
);

impl SheetsView {
    fn link_under<'a>(
        &self,
        session: &'a SheetsSession,
        point: Pos2,
        areas: &Areas,
    ) -> Option<&'a Hyperlink> {
        let is_free = self.edit.is_none() && areas.cells.contains(point);
        let sheet = session.selection().sheet;
        let key = is_free.then(|| CellKey::new(sheet, self.cell_at(point, areas.cells)))?;
        session.model().link_at(key)
    }

    /// Подсказка под указателем и переход по щелчку с Ctrl, на Mac с Command.
    pub(crate) fn links(
        &mut self,
        ui: &Ui,
        session: &mut SheetsSession,
        response: &Response,
        areas: &Areas,
        language: Language,
    ) -> Result<(), EditError> {
        let point = response.interact_pointer_pos().or(response.hover_pos());
        let Some(point) = point else { return Ok(()) };
        let Some(link) = self.link_under(session, point, areas).cloned() else {
            return Ok(());
        };
        let is_ready = ui.input(|input| input.modifiers.command);
        if is_ready && response.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if response.clicked() && is_ready {
            return self.follow(session, &link.target);
        }
        if !response.dragged() {
            response.clone().on_hover_ui_at_pointer(|ui| {
                if !link.tip.is_empty() {
                    ui.label(&link.tip);
                }
                ui.weak(link.target.to_string());
                let hint = match ui.ctx().os().is_mac() {
                    true => language.pick("⌘ и щелчок — перейти", "⌘-click to follow"),
                    false => language.pick("Ctrl и щелчок — перейти", "Ctrl+click to follow"),
                };
                ui.weak(hint);
            });
        }
        Ok(())
    }

    fn follow(
        &mut self,
        session: &mut SheetsSession,
        target: &LinkTarget,
    ) -> Result<(), EditError> {
        match target {
            LinkTarget::Address(address) => self.asked = Some(address.clone()),
            LinkTarget::Foreign(_) => return Err(EditError::Rule(FOREIGN)),
            LinkTarget::Place(place) => {
                let book = session.model();
                let found = book.link_cells(place, session.selection().sheet);
                let found = found.filter(|(sheet, _)| {
                    let layout = book.layout(*sheet);
                    layout.is_some_and(|l| l.visibility == ro_sheets::SheetVisibility::Visible)
                });
                let (sheet, range) = found.ok_or(EditError::Rule(LOST))?;
                session.select(Selection {
                    sheet,
                    active: range.start,
                    anchor: range.end,
                });
            }
        }
        Ok(())
    }
}
