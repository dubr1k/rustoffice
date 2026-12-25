//! Исправления документа Writer: запись, вид и решение.

use egui::{RichText, Ui};
use ro_documents::{Joining, zoned_time};
use ro_shell::{Action, Command};
use ro_view_kit::{Icon, Kit, illustrated};
use ro_writer::{ReviewView, RevisionKind, WriterSession};

use crate::inspector::heading;
use crate::request::Request;

pub fn show(
    ui: &mut Ui,
    kit: &Kit,
    session: &WriterSession,
    view: ReviewView,
    editable: bool,
    output: &mut Vec<Request>,
) {
    let (language, document) = (kit.language, session.model());
    let has_revisions = document.has_revisions();
    heading(ui, language.pick("Исправления", "Tracked changes"));
    ui.horizontal_wrapped(|ui| {
        for (kind, icon, title) in [
            (
                Joining::Compare,
                Icon::SplitView,
                language.pick("Сравнить с файлом…", "Compare with a file…"),
            ),
            (
                Joining::Combine,
                Icon::Layers,
                language.pick("Объединить с файлом…", "Combine with a file…"),
            ),
        ] {
            if ui.add(illustrated(icon, title)).clicked() {
                output.push(Command::JoinFile(kind).into());
            }
        }
    });
    if editable {
        let mut is_on = document.tracks_changes;
        let title = language.pick("Записывать исправления", "Track changes");
        if ui.checkbox(&mut is_on, title).changed() {
            output.push(Action::ToggleTracking.into());
        }
        if is_on {
            let author = &document.reviewer.author;
            let title = language.pick("Подпись:", "Signed as:");
            ui.label(RichText::new(format!("{title} {author}")).weak());
        }
    }
    if !has_revisions {
        return;
    }
    let views = [
        (
            ReviewView::Markup,
            language.pick("С исправлениями", "All markup"),
        ),
        (ReviewView::Final, language.pick("Итоговый", "Final")),
        (ReviewView::Original, language.pick("Исходный", "Original")),
    ];
    ui.horizontal_wrapped(|ui| {
        for (kind, title) in views {
            if ui.selectable_label(view == kind, title).clicked() {
                output.push(Command::Review(kind).into());
            }
        }
    });
    let (inserted, deleted) = document.count_revisions();
    let title = language.pick("Вставок:", "Insertions:");
    let other = language.pick("удалений:", "deletions:");
    ui.label(RichText::new(format!("{title} {inserted}, {other} {deleted}")).weak());
    ui.horizontal_wrapped(|ui| {
        for (back, icon, title) in [
            (
                true,
                Icon::ArrowLeft,
                language.pick("Предыдущее", "Previous"),
            ),
            (false, Icon::Arrow, language.pick("Следующее", "Next")),
        ] {
            if ui.add(illustrated(icon, title)).clicked() {
                output.push(Action::NextRevision { back }.into());
            }
        }
    });
    if view == ReviewView::Markup {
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
        if editable && document.review_scope(session.selection()).is_some() {
            choice(
                ui,
                [
                    language.pick("Принять", "Accept"),
                    language.pick("Отклонить", "Reject"),
                ],
                Action::ResolveRevision,
                output,
            );
        }
    }
    if editable {
        choice(
            ui,
            [
                language.pick("Принять все", "Accept all"),
                language.pick("Отклонить все", "Reject all"),
            ],
            Action::ResolveAll,
            output,
        );
    }
}

fn choice(
    ui: &mut Ui,
    titles: [&str; 2],
    action: impl Fn(bool) -> Action,
    output: &mut Vec<Request>,
) {
    ui.horizontal_wrapped(|ui| {
        for ((accept, icon), title) in [(true, Icon::Check), (false, Icon::Close)]
            .into_iter()
            .zip(titles)
        {
            if ui.add(illustrated(icon, title)).clicked() {
                output.push(action(accept).into());
            }
        }
    });
}
