use super::Section;
use super::{
    Tools,
    controls::{field, group, state_tile},
};
use crate::inspector::{
    cells::print,
    slides::{gallery, motion, page},
    text::section,
};
use crate::request::Request;
use egui::Ui;
use ro_documents::OpenDocument;
use ro_shell::{
    Action, Command,
    actions::{self, CellAction, SlideAction},
};
use ro_view_kit::Icon;

const QUICK_PRESETS: [(&str, Icon); 8] = [
    ("appear", Icon::Star),
    ("fade", Icon::Fill),
    ("fly_in", Icon::ArrowUp),
    ("float_in", Icon::Forward),
    ("wipe", Icon::Frame),
    ("zoom", Icon::Search),
    ("pulse", Icon::Cycle),
    ("disappear", Icon::Hidden),
];

impl Tools<'_> {
    pub(super) fn settings_band(&mut self, ui: &mut Ui, tab: Section, motion_pane_open: bool) {
        let l = self.language;
        match self.document {
            OpenDocument::Slides(own) => {
                let deck = own.session.model();
                let selection = own.session.selection();
                let Ok(slide) = deck.slide(selection.slide) else {
                    return;
                };
                let editable = self.document.read_only().is_none();
                let is_slide = !slide.id.is_page();
                let plays = is_slide
                    && (!slide.effects.is_empty()
                        || slide.transition.as_ref().is_some_and(|t| t.kind.is_some()));
                match tab {
                    Section::Design => {
                        let theme = deck.theme(slide);
                        group(ui, l.pick("Оформление", "Design"), |ui| {
                            let button = super::controls::tile(
                                ui,
                                Icon::Paint,
                                l.pick("Шаблоны ▾", "Templates ▾"),
                                editable,
                            );
                            gallery::show(ui, &button, l, &theme, self.output);
                        });
                        group(ui, l.pick("Темы", "Themes"), |ui| {
                            ui.add_enabled_ui(editable, |ui| {
                                gallery::strip(ui, l, &theme, self.output)
                            });
                        });
                        group(ui, l.pick("Настройка", "Customize"), |ui| {
                            self.menu_tile(
                                ui,
                                Icon::Paint,
                                l.pick("Темы и фон", "Themes and Background"),
                                |ui, t| {
                                    page::show(ui, l, deck, slide, &deck.theme(slide), t.output)
                                },
                            );
                            self.tile(
                                ui,
                                Icon::Frame,
                                Command::EditMaster,
                                "Образец слайдов",
                                "Slide Master",
                            );
                        });
                    }
                    Section::Transitions => {
                        group(ui, l.pick("Просмотр", "Preview"), |ui| {
                            let label = l.pick("Просмотр", "Preview");
                            if state_tile(ui, Icon::Play, label, plays, None)
                                .on_hover_text(label)
                                .clicked()
                            {
                                self.output.push(Request::PlaySlide(slide.id));
                            }
                        });
                        group(
                            ui,
                            l.pick("Переход к этому слайду", "Transition to This Slide"),
                            |ui| {
                                use ro_slides::TransitionKind as T;
                                let current_kind = slide.transition.as_ref().and_then(|t| t.kind);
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
                                    let mut transition =
                                        slide.transition.clone().unwrap_or_default();
                                    transition.kind = kind;
                                    let keep = kind.is_some()
                                        || transition.after.is_some()
                                        || !transition.on_click;
                                    let action = Action::from(SlideAction::Transition(
                                        keep.then_some(transition),
                                        false,
                                    ));
                                    let enabled =
                                        editable && actions::is_available(self.document, &action);
                                    let is_active = match (kind, current_kind) {
                                        (None, None) => true,
                                        (Some(a), Some(b)) => a.title().0 == b.title().0,
                                        _ => false,
                                    };
                                    let label = l.pick(ru, en);
                                    if state_tile(
                                        ui,
                                        icon,
                                        label,
                                        enabled,
                                        enabled.then_some(is_active),
                                    )
                                    .on_hover_text(label)
                                    .clicked()
                                    {
                                        self.output.push(action.into());
                                    }
                                }
                                self.menu_tile(
                                    ui,
                                    Icon::Layers,
                                    l.pick("Параметры эффектов", "Effect Options"),
                                    |ui, t| motion::transition(ui, l, slide, t.output),
                                );
                            },
                        );
                    }
                    _ => {
                        group(ui, l.pick("Просмотр", "Preview"), |ui| {
                            let label = l.pick("Просмотр", "Preview");
                            if state_tile(ui, Icon::Play, label, plays, None)
                                .on_hover_text(label)
                                .clicked()
                            {
                                self.output.push(Request::PlaySlide(slide.id));
                            }
                        });
                        let shapes = selection.all();
                        let can_animate = editable && is_slide && !shapes.is_empty();
                        let disabled_hint = l.pick(
                            "Сначала выберите фигуру на слайде",
                            "Select a shape on the slide first",
                        );
                        group(ui, l.pick("Анимация", "Animation"), |ui| {
                            for (code, icon) in QUICK_PRESETS {
                                let Some(preset) = ro_slides::Preset::by_code(code) else {
                                    continue;
                                };
                                let is_active = shapes.len() == 1
                                    && slide.effects.iter().any(|e| {
                                        e.shape == shapes[0]
                                            && e.class == preset.class
                                            && e.preset == preset.id
                                    });
                                let label = preset.name.get(l);
                                let response = state_tile(
                                    ui,
                                    icon,
                                    label,
                                    can_animate,
                                    can_animate.then_some(is_active),
                                )
                                .on_hover_text(label)
                                .on_disabled_hover_text(disabled_hint);
                                if response.clicked() {
                                    self.output.push(
                                        Action::from(SlideAction::AddEffect(preset, false)).into(),
                                    );
                                }
                            }
                        });
                        group(
                            ui,
                            l.pick("Расширенная анимация", "Advanced Animation"),
                            |ui| {
                                self.menu_tile(
                                    ui,
                                    Icon::Star,
                                    l.pick("Добавить анимацию", "Add Animation"),
                                    |ui, t| motion::show(ui, l, slide, selection, t.output),
                                );
                                let pane_label = l.pick("Область анимации", "Animation Pane");
                                if state_tile(
                                    ui,
                                    Icon::Inspector,
                                    pane_label,
                                    is_slide,
                                    is_slide.then_some(motion_pane_open),
                                )
                                .on_hover_text(pane_label)
                                .clicked()
                                {
                                    self.output.push(Request::OpenMotion);
                                }
                            },
                        );
                    }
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
                    field(ui, |ui| self.style(ui));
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
                        .push(Request::Commit(CellAction::Print(Box::new(setup)).into()));
                }
            }
            _ => {}
        }
    }
}
