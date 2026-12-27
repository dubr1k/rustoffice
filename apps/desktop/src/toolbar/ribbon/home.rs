//! Главная. Две строки форматирования и крупные кнопки основных команд.
use super::super::{Tools, View};
use super::controls::{field, group, stack};
use crate::request::Request;
use egui::Ui;
use ro_documents::{DocumentKind as Kind, OpenDocument};
use ro_shell::{
    Action, Command, Tab, Window,
    actions::{self, CellAction, SlideAction},
};
use ro_view_kit::{Icon, Kit};
use std::sync::Arc;

pub(in crate::toolbar) fn show(
    ui: &mut Ui,
    kit: &mut Kit,
    fonts: &Arc<[String]>,
    (tab, window): (&Tab, &Window),
    view: Option<&mut View>,
    output: &mut Vec<Request>,
) {
    let l = kit.language;
    let kind = tab.document.kind();
    let mut t = Tools {
        ribbon: true,
        language: l,
        document: &tab.document,
        state: actions::state(&tab.document),
        is_mac: ui.ctx().os().is_mac(),
        output,
    };
    super::band(ui, ui.scope_id().with(("home", tab.id())), l, |ui| {
        group(ui, l.pick("Буфер обмена", "Clipboard"), |ui| {
            t.tile(ui, Icon::Paste, Command::Paste, "Вставить", "Paste");
            stack(ui, |ui, top| {
                if top {
                    t.button(ui, Icon::Cut, Command::Cut)
                } else {
                    t.button(ui, Icon::Copy, Command::Copy)
                }
            });
        });
        if let OpenDocument::Slides(own) = &tab.document {
            group(ui, l.pick("Слайды", "Slides"), |ui| {
                if own.session.selection().slide.is_page() {
                    t.tile(
                        ui,
                        Icon::Plus,
                        SlideAction::AddLayout.into(),
                        "Вставить макет",
                        "Insert Layout",
                    );
                    t.holders(ui);
                } else {
                    t.tile(
                        ui,
                        Icon::Slide,
                        SlideAction::Add(None).into(),
                        "Создать слайд",
                        "New Slide",
                    );
                    t.layouts(ui, &own.session);
                }
            });
        }
        if matches!(kind, Kind::Writer | Kind::Sheets | Kind::Slides) {
            group(ui, l.pick("Шрифт", "Font"), |ui| {
                stack(ui, |ui, top| {
                    if top {
                        t.font(ui, fonts, |name| match kind {
                            Kind::Sheets => CellAction::Font(name).into(),
                            Kind::Slides => SlideAction::Font(name).into(),
                            _ => Action::Font(name),
                        });
                        t.size(ui);
                    } else {
                        t.letters(ui, true, kind == Kind::Writer);
                        if kind == Kind::Sheets {
                            t.borders(ui);
                            t.color(ui, true);
                        }
                        if kind == Kind::Slides {
                            t.slide_paints(ui, true);
                        } else {
                            t.color(ui, false);
                        }
                    }
                })
            });
            let para = if kind == Kind::Sheets {
                l.pick("Выравнивание", "Alignment")
            } else {
                l.pick("Абзац", "Paragraph")
            };
            group(ui, para, |ui| {
                stack(ui, |ui, top| {
                    if top {
                        if kind == Kind::Sheets {
                            t.cells(ui);
                        } else {
                            t.lists(ui);
                        }
                        if kind == Kind::Writer {
                            t.marks(ui, window.formatting_marks);
                            t.paragraph_menu(ui);
                        }
                    } else {
                        t.alignment(ui, kind == Kind::Writer);
                    }
                })
            });
            if kind == Kind::Writer {
                group(ui, l.pick("Вставка", "Insert"), |ui| {
                    t.text_table(ui)
                });
            }
            if let OpenDocument::Writer(own) = &tab.document
                && own
                    .session
                    .model()
                    .selected_lines(own.session.selection(), ro_writer::Axis::Rows)
                    .is_some()
            {
                group(ui, l.pick("Таблица", "Table"), |ui| {
                    t.menu_tile(
                        ui,
                        Icon::Table,
                        l.pick("Выравнивание", "Alignment"),
                        |ui, t| {
                            ui.vertical(|ui| {
                                ui.set_width(218.);
                                crate::inspector::text::alignment::show(
                                    ui,
                                    l,
                                    &own.session,
                                    t.output,
                                );
                            });
                        },
                    );
                });
            }
            match kind {
                Kind::Writer => group(ui, l.pick("Стили", "Styles"), |ui| {
                    for level in 0..=2 {
                        let label = if level == 0 {
                            l.pick("Обычный", "Normal").to_owned()
                        } else {
                            format!("{} {level}", l.pick("Заголовок", "Heading"))
                        };
                        let mut text =
                            egui::RichText::new(label).size([13., 17., 15.][level as usize]);
                        if level != 0 {
                            text = text.color(ui.visuals().hyperlink_color).strong();
                        }
                        let command = Command::Edit(Action::Heading(level));
                        let button = egui::Button::new(text)
                            .min_size(egui::vec2(80., 50.))
                            .selected(t.state.heading == level);
                        if ui
                            .add_enabled(command.is_available(Some(t.document)), button)
                            .clicked()
                        {
                            t.output.push(command.into());
                        }
                    }
                    stack(ui, |ui, top| {
                        if top {
                            t.style(ui)
                        } else {
                            t.style_buttons(ui)
                        }
                    })
                }),
                Kind::Sheets => {
                    group(ui, l.pick("Число", "Number"), |ui| {
                        field(ui, |ui| t.number_format(ui))
                    });
                    group(ui, l.pick("Стили", "Styles"), |ui| {
                        t.tile(
                            ui,
                            Icon::Table,
                            Command::Edit(Action::Cells(CellAction::AddTable)),
                            "Форматировать как таблицу",
                            "Format as Table",
                        )
                    });
                }
                _ => group(ui, l.pick("Рисование", "Drawing"), |ui| {
                    t.shapes(ui);
                    t.arrange(ui);
                    t.slide_paints(ui, false);
                }),
            }
        } else {
            t.other_home(ui, tab, view, kit);
        }
        group(ui, l.pick("Редактирование", "Editing"), |ui| {
            t.tile(ui, Icon::Search, Command::Find, "Найти", "Find");
            if kind == Kind::Sheets {
                t.tile(ui, Icon::Filter, Command::FilterRule, "Фильтр", "Filter");
            }
        });
        group(ui, l.pick("Правка", "Edit"), |ui| {
            t.button(ui, Icon::Save, Command::Save);
            t.button(ui, Icon::Undo, Command::Edit(Action::Undo));
            t.button(ui, Icon::Redo, Command::Edit(Action::Redo));
        });
    });
}
