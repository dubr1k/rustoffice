//! Ветки обсуждений доступны независимо от панели свойств.
use super::{Inspector, cells, slides, text};
use crate::request::Request;
use egui::{ScrollArea, Ui};
use ro_documents::OpenDocument;
use ro_shell::{Command, Tab};
use ro_view_kit::{Icon, Kit, icon_button};
use ro_writer::ProtectionMode;

impl Inspector {
    pub(crate) fn discussion(
        &mut self,
        ui: &mut Ui,
        kit: &Kit,
        tab: &Tab,
        author: &str,
        output: &mut Vec<Request>,
    ) {
        let l = kit.language;
        let heading = if matches!(tab.document, OpenDocument::Pdf(_)) {
            l.pick("Пометки", "Annotations")
        } else {
            l.pick("Обсуждения", "Discussions")
        };
        ui.horizontal(|ui| {
            ui.strong(heading);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon_button(
                    ui,
                    Icon::Close,
                    l.pick("Закрыть обсуждения", "Close discussions"),
                    true,
                )
                .clicked()
                {
                    output.push(Command::Discussion.into());
                }
            });
        });
        let editor = self.comments.entry(tab.document.id()).or_default();
        let editable = tab.document.read_only().is_none();
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| match &tab.document {
                OpenDocument::Writer(opened) => {
                    let session = &opened.session;
                    let mode = session.model().protection.as_ref().map(|p| p.mode);
                    let can = matches!(
                        mode,
                        None | Some(ProtectionMode::Comments | ProtectionMode::TrackedChanges)
                    );
                    text::review(ui, l, session);
                    text::comments(ui, kit, session, editor, (author, editable && can), output);
                }
                OpenDocument::Sheets(opened) => {
                    cells::comments(ui, kit, &opened.session, editor, (author, editable), output)
                }
                OpenDocument::Slides(opened) => {
                    let session = &opened.session;
                    let deck = session.model();
                    let selection = session.selection();
                    if let Ok(slide) = deck.slide(selection.slide) {
                        editor.take_call();
                        slides::comments::show(
                            ui,
                            kit,
                            editor,
                            deck,
                            slide,
                            selection.shape,
                            (author, editable && !slide.id.is_page()),
                            output,
                        );
                    }
                }
                OpenDocument::Pdf(opened) => self.page.discussion(ui, l, &opened.session, output),
                _ => {}
            });
    }
}
