//! Команды рецензирования над документом во всех трёх интерфейсах.
use crate::{App, request::Request, views::View};
use egui::{Button, Ui};
use ro_documents::{Joining, OpenDocument};
use ro_i18n::Language;
use ro_pdf::AnnotationKind;
use ro_shell::{Action, Command};
use ro_view_kit::{Icon, illustrated};
use ro_writer::{ReviewView, WriterSession};

impl App {
    pub(crate) fn review_tools(&self, ui: &mut Ui, output: &mut Vec<Request>) {
        let Some(tab) = self.window.active() else {
            return;
        };
        let l = self.window.language;
        let doc = &tab.document;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().button_padding = egui::vec2(7., 5.);
            ui.spacing_mut().item_spacing.x = 5.;
            match doc {
                OpenDocument::Writer(opened) => {
                    let view = match self.views.get(&tab.id()) {
                        Some(View::Writer(v)) => v.review,
                        _ => ReviewView::Markup,
                    };
                    writer(
                        ui,
                        l,
                        &opened.session,
                        view,
                        doc.read_only().is_none(),
                        output,
                    );
                }
                OpenDocument::Pdf(opened) => {
                    let can_edit =
                        doc.read_only().is_none() && opened.session.selection().region.is_some();
                    for (icon, kind, label) in [
                        (Icon::Note, AnnotationKind::Note, l.pick("Заметка", "Note")),
                        (
                            Icon::Highlight,
                            AnnotationKind::Highlight,
                            l.pick("Выделить", "Highlight"),
                        ),
                        (
                            Icon::Letter,
                            AnnotationKind::Strikeout,
                            l.pick("Зачеркнуть", "Strike out"),
                        ),
                        (
                            Icon::Letter,
                            AnnotationKind::Underline,
                            l.pick("Подчеркнуть", "Underline"),
                        ),
                    ] {
                        if ui
                            .add_enabled(can_edit, illustrated(icon, label))
                            .on_disabled_hover_text(l.pick(
                                "Выделите область на редактируемой странице",
                                "Select an area on an editable page",
                            ))
                            .clicked()
                        {
                            output.push(Action::Annotate(kind).into());
                        }
                    }
                }
                _ => {}
            }
            if matches!(
                doc,
                OpenDocument::Writer(_) | OpenDocument::Sheets(_) | OpenDocument::Slides(_)
            ) {
                let add = Command::AddComment;
                let label = l.pick("Новое примечание", "New comment");
                if ui
                    .add_enabled(add.is_available(Some(doc)), illustrated(Icon::Note, label))
                    .clicked()
                {
                    output.push(add.into());
                }
            }
            if Command::Discussion.is_available(Some(doc)) {
                let label = if matches!(doc, OpenDocument::Pdf(_)) {
                    l.pick("Пометки", "Annotations")
                } else {
                    l.pick("Обсуждения", "Discussions")
                };
                if ui
                    .add(Button::selectable(self.window.panels.discussion, label))
                    .clicked()
                {
                    output.push(Command::Discussion.into());
                }
            }
            if !matches!(doc, OpenDocument::Writer(_)) {
                for (command, label) in [
                    (
                        Command::EditJournal,
                        l.pick("Правки с открытия", "Edits since opening"),
                    ),
                    (
                        Command::Versions,
                        l.pick("История версий", "Version history"),
                    ),
                    (Command::Spelling, l.pick("Правописание", "Spelling")),
                ] {
                    if ui
                        .add_enabled(command.is_available(Some(doc)), Button::new(label))
                        .clicked()
                    {
                        output.push(command.into());
                    }
                }
            }
            let name = self.shared.settings.author.trim();
            let name = if name.is_empty() { "RustOffice" } else { name };
            let settings = l.pick("Настройки рецензирования", "Review settings");
            let title = format!("{} · {name}", l.pick("Автор", "Author"));
            if ui
                .add_sized([168., 28.], Button::new(&title).truncate())
                .accessible_name(settings)
                .on_hover_text(format!("{settings}\n{title}"))
                .clicked()
            {
                output.push(Command::ReviewSettings.into());
            }
        });
    }
}

fn writer(
    ui: &mut Ui,
    l: Language,
    session: &WriterSession,
    view: ReviewView,
    editable: bool,
    output: &mut Vec<Request>,
) {
    let doc = session.model();
    let editable = editable && doc.protection.is_none();
    let toggle = illustrated(Icon::Pen, l.pick("Записывать исправления", "Track changes"))
        .selected(doc.tracks_changes);
    if ui
        .add_enabled(editable, toggle)
        .on_hover_text(crate::bar::hint(
            &Command::Edit(Action::ToggleTracking),
            l,
            ui.ctx().os().is_mac(),
        ))
        .clicked()
    {
        output.push(Action::ToggleTracking.into());
    }
    let any = doc.has_revisions();
    let views = [
        (ReviewView::Markup, l.pick("С исправлениями", "All markup")),
        (ReviewView::Final, l.pick("Итоговый", "Final")),
        (ReviewView::Original, l.pick("Исходный", "Original")),
    ];
    let current = views
        .iter()
        .find(|(kind, _)| *kind == view)
        .unwrap_or(&views[0])
        .1;
    ui.add_enabled_ui(any, |ui| {
        egui::ComboBox::from_id_salt("writer-review-view")
            .selected_text(current)
            .width(135.)
            .show_ui(ui, |ui| {
                for (kind, label) in views {
                    if ui.selectable_label(kind == view, label).clicked() {
                        output.push(Command::Review(kind).into());
                    }
                }
            })
            .response
            .accessible_name(l.pick("Отображение исправлений", "Display for review"));
    });
    let enabled = any
        && session
            .model()
            .paragraphs()
            .iter()
            .any(|p| p.revisions().next().is_some());
    for (back, icon, label) in [
        (true, Icon::ArrowLeft, l.pick("Предыдущее", "Previous")),
        (false, Icon::Arrow, l.pick("Следующее", "Next")),
    ] {
        if ui.add_enabled(enabled, illustrated(icon, label)).clicked() {
            output.push(Action::NextRevision { back }.into());
        }
    }
    let selected = any
        && editable
        && view == ReviewView::Markup
        && doc.review_scope(session.selection()).is_some();
    for (accept, icon, label) in [
        (true, Icon::Check, l.pick("Принять", "Accept")),
        (false, Icon::Close, l.pick("Отклонить", "Reject")),
    ] {
        if ui.add_enabled(selected, illustrated(icon, label)).clicked() {
            output.push(Action::ResolveRevision(accept).into());
        }
    }
    ui.menu_button(l.pick("Ещё", "More"), |ui| {
        for (command, enabled, label) in [
            (
                Command::Edit(Action::ResolveAll(true)),
                any && editable,
                l.pick("Принять все", "Accept all"),
            ),
            (
                Command::Edit(Action::ResolveAll(false)),
                any && editable,
                l.pick("Отклонить все", "Reject all"),
            ),
            (
                Command::JoinFile(Joining::Compare),
                true,
                l.pick("Сравнить с файлом…", "Compare with a file…"),
            ),
            (
                Command::JoinFile(Joining::Combine),
                true,
                l.pick("Объединить с файлом…", "Combine with a file…"),
            ),
            (
                Command::EditJournal,
                true,
                l.pick("Правки с открытия", "Edits since opening"),
            ),
        ] {
            if ui.add_enabled(enabled, Button::new(label)).clicked() {
                output.push(command.into());
                ui.close();
            }
        }
    });
}
