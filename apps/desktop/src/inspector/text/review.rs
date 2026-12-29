//! Сводка и подписи исправлений рядом с обсуждениями.
use egui::{RichText, Ui};
use ro_documents::zoned_time;
use ro_i18n::Language;
use ro_writer::{RevisionKind, WriterSession};

pub fn show(ui: &mut Ui, language: Language, session: &WriterSession) {
    let document = session.model();
    if !document.has_revisions() {
        return;
    }
    let (inserted, deleted) = document.count_revisions();
    let title = language.pick("Вставок:", "Insertions:");
    let other = language.pick("удалений:", "deletions:");
    ui.label(RichText::new(format!("{title} {inserted}, {other} {deleted}")).weak());
    if let Some(found) = document.revision_at(session.selection()) {
        ui.add_space(4.0);
        for mark in found.mark.chain() {
            let kind = match mark.kind {
                RevisionKind::Inserted => language.pick("Вставка", "Insertion"),
                RevisionKind::Deleted => language.pick("Удаление", "Deletion"),
            };
            ui.label(format!("{kind}, {}", mark.author));
            let time = zoned_time(&mark.created, ro_host::utc_offset_minutes());
            if !time.is_empty() {
                ui.label(RichText::new(time).small().weak());
            }
        }
    }
}
