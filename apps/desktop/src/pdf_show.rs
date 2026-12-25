//! Показ PDF с текущего листа. Параметры принадлежат только окну.
use crate::{app::App, views::View};
use egui::{CentralPanel, Context, Key, Ui, ViewportCommand};
use ro_documents::OpenDocument;
use ro_i18n::tr;
use ro_shell::TabId;
use ro_view_kit::{Icon, illustrated};

pub(crate) struct Reading {
    tab: TabId,
    page: usize,
    spread: bool,
    full: bool,
    was_full: bool,
}

impl App {
    pub(crate) fn is_presenting(&self) -> bool {
        self.present.is_some() || self.pdf_show.is_some()
    }

    pub(crate) fn read_pdf(&mut self, ctx: &Context, spread: bool) {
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
        let full = !spread || was_full;
        let page = opened.session.selection().page;
        let id = tab.id();
        if !self.settle(id) {
            return;
        }
        self.pdf_show = Some(Reading {
            tab: id,
            page,
            spread,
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
            let mut fullscreen = key(Key::F);
            let step = if reader.spread { 2 } else { 1 };
            let first = reader.page / step * step;
            let end = (first + step).min(count);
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
                        ui.toggle_value(&mut reader.spread, l.pick("Две страницы", "Two pages"))
                            .on_hover_text("D");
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
            if !leave {
                if fullscreen {
                    reader.full = !reader.full;
                    ctx.send_viewport_cmd(ViewportCommand::Fullscreen(reader.full));
                }
                self.pdf_show = Some(reader);
                return;
            }
            if opened.session.selection().page != reader.page {
                opened.session.select(ro_pdf::Selection {
                    page: reader.page,
                    ..Default::default()
                });
            }
        }
        if reader.was_full != reader.full {
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(reader.was_full));
        }
        self.wants_focus = true;
        ctx.request_repaint();
    }
}
