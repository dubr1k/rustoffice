use super::{Tools, controls::group};
use egui::Ui;
use ro_documents::DocumentKind as K;
use ro_shell::{
    Action, Command,
    actions::{CellAction, SlideAction},
};
use ro_view_kit::Icon;
impl Tools<'_> {
    pub(super) fn insert_band(&mut self, ui: &mut Ui) {
        let l = self.language;
        let kind = self.document.kind();
        if matches!(kind, K::Writer | K::Slides | K::Sheets) {
            group(ui, l.pick("Таблицы", "Tables"), |ui| match kind {
                K::Sheets => {
                    self.tile(
                        ui,
                        Icon::Table,
                        CellAction::AddPivot.into(),
                        "Сводная таблица",
                        "PivotTable",
                    );
                    self.tile(
                        ui,
                        Icon::Table,
                        CellAction::AddTable.into(),
                        "Таблица",
                        "Table",
                    );
                }
                K::Writer => self.table(ui, |r, c| {
                    Action::Layout(ro_writer::LayoutEdit::InsertTable(r as u32, c as u32))
                }),
                _ => self.table(ui, |r, c| SlideAction::Table(r, c).into()),
            });
            group(ui, l.pick("Иллюстрации", "Illustrations"), |ui| {
                self.tile(ui, Icon::Image, Command::InsertImage, "Рисунки", "Pictures");
                if kind == K::Slides {
                    self.shapes(ui);
                } else {
                    self.figures(ui);
                }
                self.charts(ui);
            });
            group(ui, l.pick("Ссылки", "Links"), |ui| {
                self.tile(ui, Icon::Link, Command::EditLink, "Ссылка", "Link");
                if kind == K::Writer {
                    self.tile(
                        ui,
                        Icon::Star,
                        Command::EditBookmark,
                        "Закладка",
                        "Bookmark",
                    );
                    self.tile(
                        ui,
                        Icon::Field,
                        Command::EditReference,
                        "Перекрестная ссылка",
                        "Cross-reference",
                    );
                }
            });
            if kind == K::Writer {
                group(ui, l.pick("Символы", "Symbols"), |ui| {
                    self.tile(
                        ui,
                        Icon::Function,
                        Command::InsertEquation,
                        "Уравнение",
                        "Equation",
                    );
                    self.fields(ui);
                });
            }
            if kind == K::Slides {
                group(ui, l.pick("Текст", "Text"), |ui| {
                    self.tile(
                        ui,
                        Icon::Text,
                        SlideAction::TextBox.into(),
                        "Надпись",
                        "Text Box",
                    )
                });
                group(ui, l.pick("Мультимедиа", "Media"), |ui| {
                    self.tile(
                        ui,
                        Icon::Film,
                        Command::InsertRecording,
                        "Видео и звук",
                        "Video and Audio",
                    )
                });
            }
        } else if kind == K::Pdf {
            group(ui, l.pick("Вставка", "Insert"), |ui| {
                self.tile(ui, Icon::Page, Command::InsertPages, "Страницы", "Pages");
                self.tile(ui, Icon::Image, Command::InsertImage, "Рисунки", "Pictures");
                self.tile(
                    ui,
                    Icon::Note,
                    Command::Edit(Action::Annotate(ro_pdf::AnnotationKind::Note)),
                    "Примечание",
                    "Comment",
                );
            });
        } else {
            group(ui, l.pick("Буфер обмена", "Clipboard"), |ui| {
                self.tile(ui, Icon::Paste, Command::Paste, "Вставить", "Paste");
                self.tile(
                    ui,
                    Icon::Text,
                    Command::PastePlain,
                    "Только текст",
                    "Keep Text Only",
                );
            });
            if kind == K::Markdown
                && !matches!(self.document, ro_documents::OpenDocument::Markdown(own) if matches!(own.session.model().syntax(), ro_markdown::Syntax::Code(_)))
            {
                group(ui, l.pick("Таблицы", "Tables"), |ui| {
                    self.text_table(ui)
                });
            }
            group(ui, l.pick("Списки", "Lists"), |ui| {
                self.lists(ui);
                if kind == K::Markdown {
                    self.tile(
                        ui,
                        Icon::Check,
                        Command::Edit(Action::ToggleTask),
                        "Задача",
                        "Task",
                    );
                }
            });
        }
    }
}
