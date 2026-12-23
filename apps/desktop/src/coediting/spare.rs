//! Целая копия документа: чужая правка может сбить программу на полпути.

use egui::Context;
use ro_documents::OpenDocument;

/// Как часто обновлять копию, секунд.
const EVERY: f64 = 60.0;

pub(super) struct Spare {
    pub document: OpenDocument,
    at: f64,
}

impl Spare {
    pub fn of(document: &OpenDocument) -> Self {
        Self {
            document: document.clone(),
            at: 0.0,
        }
    }

    pub fn keep(&mut self, ctx: &Context, document: &OpenDocument) {
        let now = ctx.input(|input| input.time);
        if now - self.at >= EVERY && self.document.revision() != document.revision() {
            self.document = document.clone();
            self.at = now;
        }
    }
}
