//! Примечания в сетке: подсказка под указателем.

use egui::{Response, RichText, Ui};
use ro_calc::CellKey;
use ro_i18n::{Language, tr};
use ro_sheets::{Remark, SheetsSession};

use crate::view::{Areas, SheetsView};

/// Длинное обсуждение читают в панели свойств.
const MAX_REPLIES: usize = 4;
const MAX_TEXT: usize = 400;
const WIDTH: f32 = 320.0;

impl SheetsView {
    pub(crate) fn remarks(
        &self,
        session: &SheetsSession,
        response: &Response,
        areas: &Areas,
        language: Language,
    ) {
        let point = response.hover_pos().filter(|_| !response.dragged());
        let point = point.filter(|point| self.edit.is_none() && areas.cells.contains(*point));
        let Some(point) = point else { return };
        let book = session.model();
        let sheet = session.selection().sheet;
        let mut cell = self.cell_at(point, areas.cells);
        if let Some(merged) = book.layout(sheet).and_then(|layout| layout.merged_at(cell)) {
            cell = merged.start;
        }
        let Some(comment) = book.comment_at(CellKey::new(sheet, cell)) else {
            return;
        };
        let thread = &comment.thread;
        response.clone().on_hover_ui_at_pointer(|ui| {
            ui.set_max_width(WIDTH);
            remark(ui, &thread.remark);
            for reply in thread.replies.iter().take(MAX_REPLIES) {
                ui.separator();
                remark(ui, reply);
            }
            let rest = thread.replies.len().saturating_sub(MAX_REPLIES);
            if rest > 0 {
                ui.weak(tr!(language, "Ещё ответов: {rest}", "More replies: {rest}"));
            }
            if thread.is_resolved {
                ui.weak(language.pick("Решено", "Resolved"));
            }
        });
    }
}

fn remark(ui: &mut Ui, remark: &Remark) {
    if !remark.signature.author.is_empty() {
        ui.label(RichText::new(&remark.signature.author).strong());
    }
    let mut symbols = remark.text.chars();
    let mut text: String = symbols.by_ref().take(MAX_TEXT).collect();
    if symbols.next().is_some() {
        text.push('…');
    }
    ui.add(egui::Label::new(text).wrap());
}
