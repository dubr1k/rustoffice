use super::Section;
use super::{Tools, controls::group};
use crate::inspector::{
    cells::print,
    slides::{motion, page},
    text::section,
};
use egui::Ui;
use ro_documents::OpenDocument;
use ro_shell::{Command, actions::CellAction};
use ro_view_kit::Icon;
impl Tools<'_> {
    pub(super) fn settings_band(&mut self, ui: &mut Ui, tab: Section) {
        let l = self.language;
        match self.document {
            OpenDocument::Slides(own) => {
                let deck = own.session.model();
                let selection = own.session.selection();
                let Ok(slide) = deck.slide(selection.slide) else {
                    return;
                };
                match tab {
                    Section::Design => group(ui, l.pick("Темы", "Themes"), |ui| {
                        self.menu_tile(
                            ui,
                            Icon::Paint,
                            l.pick("Темы и фон", "Themes and Background"),
                            |ui, t| page::show(ui, l, deck, slide, &deck.theme(slide), t.output),
                        );
                        self.tile(
                            ui,
                            Icon::Frame,
                            Command::EditMaster,
                            "Образец слайдов",
                            "Slide Master",
                        );
                    }),
                    Section::Transitions => group(
                        ui,
                        l.pick("Переход к этому слайду", "Transition to This Slide"),
                        |ui| {
                            use ro_slides::TransitionKind as T;
                            for (kind, icon, ru, en) in [
                                (None, Icon::Slide, "Нет", "None"),
                                (
                                    Some(T::Cut {
                                        through_black: false,
                                    }),
                                    Icon::Layers,
                                    "Смена",
                                    "Cut",
                                ),
                                (
                                    Some(T::Fade {
                                        through_black: false,
                                    }),
                                    Icon::Fill,
                                    "Выцветание",
                                    "Fade",
                                ),
                                (
                                    Some(T::Push(Default::default())),
                                    Icon::ChevronRight,
                                    "Сдвиг",
                                    "Push",
                                ),
                                (
                                    Some(T::Wipe(Default::default())),
                                    Icon::Frame,
                                    "Стирание",
                                    "Wipe",
                                ),
                            ] {
                                let mut transition = slide.transition.clone().unwrap_or_default();
                                transition.kind = kind;
                                let keep = kind.is_some()
                                    || transition.after.is_some()
                                    || !transition.on_click;
                                self.tile(
                                    ui,
                                    icon,
                                    ro_shell::actions::SlideAction::Transition(
                                        keep.then_some(transition),
                                        false,
                                    )
                                    .into(),
                                    ru,
                                    en,
                                );
                            }
                            self.menu_tile(
                                ui,
                                Icon::Layers,
                                l.pick("Параметры эффектов", "Effect Options"),
                                |ui, t| motion::transition(ui, l, slide, t.output),
                            );
                        },
                    ),
                    _ => group(
                        ui,
                        l.pick("Расширенная анимация", "Advanced Animation"),
                        |ui| {
                            self.menu_tile(
                                ui,
                                Icon::Star,
                                l.pick("Добавить анимацию", "Add Animation"),
                                |ui, t| motion::show(ui, l, slide, selection, t.output),
                            );
                        },
                    ),
                }
            }
            OpenDocument::Writer(own) if tab == Section::Layout => {
                let session = &own.session;
                let part = session
                    .model()
                    .section_at(session.selection().head.paragraph);
                group(
                    ui,
                    l.pick("Параметры страницы", "Page Setup"),
                    |ui| {
                        self.menu_tile(
                            ui,
                            Icon::Page,
                            l.pick("Поля и размер", "Margins and Size"),
                            |ui, t| section::paper(ui, l, part, t.output),
                        );
                        self.menu_tile(
                            ui,
                            Icon::Borders,
                            l.pick("Колонки", "Columns"),
                            |ui, t| section::columns(ui, l, part, t.output),
                        );
                        self.menu_tile(
                            ui,
                            Icon::Layers,
                            l.pick("Разрывы", "Breaks"),
                            |ui, t| section::breaks(ui, l, session, t.output),
                        );
                    },
                );
                group(ui, l.pick("Страница", "Page"), |ui| {
                    self.menu_tile(
                        ui,
                        Icon::Frame,
                        l.pick("Колонтитулы", "Headers and Footers"),
                        |ui, t| section::bands(ui, l, session, t.output),
                    )
                });
            }
            OpenDocument::Writer(_) => group(
                ui,
                l.pick("Форматирование документа", "Document Formatting"),
                |ui| {
                    self.style(ui);
                    self.tile(
                        ui,
                        Icon::Letter,
                        Command::NewStyle,
                        "Создать стиль",
                        "Create a Style",
                    );
                },
            ),
            OpenDocument::Sheets(own) => {
                let sel = own.session.selection();
                let Some(layout) = own.session.model().layout(sel.sheet) else {
                    return;
                };
                let mut setup = layout.print.clone();
                group(
                    ui,
                    l.pick("Параметры страницы", "Page Setup"),
                    |ui| {
                        self.menu_tile(
                            ui,
                            Icon::Page,
                            l.pick("Параметры страницы", "Page Setup"),
                            |ui, _| print::paper(ui, l, &mut setup),
                        );
                        self.menu_tile(
                            ui,
                            Icon::Layers,
                            l.pick("Разрывы", "Breaks"),
                            |ui, _| print::breaks(ui, l, sel.range(), &mut setup),
                        );
                    },
                );
                group(ui, l.pick("Вписать", "Scale to Fit"), |ui| {
                    self.menu_tile(
                        ui,
                        Icon::Search,
                        l.pick("Масштаб", "Scale"),
                        |ui, _| print::scale(ui, l, &mut setup),
                    )
                });
                group(
                    ui,
                    l.pick("Параметры листа", "Sheet Options"),
                    |ui| {
                        self.menu_tile(ui, Icon::Print, l.pick("Печать", "Print"), |ui, _| {
                            print::flags(ui, l, &mut setup)
                        })
                    },
                );
                if setup != layout.print {
                    self.output
                        .push(Command::from(CellAction::Print(Box::new(setup))).into());
                }
            }
            _ => {}
        }
    }
}
