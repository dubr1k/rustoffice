//! Состав вкладок зависит от редактора. Команды проходят обычную проверку доступности.
use super::{
    Section, Tools,
    controls::{group, mode_tile, state_tile},
};
use egui::Ui;
use ro_documents::DocumentKind as K;
use ro_shell::{Action, Command, Panel, Window, actions::CellAction};
use ro_view_kit::Icon;
use ro_writer::{FieldEdit, NoteKind};

pub(super) fn tabs(kind: K) -> &'static [Section] {
    use Section::*;
    match kind {
        K::Writer => &[
            File, Home, Insert, Design, Layout, References, Mail, Review, View,
        ],
        K::Sheets => &[File, Home, Insert, Layout, Formulas, Data, Review, View],
        K::Slides => &[
            File,
            Home,
            Insert,
            Design,
            Transitions,
            Animation,
            Show,
            Review,
            View,
        ],
        K::Pdf => &[File, Home, Insert, Pages, Review, View],
        K::Latex | K::Markdown => &[File, Home, Insert, Review, View],
    }
}

impl Tools<'_> {
    pub(super) fn section(
        &mut self,
        ui: &mut Ui,
        tab: Section,
        window: &Window,
        motion_pane_open: bool,
    ) {
        use Command::*;
        let l = self.language;
        let kind = self.document.kind();
        match tab {
            Section::File => {
                group(ui, l.pick("Файл", "File"), |ui| {
                    self.tile(ui, Icon::Open, Open, "Открыть", "Open");
                    self.tile(ui, Icon::Save, Save, "Сохранить", "Save");
                    self.tile(ui, Icon::Rewrite, SaveAs, "Сохранить как", "Save As");
                    self.tile(ui, Icon::Print, Print, "Печать", "Print");
                });
                group(ui, l.pick("Сведения", "Info"), |ui| {
                    self.tile(ui, Icon::Page, Properties, "Свойства", "Properties");
                    self.tile(
                        ui,
                        Icon::History,
                        Versions,
                        "История версий",
                        "Version History",
                    );
                    self.tile(ui, Icon::Close, Close, "Закрыть", "Close");
                });
            }
            Section::Insert => self.insert_band(ui),
            Section::References => {
                group(
                    ui,
                    l.pick("Оглавление", "Table of Contents"),
                    |ui| {
                        self.tile(
                            ui,
                            Icon::Outline,
                            Edit(Action::Fields(FieldEdit::Contents(3))),
                            "Оглавление",
                            "Table of Contents",
                        );
                        self.tile(
                            ui,
                            Icon::Redo,
                            Edit(Action::Fields(FieldEdit::Refresh)),
                            "Обновить поля",
                            "Update Fields",
                        );
                    },
                );
                group(ui, l.pick("Сноски", "Footnotes"), |ui| {
                    self.tile(
                        ui,
                        Icon::Note,
                        EditNote(Some(NoteKind::Footnote)),
                        "Вставить сноску",
                        "Insert Footnote",
                    );
                    self.tile(
                        ui,
                        Icon::Page,
                        EditNote(Some(NoteKind::Endnote)),
                        "Вставить концевую сноску",
                        "Insert Endnote",
                    );
                    self.button(ui, Icon::Rewrite, EditNote(None));
                    self.button(
                        ui,
                        Icon::Close,
                        Edit(Action::Note(ro_writer::NoteEdit::Remove)),
                    );
                });
                group(
                    ui,
                    l.pick("Ссылки и списки литературы", "Citations & Bibliography"),
                    |ui| {
                        self.tile(
                            ui,
                            Icon::Link,
                            EditSources,
                            "Вставить ссылку",
                            "Insert Citation",
                        );
                        self.tile(
                            ui,
                            Icon::Text,
                            Edit(Action::Fields(FieldEdit::Bibliography)),
                            "Список литературы",
                            "Bibliography",
                        );
                    },
                );
                group(ui, l.pick("Названия", "Captions"), |ui| {
                    self.fields(ui);
                    self.tile(
                        ui,
                        Icon::Field,
                        EditReference,
                        "Перекрестная ссылка",
                        "Cross-reference",
                    );
                });
                group(
                    ui,
                    l.pick("Предметный указатель", "Index"),
                    |ui| {
                        self.tile(ui, Icon::Mark, EditIndex, "Пометить элемент", "Mark Entry");
                    },
                );
            }
            Section::Mail => group(
                ui,
                l.pick("Начало слияния", "Start Mail Merge"),
                |ui| {
                    self.tile(
                        ui,
                        Icon::Send,
                        EditMailing,
                        "Начать слияние",
                        "Start Mail Merge",
                    );
                },
            ),
            Section::Formulas => group(ui, l.pick("Вычисление", "Calculation"), |ui| {
                self.tile(
                    ui,
                    Icon::Function,
                    Edit(Action::Recalculate),
                    "Вычислить",
                    "Calculate Now",
                );
            }),
            Section::Data => {
                group(
                    ui,
                    l.pick("Получение и преобразование данных", "Get & Transform Data"),
                    |ui| {
                        self.tile(ui, Icon::Table, ExternalData, "Получить данные", "Get Data");
                        self.tile(ui, Icon::Table, PowerQuery, "Запросы", "Queries");
                        self.tile(ui, Icon::Table, DataModel, "Модель данных", "Data Model");
                    },
                );
                group(
                    ui,
                    l.pick("Запросы и подключения", "Queries & Connections"),
                    |ui| {
                        self.tile(
                            ui,
                            Icon::Redo,
                            CellAction::RefreshPivots.into(),
                            "Обновить сводные таблицы",
                            "Refresh PivotTables",
                        );
                    },
                );
                group(
                    ui,
                    l.pick("Сортировка и фильтр", "Sort & Filter"),
                    |ui| {
                        self.tile(
                            ui,
                            Icon::SortAscending,
                            Edit(Action::Sort { descending: false }),
                            "По возрастанию",
                            "Sort Ascending",
                        );
                        self.tile(
                            ui,
                            Icon::SortDescending,
                            Edit(Action::Sort { descending: true }),
                            "По убыванию",
                            "Sort Descending",
                        );
                        self.tile(ui, Icon::Filter, FilterRule, "Фильтр", "Filter");
                        self.tile(
                            ui,
                            Icon::Close,
                            Edit(Action::ClearFilter),
                            "Очистить",
                            "Clear",
                        );
                    },
                );
                group(ui, l.pick("Прогноз", "Forecast"), |ui| {
                    self.tile(
                        ui,
                        Icon::Chart,
                        WhatIf,
                        "Анализ «что если»",
                        "What-If Analysis",
                    );
                });
            }
            Section::Show => {
                group(
                    ui,
                    l.pick("Начать показ слайдов", "Start Slide Show"),
                    |ui| {
                        self.tile(ui, Icon::Play, StartShow, "С начала", "From Beginning");
                        self.tile(
                            ui,
                            Icon::Slide,
                            StartShowHere,
                            "С текущего слайда",
                            "From Current Slide",
                        );
                        self.tile(
                            ui,
                            Icon::Presenter,
                            StartPresenter,
                            "Режим докладчика",
                            "Presenter View",
                        );
                    },
                );
                group(ui, l.pick("Настройка", "Set Up"), |ui| {
                    self.tile(
                        ui,
                        Icon::Inspector,
                        SetUpShow,
                        "Настройка показа слайдов",
                        "Set Up Slide Show",
                    );
                    self.tile(
                        ui,
                        Icon::Hidden,
                        Edit(Action::ToggleHidden),
                        "Скрыть слайд",
                        "Hide Slide",
                    );
                    self.tile(
                        ui,
                        Icon::Play,
                        Rehearse,
                        "Настройка времени",
                        "Rehearse Timings",
                    );
                    self.tile(ui, Icon::Film, RecordShow, "Запись", "Record");
                });
            }
            Section::Pages => group(ui, l.pick("Страницы", "Pages"), |ui| {
                self.tile(
                    ui,
                    Icon::Plus,
                    InsertPages,
                    "Вставить страницы",
                    "Insert Pages",
                );
                self.tile(
                    ui,
                    Icon::Page,
                    ExtractPages,
                    "Извлечь страницы",
                    "Extract Pages",
                );
                self.tile(ui, Icon::Layers, SplitPages, "Разделить", "Split");
                self.tile(
                    ui,
                    Icon::Sorter,
                    ro_shell::actions::PageAction::Reverse.into(),
                    "Обратный порядок",
                    "Reverse order",
                );
                self.tile(
                    ui,
                    Icon::Rewrite,
                    EditPage,
                    "Изменить страницу",
                    "Edit Page",
                );
            }),
            Section::Review => {
                group(ui, l.pick("Рецензирование", "Review"), |ui| {
                    if let ro_documents::OpenDocument::Writer(opened) = self.document {
                        let command = Edit(Action::ToggleTracking);
                        if state_tile(
                            ui,
                            Icon::Pen,
                            l.pick("Запись исправлений", "Track changes"),
                            command.is_available(Some(self.document)),
                            Some(opened.session.model().tracks_changes),
                        )
                        .on_hover_text(crate::bar::hint(&command, l, self.is_mac))
                        .clicked()
                        {
                            self.output.push(command.into());
                        }
                    }
                    if mode_tile(
                        ui,
                        Icon::Note,
                        l.pick("Панель правок", "Review toolbar"),
                        window.panels.review,
                    )
                    .clicked()
                    {
                        self.output.push(ReviewTools.into());
                    }
                    self.tile(ui, Icon::Rewrite, ReviewSettings, "Автор", "Author");
                });
                group(ui, l.pick("Правописание", "Proofing"), |ui| {
                    self.tile(ui, Icon::Check, Spelling, "Правописание", "Spelling");
                    if kind == K::Pdf {
                        self.tile(
                            ui,
                            Icon::Recognize,
                            Recognize,
                            "Распознать область",
                            "Recognize Region",
                        );
                        self.tile(
                            ui,
                            Icon::Text,
                            RecognizeAll,
                            "Распознать всё",
                            "Recognize All",
                        );
                        self.tile(
                            ui,
                            Icon::Frame,
                            Edit(Action::Annotate(ro_pdf::AnnotationKind::Redaction)),
                            "Отметить к удалению",
                            "Mark for redaction",
                        );
                        self.tile(ui, Icon::Hidden, Redact, "Удалить в копии", "Redact copy");
                    } else {
                        if kind == K::Writer {
                            self.tile(ui, Icon::ChartBars, WordCount, "Статистика", "Word Count");
                        }
                        self.tile(
                            ui,
                            Icon::Letter,
                            MarkMistakes,
                            "Подчёркивать ошибки",
                            "Mark Mistakes",
                        );
                    }
                });
                if matches!(kind, K::Writer | K::Sheets | K::Slides) {
                    group(ui, l.pick("Примечания", "Comments"), |ui| {
                        self.tile(
                            ui,
                            Icon::Note,
                            AddComment,
                            "Создать примечание",
                            "New Comment",
                        );
                    });
                }
                if kind == K::Writer {
                    group(ui, l.pick("Изменения", "Changes"), |ui| {
                        self.tile(
                            ui,
                            Icon::Check,
                            Edit(Action::ResolveRevision(true)),
                            "Принять",
                            "Accept",
                        );
                        self.tile(
                            ui,
                            Icon::Close,
                            Edit(Action::ResolveRevision(false)),
                            "Отклонить",
                            "Reject",
                        );
                        self.tile(
                            ui,
                            Icon::ChevronUp,
                            Edit(Action::NextRevision { back: true }),
                            "Назад",
                            "Previous",
                        );
                        self.tile(
                            ui,
                            Icon::ChevronDown,
                            Edit(Action::NextRevision { back: false }),
                            "Далее",
                            "Next",
                        );
                    });
                    group(ui, l.pick("Сравнение", "Compare"), |ui| {
                        self.tile(
                            ui,
                            Icon::Copy,
                            JoinFile(ro_documents::Joining::Compare),
                            "Сравнить",
                            "Compare",
                        );
                    });
                    group(ui, l.pick("Защита", "Protect"), |ui| {
                        self.tile(
                            ui,
                            Icon::Hidden,
                            EditProtection,
                            "Ограничить редактирование",
                            "Restrict Editing",
                        );
                    });
                }
                if kind == K::Sheets {
                    group(ui, l.pick("Защита", "Protect"), |ui| {
                        self.tile(
                            ui,
                            Icon::Hidden,
                            ProtectSheet,
                            "Защитить лист",
                            "Protect Sheet",
                        );
                    });
                }
                group(
                    ui,
                    l.pick("Совместная работа", "Collaboration"),
                    |ui| {
                        self.tile(
                            ui,
                            Icon::History,
                            Versions,
                            "История версий",
                            "Version History",
                        );
                        self.tile(ui, Icon::Send, Coedit, "Совместная работа", "Collaboration");
                    },
                );
            }
            Section::View => {
                if kind == K::Slides {
                    group(
                        ui,
                        l.pick("Режимы просмотра презентации", "Presentation Views"),
                        |ui| {
                            self.tile(
                                ui,
                                Icon::Sorter,
                                SortSlides,
                                "Сортировщик слайдов",
                                "Slide Sorter",
                            );
                            self.tile(
                                ui,
                                Icon::Frame,
                                EditMaster,
                                "Образец слайдов",
                                "Slide Master",
                            );
                        },
                    );
                }
                if kind == K::Latex {
                    group(ui, l.pick("Документ", "Document"), |ui| {
                        self.tile(ui, Icon::Page, ShowPages, "Страницы", "Pages");
                        self.tile(
                            ui,
                            Icon::Link,
                            FollowName,
                            "Перейти к определению",
                            "Go to Definition",
                        );
                    });
                }
                group(ui, l.pick("Показать", "Show"), |ui| {
                    if kind == K::Writer {
                        self.marks(ui, window.formatting_marks);
                    }
                    self.tile(
                        ui,
                        Icon::Outline,
                        Toggle(Panel::Outline),
                        "Область навигации",
                        "Navigation Pane",
                    );
                    self.tile(
                        ui,
                        Icon::Inspector,
                        Toggle(Panel::Inspector),
                        "Инспектор",
                        "Inspector",
                    );
                    self.tile(
                        ui,
                        Icon::Assistant,
                        Toggle(Panel::Assistant),
                        "Помощник",
                        "Assistant",
                    );
                    self.tile(ui, Icon::Frame, Focus, "Фокусировка", "Focus");
                });
                group(ui, l.pick("Масштаб", "Zoom"), |ui| {
                    self.tile(ui, Icon::Minus, ZoomOut, "Уменьшить", "Zoom Out");
                    self.tile(ui, Icon::Search, ZoomReset, "100 %", "100%");
                    self.tile(ui, Icon::Plus, ZoomIn, "Увеличить", "Zoom In");
                });
            }
            Section::Design | Section::Layout | Section::Transitions | Section::Animation => {
                self.settings_band(ui, tab, motion_pane_open)
            }
            Section::Home | Section::Object(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn editor_tabs_follow_workflows() {
        for kind in K::ALL {
            let sections = tabs(kind);
            assert!(sections.starts_with(&[Section::File, Section::Home, Section::Insert]));
            assert!(sections.ends_with(&[Section::Review, Section::View]));
            for (i, s) in sections.iter().enumerate() {
                assert!(!sections[..i].contains(s));
            }
            assert_eq!(sections.contains(&Section::Data), kind == K::Sheets);
            assert_eq!(sections.contains(&Section::Mail), kind == K::Writer);
            assert_eq!(sections.contains(&Section::Show), kind == K::Slides);
        }
    }
}
