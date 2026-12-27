//! Для PDF и текстовых файлов сохраняем общие группы и добавляем их собственные инструменты.
use super::{
    Tools,
    controls::{field, group, stack},
};
use crate::views::View;
use egui::Ui;
use ro_documents::DocumentKind;
use ro_pdf::AnnotationKind as Mark;
use ro_shell::{Action, Command, Tab, actions::PageAction};
use ro_view_kit::Icon;

impl Tools<'_> {
    pub(super) fn other_home(
        &mut self,
        ui: &mut Ui,
        tab: &Tab,
        view: Option<&mut View>,
        kit: &mut ro_view_kit::Kit,
    ) {
        let l = self.language;
        if tab.document.kind() == DocumentKind::Pdf {
            group(
                ui,
                l.pick("Редактировать PDF", "Edit PDF"),
                |ui| {
                    let active = view
                        .as_deref()
                        .and_then(View::pdf)
                        .is_some_and(ro_pdf_view::PdfView::is_editing_content);
                    let label = if active {
                        l.pick("Завершить правку", "Finish editing")
                    } else {
                        l.pick("Текст и изображения", "Text and images")
                    };
                    let enabled = Command::EditPage.is_available(Some(&tab.document));
                    ui.add_enabled_ui(enabled, |ui| {
                        if super::controls::mode_tile(ui, Icon::Rewrite, label, active).clicked() {
                            self.output.push(Command::EditPage.into());
                        }
                    });
                    self.tile(
                        ui,
                        Icon::Image,
                        Command::InsertImage,
                        "Добавить рисунок",
                        "Add image",
                    );
                    if Command::ReplaceImage.is_available(Some(&tab.document)) {
                        self.tile(
                            ui,
                            Icon::Image,
                            Command::ReplaceImage,
                            "Заменить",
                            "Replace",
                        );
                    }
                },
            );
            group(ui, l.pick("Аннотации", "Annotations"), |ui| {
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
        if let Some(language) = crate::bar::code_language(tab) {
            group(
                ui,
                l.pick("Исходный текст", "Source Code"),
                |ui| {
                    ui.strong(language.name());
                    self.tile(
                        ui,
                        Icon::Outline,
                        Command::Toggle(ro_shell::Panel::Outline),
                        "Структура файла",
                        "File Outline",
                    );
                },
            );
            if language != ro_markdown::CodeLanguage::Plain {
                group(ui, l.pick("Код", "Code"), |ui| {
                    crate::toolbar::code::controls(ui, kit, view)
                });
            }
            return;
        }
        let md = tab.document.kind() == DocumentKind::Markdown;
        group(ui, l.pick("Режимы", "Views"), |ui| match view {
            Some(View::Markdown(v)) => crate::toolbar::modes::markdown(ui, l, &mut v.mode, true),
            Some(View::Latex(v, _)) => crate::toolbar::modes::latex(ui, l, &mut v.mode, true),
            _ => {}
        });
        group(ui, l.pick("Шрифт", "Font"), |ui| {
            self.letters(ui, md, md)
        });
        if md {
            group(ui, l.pick("Вставка", "Insert"), |ui| {
                self.text_table(ui)
            });
        }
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
