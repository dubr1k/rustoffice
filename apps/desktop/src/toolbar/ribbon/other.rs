//! Для PDF и текстовых файлов сохраняем общие группы и добавляем их собственные инструменты.
use super::{
    Tools,
    controls::{field, group, stack},
};
use crate::views::View;
use egui::Ui;
use ro_documents::DocumentKind;
use ro_latex_view::Mode as Paged;
use ro_markdown_view::Mode;
use ro_pdf::AnnotationKind as Mark;
use ro_shell::{Action, Command, Tab, actions::PageAction};
use ro_view_kit::Icon;

impl Tools<'_> {
    pub(super) fn other_home(&mut self, ui: &mut Ui, tab: &Tab, view: Option<&mut View>) {
        let l = self.language;
        if tab.document.kind() == DocumentKind::Pdf {
            group(ui, l.pick("Примечания", "Annotations"), |ui| {
                for (icon, kind, ru, en) in [
                    (Icon::Highlight, Mark::Highlight, "Выделить", "Highlight"),
                    (Icon::Note, Mark::Note, "Примечание", "Comment"),
                    (Icon::Text, Mark::TextBox, "Надпись", "Text Box"),
                    (Icon::Frame, Mark::Rectangle, "Прямоугольник", "Rectangle"),
                ] {
                    self.tile(ui, icon, Command::Edit(Action::Annotate(kind)), ru, en);
                }
                stack(ui, |ui, top| {
                    let (text, kind) = if top {
                        (
                            egui::RichText::new(l.pick("Ч", "U")).underline(),
                            Mark::Underline,
                        )
                    } else {
                        (
                            egui::RichText::new(l.pick("З", "S")).strikethrough(),
                            Mark::Strikeout,
                        )
                    };
                    self.letter(ui, text, Action::Annotate(kind), false);
                });
                self.tile(ui, Icon::Pen, Command::Pen, "Перо", "Pen");
            });
            group(ui, l.pick("Страницы", "Pages"), |ui| {
                self.tile(
                    ui,
                    Icon::Rewrite,
                    Command::EditPage,
                    "Изменить страницу",
                    "Edit Page",
                );
                self.tile(
                    ui,
                    Icon::Recognize,
                    Command::Recognize,
                    "Распознать текст",
                    "Recognize Text",
                );
                self.tile(
                    ui,
                    Icon::Turn,
                    PageAction::Turn(1).into(),
                    "Повернуть",
                    "Rotate",
                );
                self.tile(
                    ui,
                    Icon::Page,
                    Command::InsertPages,
                    "Вставить страницы",
                    "Insert Pages",
                );
            });
            return;
        }
        if let Some(name) = crate::bar::source_language(tab) {
            group(
                ui,
                l.pick("Исходный текст", "Source Code"),
                |ui| {
                    ui.strong(name);
                    self.tile(
                        ui,
                        Icon::Outline,
                        Command::Toggle(ro_shell::Panel::Outline),
                        "Структура файла",
                        "File Outline",
                    );
                },
            );
            return;
        }
        let md = tab.document.kind() == DocumentKind::Markdown;
        group(
            ui,
            l.pick("Режимы просмотра", "Views"),
            |ui| match view {
                Some(View::Markdown(v)) => {
                    for (mode, name) in [
                        (Mode::Source, l.pick("Исходник", "Source")),
                        (Mode::Visual, l.pick("Визуально", "Visual")),
                        (Mode::Split, l.pick("Рядом", "Split")),
                        (Mode::Preview, l.pick("Просмотр", "Preview")),
                    ] {
                        ui.selectable_value(&mut v.mode, mode, name);
                    }
                }
                Some(View::Latex(v, _)) => {
                    for (mode, name) in [
                        (Paged::Source, l.pick("Исходник", "Source")),
                        (Paged::Split, l.pick("Рядом", "Split")),
                        (Paged::Pages, l.pick("Страницы", "Pages")),
                    ] {
                        ui.selectable_value(&mut v.mode, mode, name);
                    }
                }
                _ => {}
            },
        );
        group(ui, l.pick("Шрифт", "Font"), |ui| {
            self.letters(ui, false, md)
        });
        group(ui, l.pick("Абзац", "Paragraph"), |ui| {
            self.lists(ui);
            if md {
                self.tile(
                    ui,
                    Icon::Check,
                    Command::Edit(Action::ToggleTask),
                    "Задача",
                    "Task",
                );
            }
        });
        group(ui, l.pick("Стили", "Styles"), |ui| {
            field(ui, |ui| self.style(ui))
        });
    }
}
