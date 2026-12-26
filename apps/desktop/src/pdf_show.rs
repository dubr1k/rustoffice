//! Показ PDF с текущего листа. Параметры принадлежат только окну.
use crate::{app::App, views::View};
use egui::{
    CentralPanel, Context, Event, Key, MouseWheelSource, MouseWheelUnit, TouchPhase, Ui, Vec2,
    ViewportCommand,
};
use ro_documents::OpenDocument;
use ro_i18n::tr;
use ro_shell::TabId;
use ro_view_kit::{Icon, illustrated};

pub(crate) struct Reading {
    tab: TabId,
    page: usize,
    spread: bool,
    cover: bool,
    swipe: Swipe,
    full: bool,
    was_full: bool,
}

/// Один жест меняет ровно один лист или разворот, независимо от инерции.
#[derive(Default)]
struct Swipe {
    delta: Vec2,
    turned: bool,
    last: f64,
}

impl Swipe {
    fn turn(&mut self, ctx: &Context) -> Option<bool> {
        ctx.input(|input| {
            let mut turn = None;
            for event in &input.events {
                let Event::MouseWheel {
                    unit,
                    source,
                    phase,
                    delta,
                    modifiers,
                } = *event
                else {
                    continue;
                };
                if source == MouseWheelSource::Momentum {
                    continue;
                }
                if phase == TouchPhase::Start
                    || (source == MouseWheelSource::Unknown && input.time - self.last > 0.25)
                {
                    *self = Self::default();
                }
                self.last = input.time;
                if matches!(phase, TouchPhase::Cancel | TouchPhase::End) {
                    *self = Self::default();
                    continue;
                }
                if modifiers.command || modifiers.ctrl || modifiers.mac_cmd {
                    self.turned = true;
                    continue;
                }
                let continuous = unit == MouseWheelUnit::Point && source != MouseWheelSource::Wheel;
                if continuous && self.turned {
                    continue;
                }
                self.delta += delta;
                let Vec2 { x, y } = self.delta;
                let distance = if x.abs() > y.abs() { x } else { y };
                if distance != 0. && (!continuous || distance.abs() >= 40.) {
                    self.turned = continuous;
                    self.delta = Vec2::ZERO;
                    turn = Some(distance < 0.);
                }
            }
            turn
        })
    }
}

impl Reading {
    /// При отдельной обложке пары начинаются со второго листа.
    fn pages(&self, count: usize) -> std::ops::Range<usize> {
        if !self.spread || self.cover && self.page == 0 {
            return self.page..self.page + 1;
        }
        let offset = usize::from(self.cover);
        let first = offset + (self.page - offset) / 2 * 2;
        first..(first + 2).min(count)
    }
}

impl App {
    pub(crate) fn is_presenting(&self) -> bool {
        self.present.is_some() || self.pdf_show.is_some()
    }

    pub(crate) fn read_pdf(&mut self, ctx: &Context, spread: bool) {
        self.start_reading(ctx, spread, !spread);
    }

    pub(crate) fn read_pdf_window(&mut self, ctx: &Context) {
        self.start_reading(ctx, false, false);
    }

    fn start_reading(&mut self, ctx: &Context, spread: bool, fullscreen: bool) {
        let Some(tab) = self.window.active() else {
            return;
        };
        let OpenDocument::Pdf(opened) = &tab.document else {
            return;
        };
        if opened.session.model().pages.is_empty() || self.is_presenting() {
            return;
        }
        let was_full = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
        let full = fullscreen || was_full;
        let page = opened.session.selection().page;
        let id = tab.id();
        if !self.settle(id) {
            return;
        }
        self.pdf_show = Some(Reading {
            tab: id,
            page,
            spread,
            cover: false,
            swipe: Swipe::default(),
            full,
            was_full,
        });
        if full && !was_full {
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(true));
        }
        ctx.request_repaint();
    }

    pub(crate) fn show_pdf(&mut self, ui: &mut Ui) {
        let Some(mut reader) = self.pdf_show.take() else {
            return;
        };
        let ctx = ui.ctx().clone();
        let same = self.window.active_id() == Some(reader.tab) && !self.is_asking();
        if same
            && let Some(View::Pdf(view, source)) = self.views.get_mut(&reader.tab)
            && let Some(tab) = self.window.tab_mut(reader.tab)
            && let OpenDocument::Pdf(opened) = &mut tab.document
            && let count @ 1.. = opened.session.model().pages.len()
        {
            let kit = &self.shared.kit;
            let l = kit.language;
            reader.page = reader.page.min(count - 1);
            let mut leave = ctx.input(|i| i.key_pressed(Key::Escape));
            let key = |k| ctx.input(|i| i.key_pressed(k));
            let mut forward = key(Key::PageDown)
                || key(Key::ArrowRight)
                || key(Key::ArrowDown)
                || key(Key::Space);
            let mut back =
                key(Key::PageUp) || key(Key::ArrowLeft) || key(Key::ArrowUp) || key(Key::Backspace);
            if key(Key::Home) {
                reader.page = 0;
            }
            if key(Key::End) {
                reader.page = count - 1;
            }
            if key(Key::D) {
                reader.spread = !reader.spread;
            }
            if reader.spread && key(Key::C) && ctx.input(|i| i.modifiers.is_none()) {
                reader.cover = !reader.cover;
            }
            if let Some(next) = reader.swipe.turn(&ctx) {
                forward |= next;
                back |= !next;
            }
            let mut fullscreen = key(Key::F);
            let step = if reader.spread { 2 } else { 1 };
            let std::ops::Range { start: first, end } = reader.pages(count);
            let start = first + 1;
            let position = if start == end {
                tr!(l, "Страница {start} из {count}", "Page {start} of {count}")
            } else {
                tr!(
                    l,
                    "Страницы {start}–{end} из {count}",
                    "Pages {start}–{end} of {count}"
                )
            };
            // Во время показа элементы управления не закрывают страницу.
            let controls = !reader.full
                || ctx.input(|i| {
                    i.pointer
                        .hover_pos()
                        .is_some_and(|p| p.y < i.content_rect().top() + 52.)
                        || i.key_pressed(Key::Tab)
                })
                || ctx.memory(|m| m.focused().is_some());
            CentralPanel::no_frame().show(ui, |ui| {
                if controls {
                    ui.horizontal_wrapped(|ui| {
                        back |= ui
                            .add_enabled(
                                first > 0,
                                illustrated(Icon::ArrowLeft, l.pick("Назад", "Previous")),
                            )
                            .clicked();
                        ui.label(&position);
                        forward |= ui
                            .add_enabled(
                                end < count,
                                illustrated(Icon::Arrow, l.pick("Дальше", "Next")),
                            )
                            .clicked();
                        if ui
                            .add(
                                illustrated(Icon::SplitView, l.pick("Две страницы", "Two pages"))
                                    .selected(reader.spread),
                            )
                            .on_hover_text("D")
                            .clicked()
                        {
                            reader.spread = !reader.spread;
                        }
                        if reader.spread
                            && ui
                                .add(
                                    illustrated(
                                        Icon::Page,
                                        l.pick("Обложка отдельно", "Separate cover"),
                                    )
                                    .selected(reader.cover),
                                )
                                .on_hover_text("C")
                                .clicked()
                        {
                            reader.cover = !reader.cover;
                        }
                        ui.toggle_value(&mut view.night_mode, l.pick("Ночной режим", "Night mode"));
                        fullscreen |= ui
                            .add(illustrated(
                                Icon::Frame,
                                if reader.full {
                                    l.pick("В окне", "Windowed")
                                } else {
                                    l.pick("Во весь экран", "Full screen")
                                },
                            ))
                            .on_hover_text("F")
                            .clicked();
                        leave |= ui
                            .add(illustrated(
                                Icon::Stop,
                                l.pick("Завершить показ", "End show"),
                            ))
                            .on_hover_text("Esc")
                            .clicked();
                    });
                }
                let response = view.show_fitted(ui, kit, &opened.session, source, first..end);
                response.widget_info(|| {
                    let mut label = position.clone();
                    for sheet in &opened.session.model().pages[first..end] {
                        label.push(' ');
                        label.extend(sheet.plain_text().chars().take(2000));
                    }
                    egui::WidgetInfo::labeled(egui::accesskit::Role::Document, true, label)
                });
                forward |= response.clicked();
                back |= response.secondary_clicked();
            });
            if forward && end < count {
                reader.page = end;
            }
            if back {
                reader.page = first.saturating_sub(step);
            }
            if forward || back {
                ctx.request_repaint();
            }
            if leave && opened.session.selection().page != reader.page {
                opened.session.select(ro_pdf::Selection {
                    page: reader.page,
                    ..Default::default()
                });
            }
            self.remember_pdf_view(Some(reader.page));
            if !leave {
                if fullscreen {
                    reader.full = !reader.full;
                    ctx.send_viewport_cmd(ViewportCommand::Fullscreen(reader.full));
                }
                self.pdf_show = Some(reader);
                return;
            }
        }
        if reader.was_full != reader.full {
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(reader.was_full));
        }
        self.wants_focus = true;
        ctx.request_repaint();
    }
}
