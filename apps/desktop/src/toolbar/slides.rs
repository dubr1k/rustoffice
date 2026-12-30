//! Кнопки презентации.

use std::sync::Arc;

use egui::{Align2, Popup, Sense, Ui, vec2};
use ro_shell::actions::{self, SlideAction};
use ro_shell::{Action, Command};
use ro_slides::shapes::{Color, Fill, Slot, Theme};
use ro_slides::{Anchor, EMU_PER_POINT, Edge, HolderKind, LayoutId, Order, SlidesSession};

use ro_view_kit::{Icon, icon_button, illustrated, rgb, shape_gallery, toggle_button};

use super::Tools;
use crate::{bar, swatches};

/// Наибольшая таблица, которую предлагает сетка.
const GRID: (usize, usize) = (8, 10);
/// Толщина линии в пунктах.
pub const WIDTHS: [f64; 8] = [0.5, 0.75, 1.0, 1.5, 2.25, 3.0, 4.5, 6.0];

impl Tools<'_> {
    pub(super) fn slides(
        &mut self,
        ui: &mut Ui,
        session: &SlidesSession,
        fonts: &Arc<[String]>,
        is_sorting: bool,
    ) {
        let deck = session.model();
        let theme = match deck.slide(session.selection().slide) {
            Ok(slide) => deck.theme(slide).into_owned(),
            Err(_) => Theme::default(),
        };
        self.button(ui, Icon::Play, Command::StartShowHere);
        self.button(ui, Icon::Presenter, Command::StartPresenter);
        let title = bar::hint(&Command::SortSlides, self.language, self.is_mac);
        if toggle_button(ui, Icon::Sorter, &title, is_sorting).clicked() {
            self.output.push(Command::SortSlides.into());
        }
        let is_page = session.selection().slide.is_page();
        let title = bar::hint(&Command::EditMaster, self.language, self.is_mac);
        if toggle_button(ui, Icon::Frame, &title, is_page).clicked() {
            self.output.push(Command::EditMaster.into());
        }
        if is_page {
            self.button(ui, Icon::Plus, SlideAction::AddLayout.into());
            self.holders(ui);
        } else {
            self.button(ui, Icon::Plus, SlideAction::Add(None).into());
            self.layouts(ui, session);
        }
        ui.separator();
        let gallery = icon_button(
            ui,
            Icon::Paint,
            self.language.pick("Оформление слайдов", "Slide design"),
            self.document.read_only().is_none(),
        );
        crate::inspector::slides::gallery::show(ui, &gallery, self.language, &theme, self.output);
        self.button(ui, Icon::Text, SlideAction::TextBox.into());
        self.shapes(ui);
        self.button(ui, Icon::Image, Command::InsertImage);
        self.button(ui, Icon::Film, Command::InsertRecording);
        self.table(ui, |rows, columns| SlideAction::Table(rows, columns).into());
        self.charts(ui);
        ui.separator();
        self.font(ui, fonts, |name| SlideAction::Font(name).into());
        self.size(ui);
        self.letters(ui, true, false);
        self.themed(ui, &theme, Paint::Text);
        self.alignment(ui, false);
        self.lists(ui);
        ui.separator();
        self.themed(ui, &theme, Paint::Fill);
        self.themed(ui, &theme, Paint::Line);
        self.arrange(ui);
        let anim_title = self.language.pick("Анимация", "Animation");
        if icon_button(ui, Icon::Star, anim_title, !is_page).clicked() {
            self.output.push(crate::request::Request::OpenMotion);
        }
    }

    pub(super) fn slide_paints(&mut self, ui: &mut Ui, text: bool) {
        let ro_documents::OpenDocument::Slides(own) = self.document else {
            return;
        };
        let deck = own.session.model();
        let Ok(slide) = deck.slide(own.session.selection().slide) else {
            return;
        };
        let theme = deck.theme(slide);
        if text {
            self.themed(ui, &theme, Paint::Text);
        } else {
            self.themed(ui, &theme, Paint::Fill);
            self.themed(ui, &theme, Paint::Line);
        }
    }

    fn can(&self, action: SlideAction) -> bool {
        actions::is_available(self.document, &action.into())
    }

    fn do_it(&mut self, action: SlideAction) {
        self.output.push(Action::from(action).into());
    }

    /// Макеты для нового слайда.
    pub(super) fn layouts(&mut self, ui: &mut Ui, session: &SlidesSession) {
        let language = self.language;
        let title = language.pick("Новый слайд с макетом", "New slide with a layout");
        let enabled = self.can(SlideAction::Add(None));
        let button = icon_button(ui, Icon::ChevronDown, title, enabled);
        Popup::menu(&button).show(|ui| {
            for (at, layout) in session.model().layouts.iter().enumerate() {
                if ui.button(&layout.name).clicked() {
                    self.do_it(SlideAction::Add(Some(LayoutId(at as u32))));
                }
            }
        });
    }

    /// Заполнители для макета.
    pub(super) fn holders(&mut self, ui: &mut Ui) {
        let title = self.language.pick("Новый заполнитель", "New placeholder");
        let known = HolderKind::ALL.into_iter();
        let known: Vec<HolderKind> = known
            .filter(|kind| self.can(SlideAction::Holder(*kind)))
            .collect();
        let button = icon_button(ui, Icon::ChevronDown, title, !known.is_empty());
        Popup::menu(&button).show(|ui| {
            for kind in known {
                if ui.button(kind.label().get(self.language)).clicked() {
                    self.do_it(SlideAction::Holder(kind));
                    ui.close();
                }
            }
        });
    }

    pub(super) fn shapes(&mut self, ui: &mut Ui) {
        let language = self.language;
        let title = language.pick("Вставить фигуру", "Insert a shape");
        let enabled = self.can(SlideAction::Shape("rect"));
        let button = if self.ribbon {
            super::ribbon::controls::tile(
                ui,
                Icon::Shapes,
                self.language.pick("Фигуры ▾", "Shapes ▾"),
                enabled,
            )
        } else {
            icon_button(ui, Icon::Shapes, title, enabled)
        };
        Popup::menu(&button).show(|ui| {
            egui::ScrollArea::vertical()
                .max_height(360.0)
                .min_scrolled_height(360.0)
                .show(ui, |ui| {
                    if ui
                        .add(illustrated(Icon::Arrow, language.pick("Стрелка", "Arrow")))
                        .clicked()
                    {
                        self.do_it(SlideAction::Arrow);
                        ui.close();
                    }
                    if let Some(action) = super::figures::diagrams(ui, language) {
                        let action = Command::Edit(Action::Figure(action));
                        self.output.push(action.into());
                        ui.close();
                    }
                    if let Some(name) = shape_gallery(ui, language, None, true) {
                        self.do_it(SlideAction::Shape(name));
                        ui.close();
                    }
                });
        });
    }

    /// Размер таблицы показывают указателем на сетке.
    pub(super) fn table(&mut self, ui: &mut Ui, action: fn(usize, usize) -> Action) {
        let language = self.language;
        let title = language.pick("Вставить таблицу", "Insert a table");
        let enabled = actions::is_available(self.document, &action(1, 1));
        let button = if self.ribbon {
            super::ribbon::controls::tile(
                ui,
                Icon::Table,
                language.pick("Таблица ▾", "Table ▾"),
                enabled,
            )
        } else {
            icon_button(ui, Icon::Table, title, enabled)
        };
        crate::popover::show(ui, &button, None, |ui| {
            ui.strong(title);
            ui.add_space(4.0);
            let side = 18.0;
            let (rows, columns) = GRID;
            let size = vec2(columns as f32, rows as f32) * side;
            let (rect, response) = ui.allocate_exact_size(size, Sense::click());
            let point = response.hover_pos().or(response.interact_pointer_pos());
            let chosen = point.map(|point| {
                let cell = (point - rect.min) / side;
                let at = |value: f32, count: usize| (value.max(0.0) as usize).min(count - 1) + 1;
                (at(cell.y, rows), at(cell.x, columns))
            });
            let visuals = ui.visuals();
            let (line, fill) = (
                egui::Stroke::new(1.0, visuals.weak_text_color()),
                visuals.selection.bg_fill,
            );
            for row in 0..rows {
                for column in 0..columns {
                    let corner = rect.min + vec2(column as f32, row as f32) * side;
                    let cell = egui::Rect::from_min_size(corner, vec2(side, side)).shrink(1.5);
                    let is_on = chosen.is_some_and(|(down, along)| row < down && column < along);
                    if is_on {
                        ui.painter().rect_filled(cell, 2.0, fill);
                    }
                    ui.painter()
                        .rect_stroke(cell, 2.0, line, egui::StrokeKind::Inside);
                }
            }
            let key = button.id.with("table size");
            let mut size = ui
                .data(|d| d.get_temp::<(usize, usize)>(key))
                .unwrap_or((3, 3));
            let (rows, columns) = chosen.unwrap_or(size);
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::accesskit::Role::Button, true, title)
            });
            ui.label(format!("{rows} × {columns}"));
            ui.separator();
            egui::Grid::new(key).show(ui, |ui| {
                for (value, label, max) in [
                    (&mut size.0, language.pick("Строки", "Rows"), 500),
                    (&mut size.1, language.pick("Столбцы", "Columns"), 63),
                ] {
                    let label = ui.label(label);
                    ui.add_sized([68., 28.], egui::DragValue::new(value).range(1..=max))
                        .labelled_by(label.id);
                    ui.end_row();
                }
            });
            ui.data_mut(|d| d.insert_temp(key, size));
            let insert = ui
                .add_sized(
                    [180., 30.],
                    egui::Button::new(language.pick("Вставить", "Insert"))
                        .fill(ui.visuals().selection.bg_fill),
                )
                .clicked();
            let is_keyed =
                response.has_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            if response.clicked() || is_keyed || insert {
                let (rows, columns) = if insert { size } else { (rows, columns) };
                self.output.push(action(rows, columns).into());
                ui.close();
            }
        });
    }

    fn themed(&mut self, ui: &mut Ui, theme: &Theme, paint: Paint) {
        let language = self.language;
        let probe = Color::theme(Slot::Text1);
        let (icon, title, action) = match paint {
            Paint::Text => (
                Icon::Letter,
                language.pick("Цвет текста", "Text color"),
                SlideAction::TextColor(probe),
            ),
            Paint::Fill => (
                Icon::Paint,
                language.pick("Заливка", "Fill color"),
                SlideAction::Fill(Fill::None),
            ),
            Paint::Line => (
                Icon::Pen,
                language.pick("Контур", "Outline"),
                SlideAction::Line(Fill::None),
            ),
        };
        let enabled = self.can(action);
        let button = icon_button(ui, icon, title, enabled);
        if let (Paint::Text, Some(color), true) = (paint, self.state.color, enabled) {
            let mark = button.rect.shrink2(vec2(6.0, 4.0));
            let line = Align2::CENTER_BOTTOM.align_size_within_rect(vec2(mark.width(), 2.0), mark);
            ui.painter().rect_filled(line, 1.0, rgb(color));
        }
        Popup::menu(&button).show(|ui| {
            if let Some(color) = swatches::themed(ui, language, theme) {
                self.do_it(match paint {
                    Paint::Text => SlideAction::TextColor(color),
                    Paint::Fill => SlideAction::Fill(Fill::Solid(color)),
                    Paint::Line => SlideAction::Line(Fill::Solid(color)),
                });
                ui.close();
            }
            let none = match paint {
                Paint::Text => return,
                Paint::Fill => (
                    language.pick("Без заливки", "No fill"),
                    SlideAction::Fill(Fill::None),
                ),
                Paint::Line => (
                    language.pick("Без контура", "No outline"),
                    SlideAction::Line(Fill::None),
                ),
            };
            if ui.button(none.0).clicked() {
                self.do_it(none.1);
            }
            if paint == Paint::Line {
                ui.menu_button(language.pick("Толщина", "Weight"), |ui| {
                    for width in WIDTHS {
                        let unit = language.pick("пт", "pt");
                        let text = format!("{} {unit}", super::fraction(width, language));
                        if ui.button(text).clicked() {
                            let width = (width * EMU_PER_POINT as f64) as i64;
                            self.do_it(SlideAction::LineWidth(width));
                        }
                    }
                });
            }
        });
    }

    /// Слои, выравнивание и группы.
    pub(super) fn arrange(&mut self, ui: &mut Ui) {
        let language = self.language;
        let title = language.pick("Расположение", "Arrange");
        let enabled = self.can(SlideAction::Align(Edge::Left));
        let button = icon_button(ui, Icon::Layers, title, enabled);
        Popup::menu(&button).show(|ui| {
            for group in arrangement() {
                let mut shown = false;
                for action in group {
                    let command = Command::from(action);
                    if command.is_available(Some(self.document)) {
                        bar::item(ui, language, &command, false, self.output);
                        shown = true;
                    }
                }
                if shown {
                    ui.separator();
                }
            }
            ui.menu_button(
                language.pick("Текст в фигуре", "Text in shape"),
                |ui| {
                    for (anchor, icon, name) in anchors(language) {
                        if ui.add(illustrated(icon, name)).clicked() {
                            self.do_it(SlideAction::Anchor(anchor));
                        }
                    }
                },
            );
        });
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Paint {
    Text,
    Fill,
    Line,
}

/// Положение текста по высоте.
pub fn anchors(language: ro_i18n::Language) -> [(Anchor, Icon, &'static str); 3] {
    crate::buttons::vertical(language, [Anchor::Top, Anchor::Middle, Anchor::Bottom])
}

/// Команды расположения группами для меню.
pub fn arrangement() -> [Vec<SlideAction>; 4] {
    [
        vec![
            SlideAction::Order(Order::Front),
            SlideAction::Order(Order::Forward),
            SlideAction::Order(Order::Backward),
            SlideAction::Order(Order::Back),
        ],
        vec![
            SlideAction::Align(Edge::Left),
            SlideAction::Align(Edge::Center),
            SlideAction::Align(Edge::Right),
            SlideAction::Align(Edge::Top),
            SlideAction::Align(Edge::Middle),
            SlideAction::Align(Edge::Bottom),
        ],
        vec![
            SlideAction::Distribute(true),
            SlideAction::Distribute(false),
        ],
        vec![SlideAction::Group, SlideAction::Ungroup],
    ]
}
