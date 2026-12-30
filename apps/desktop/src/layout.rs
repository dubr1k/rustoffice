//! Расположение частей окна.

use egui::{CentralPanel, Context, Frame, Id, Margin, Panel as Side, Ui, UiBuilder};
use ro_shell::{Panel, TabId};
use ro_view_kit::KindColor;

use crate::app::App;
use crate::dialogs::{self, Question};
use crate::landmarks::{self, Region};
use crate::request::Request;
use crate::views::{Shown, View};
use crate::{bar, menu, start, status, toolbar};

#[cfg(test)]
mod tint_tests;

/// Отступы меню от краёв окна вместе с его рамкой.
const MENU_MARGIN: f32 = 32.0;

/// Содержимое панели с постоянными идентификаторами. egui нумерует их по порядку
/// соседей: появившееся внизу сообщение сдвинуло бы номера, и поле в панели
/// потеряло бы фокус посреди набора.
///
/// У каждой вкладки свои поля. Иначе начатое число досталось бы документу,
/// который занял место прежнего.
fn steady(ui: &mut Ui, name: &'static str, tab: TabId, content: impl FnOnce(&mut Ui)) {
    let scope = UiBuilder::new().scope_id(Id::unique(("panel", name, tab)));
    ui.scope_builder(scope, content);
}

impl App {
    pub(crate) fn draw(&mut self, ui: &mut Ui, output: &mut Vec<Request>) {
        let (base, language) = (self.shared.kit.colors, self.shared.kit.language);
        let strip = |fill| {
            Frame::new()
                .fill(fill)
                .inner_margin(Margin::symmetric(8, 3))
        };
        let active = self.window.active_id();
        if active.is_none() {
            self.window.panels.focus = false;
            self.window.panels.versions = false;
            self.window.panels.review = false;
        }
        if !ro_shell::Command::Discussion.is_available(self.window.active().map(|t| &t.document)) {
            self.window.panels.discussion = false;
        }
        self.sync_history();
        let focused = self.window.panels.focus;
        let escape = focused
            && !self.is_asking()
            && self.palette.is_none()
            && self.finder.is_none()
            && self.proofer.is_none()
            && !egui::Popup::is_any_open(ui.ctx())
            && !crate::popover::is_any_open(ui.ctx());
        // Kit переходит от окна к окну. До отрисовки кода и документа
        // возвращаем исходные цвета, включая подсветку синтаксиса.
        let original = self
            .window
            .active()
            .filter(|_| self.window.tints_panels())
            .map(|tab| {
                let style = ui.style().clone();
                self.shared.kit.colors = base.tinted(bar::editor_color(tab));
                self.shared.kit.colors.apply_local(ui);
                style
            });
        let colors = self.shared.kit.colors;
        if !focused {
            Side::top("tabs").frame(strip(colors.bar)).show(ui, |ui| {
                Region::TABS.mark(ui, language);
                bar::show(
                    ui,
                    &self.shared.kit,
                    &self.window,
                    &self.neighbours,
                    &self.shared.library,
                    &self.shared.templates,
                    output,
                );
            });
        }
        if let Some(id) = active {
            self.view(id);
            #[cfg(target_os = "macos")]
            let system_bar = self.has_system_bar;
            #[cfg(not(target_os = "macos"))]
            let system_bar = false;
            let mut view = self.views.get_mut(&id);
            match view.as_deref_mut() {
                Some(View::Writer(writer)) => {
                    writer.focus_mode = focused;
                    writer.formatting_marks = !focused && self.window.formatting_marks;
                }
                Some(View::Sheets(sheets)) => sheets.focus_mode = focused,
                Some(View::Slides(slides)) => {
                    slides.focus_mode = focused;
                    slides.shows_comments &= self.window.panels.shows(Panel::Inspector);
                    slides.shows_steps &= self.window.panels.shows(Panel::Inspector);
                    if !self.window.panels.inspector {
                        slides.inspector_before_comments = None;
                    }
                }
                _ => {}
            }
            if !focused {
                Side::top("tools")
                    .frame(strip(colors.panel))
                    .show(ui, |ui| {
                        Region::TOOLS.mark(ui, language);
                        toolbar::show(
                            ui,
                            &mut self.shared.kit,
                            &self.window,
                            view,
                            system_bar,
                            output,
                        );
                    });
            }
        }
        if self.window.panels.review && !focused {
            Side::top("review-tools")
                .frame(strip(colors.panel))
                .show(ui, |ui| {
                    self.review_tools(ui, output);
                });
        }
        self.events_bar(ui, output);
        let tools = strip(if original.is_some() {
            colors.panel
        } else {
            colors.raised
        });
        self.find_bar(ui, tools, output);
        self.proof_bar(ui, tools, output);
        if !focused {
            Side::bottom("status")
                .frame(strip(colors.bar))
                .show(ui, |ui| {
                    Region::STATUS.mark(ui, language);
                    let view = active.and_then(|id| self.views.get(&id));
                    let tab = self.window.active();
                    let signs = active.map(|id| status::Signs {
                        sharing: status::Sharing {
                            is_open: self.agents.is_open(id),
                            has_offer: self.agents.offer(id).is_some(),
                            is_panel_shown: self.window.panels.shows(Panel::Assistant),
                        },
                        is_recording: self.macros.is_recording(id),
                        coediting: self.coediting.sign(id, language),
                    });
                    let signs = signs.unwrap_or_default();
                    status::show(
                        ui,
                        (&self.shared.kit, &mut self.shared.settings.writer_counts),
                        tab,
                        view,
                        &self.jobs,
                        signs,
                        output,
                    );
                });
        }
        if let Some(notice) = self
            .notice
            .clone()
            .filter(|notice| notice.is_fresh(ui.ctx()))
        {
            let shown = Side::bottom("notice").frame(strip(colors.raised));
            let region = match notice.is_error {
                true => Region::ERROR,
                false => Region::NOTICE,
            };
            let is_open = shown.show(ui, |ui| {
                region.mark(ui, language);
                dialogs::notice(ui, &self.shared.kit, &notice)
            });
            if !is_open.inner {
                self.notice = None;
                ui.ctx().request_repaint();
            }
        }
        self.sides(ui, output);
        if let Some(original) = original {
            self.shared.kit.colors = base;
            ui.set_style(original);
        }
        self.macros_panel(ui, output);
        let typed = self.macros.typed(ui.ctx());
        output.extend(typed.into_iter().map(Request::Code));
        self.commit_fields(ui.ctx(), output);
        CentralPanel::no_frame().show(ui, |ui| {
            if active.is_some() {
                Region::DOCUMENT.mark(ui, language);
                let guides = self
                    .window
                    .active()
                    .filter(|_| !focused)
                    .and_then(|tab| status::measure::show(ui, tab, language));
                self.draw_document(ui, output);
                if let Some((points, bounds)) = guides {
                    for x in points {
                        ui.painter().vline(
                            x,
                            bounds.y_range(),
                            (1., ui.visuals().selection.stroke.color),
                        );
                    }
                }
            } else {
                Region::START.mark(ui, language);
                let fill = Frame::new().fill(colors.panel);
                fill.show(ui, |ui| {
                    start::show(
                        ui,
                        &self.shared.kit,
                        &self.shared.drafts,
                        self.shared.restoring.upgrade().is_some(),
                        &self.shared.library,
                        &self.shared.templates,
                        output,
                    )
                });
            }
        });
        if escape {
            let ctx = ui.ctx();
            let top = ctx.content_rect();
            let near = ctx
                .pointer_hover_pos()
                .is_some_and(|p| p.y < top.top() + 50. && p.x > top.right() - 260.);
            let mut leave =
                ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
            if near {
                egui::Area::new(Id::unique("leave focus"))
                    .anchor(egui::Align2::RIGHT_TOP, [-8., 8.])
                    .order(egui::Order::Foreground)
                    .show(ctx, |ui| {
                        let name =
                            language.pick("Выйти из фокусировки · Esc", "Leave focus mode · Esc");
                        leave |= ui.button(name).clicked();
                    });
            }
            if leave {
                output.push(ro_shell::Command::Focus.into());
            }
        }
        self.overlays(ui, output);
    }

    fn find_bar(&mut self, ui: &mut Ui, frame: Frame, output: &mut Vec<Request>) {
        let (Some(finder), Some(tab)) = (&mut self.finder, self.window.active()) else {
            return;
        };
        let shown = Side::top("find").frame(frame);
        let language = self.shared.kit.language;
        let is_open = shown.show(ui, |ui| {
            Region::FIND.mark(ui, language);
            finder.show(ui, &self.shared.kit, tab, output)
        });
        if !is_open.inner {
            self.finder = None;
            ui.ctx().request_repaint();
        }
    }

    fn proof_bar(&mut self, ui: &mut Ui, frame: Frame, output: &mut Vec<Request>) {
        let (Some(proofer), Some(tab)) = (&mut self.proofer, self.window.active()) else {
            return;
        };
        let kit = &self.shared.kit;
        let shown = Side::top("proof").frame(frame).show(ui, |ui| {
            Region::PROOF.mark(ui, kit.language);
            proofer.show(ui, kit, tab, output)
        });
        if !shown.inner {
            self.proofer = None;
            ui.ctx().request_repaint();
        }
    }

    fn sides(&mut self, ui: &mut Ui, output: &mut Vec<Request>) {
        let Some(id) = self.window.active_id() else {
            return;
        };
        let (panels, language) = (self.window.panels, self.shared.kit.language);
        // От края до заголовка такой же зазор, как между строками панели.
        let gap = ui.spacing().item_spacing.y.round() as i8;
        let frame = Frame::new()
            .fill(self.shared.kit.colors.panel)
            .inner_margin(Margin::symmetric(10, gap));
        // В узком окне важнее документ: боковые панели остаются по одной.
        let width = ui.available_width();
        let versions = panels.versions && !panels.focus;
        let has_right = versions
            || (panels.discussion && !panels.focus)
            || panels.shows(Panel::Inspector)
            || panels.shows(Panel::Assistant);
        let has_left = crate::side::visible(panels, width);
        let reserve = if has_right { 660. } else { 350. };
        // Сортировщик показывает те же миниатюры.
        let is_sorting = self.views.get(&id).is_some_and(View::is_sorting);
        if has_left && !is_sorting {
            let limit = (width - reserve).clamp(140., 520.);
            let mut left = Side::left("outline")
                .resizable(true)
                .default_size(f32::from(
                    self.shared.settings.outline_width.clamp(140, 520),
                ))
                .size_range(140.0..=limit);
            let step = self.side.width_step.take();
            if let Some(delta) = step {
                let current = self.side.last_width.unwrap_or(220);
                let next = if delta == 0 {
                    220
                } else {
                    current.saturating_add_signed(delta)
                };
                left = left.exact_size(f32::from(next).clamp(140., limit));
            }
            let radius = ui.style().interaction.resize_grab_radius_side;
            ui.style_mut().interaction.resize_grab_radius_side = radius.max(7.);
            let shown = left.frame(frame).show(ui, |ui| {
                Region::OUTLINE.mark(ui, language);
                steady(ui, "outline", id, |ui| {
                    let view = self.views.get_mut(&id);
                    if let Some(tab) = self.window.active_mut() {
                        let jobs = &mut self.jobs;
                        let settings = &mut self.shared.settings;
                        self.side.paper = self.papers.tree(id).cloned();
                        self.side
                            .heading(ui, language, &tab.document, settings, output);
                        self.side
                            .show(ui, &mut self.shared.kit, tab, view, jobs, output);
                    }
                });
            });
            ui.style_mut().interaction.resize_grab_radius_side = radius;
            let edge = shown.response.rect.right_center();
            let handle = ui.scope_id().with("outline").with("__resize");
            let grip_response = ui.ctx().read_response(handle);
            let dragging = grip_response.as_ref().is_some_and(|r| r.dragged());
            let actual = shown.response.rect.width().round() as u16;
            // Записываем установленную ширину после отпускания мыши. Не сохраняем
            // временное ограничение, когда окно стало уже.
            let resized = self
                .side
                .last_width
                .replace(actual)
                .is_some_and(|old| old != actual);
            if step.is_some()
                || grip_response.is_some_and(|r| r.drag_stopped())
                || (!dragging && resized && f32::from(actual) < limit)
            {
                self.shared.settings.outline_width = actual;
            }
            let color = if dragging {
                self.shared.kit.colors.focus
            } else {
                self.shared.kit.colors.weak
            };
            let grip = egui::Rect::from_center_size(edge - egui::vec2(2., 0.), egui::vec2(3., 34.));
            ui.painter().rect_filled(grip, 2., color);
            landmarks::splitter(ui, "outline", landmarks::OUTLINE_WIDTH, language);
        }
        if panels.discussion && !panels.focus {
            let right = Side::right("discussion")
                .resizable(true)
                .default_size(314.)
                .size_range(254.0..=(ui.available_width() - 300.).clamp(254., 510.));
            right.frame(frame).show(ui, |ui| {
                steady(ui, "discussion", id, |ui| {
                    if let Some(tab) = self.window.tab(id) {
                        self.inspector.discussion(
                            ui,
                            &self.shared.kit,
                            tab,
                            &self.shared.settings.author,
                            output,
                        );
                    }
                });
            });
            landmarks::splitter(ui, "discussion", landmarks::INSPECTOR_WIDTH, language);
        }
        if versions {
            let right = Side::right("versions")
                .resizable(true)
                .default_size(338.)
                .size_range(264.0..=(ui.available_width() - 300.).clamp(264., 520.));
            right.frame(frame).show(ui, |ui| {
                Region::VERSIONS.mark(ui, language);
                steady(ui, "versions", id, |ui| self.versions_panel(ui, output));
            });
            landmarks::splitter(ui, "versions", landmarks::VERSIONS_WIDTH, language);
        }
        if panels.shows(Panel::Assistant) {
            let chat = self.agents.shows_chat(id);
            let colors = &self.shared.kit.colors;
            let visuals = ((chat || self.agents.offer(id).is_some())
                && colors.border != colors.text)
                .then(crate::agents::chat_visuals);
            let right = Side::right("assistant")
                .resizable(true)
                .default_size((width * 0.283).clamp(320., 444.))
                .size_range(260.0..=(ui.available_width() - 320.).clamp(260., 560.));
            let frame = if chat { frame.inner_margin(0) } else { frame };
            let frame = match &visuals {
                Some(v) => frame.fill(v.panel_fill).corner_radius(9),
                None => frame,
            };
            right.frame(frame).show(ui, |ui| {
                if let Some(v) = visuals {
                    *ui.visuals_mut() = v;
                }
                Region::ASSISTANT.mark(ui, language);
                if !chat {
                    panel_heading(
                        ui,
                        language.pick("Помощник", "Assistant"),
                        language.pick("Закрыть помощника", "Close assistant"),
                        Panel::Assistant,
                        output,
                    );
                }
                steady(ui, "assistant", id, |ui| {
                    let view = self.views.get(&id);
                    if let Some(tab) = self.window.tab(id) {
                        let connection = self.shared.settings.assistant.as_ref();
                        // Предложение агента важнее: оно ждёт решения.
                        let kit = &self.shared.kit;
                        if !crate::agents::show(
                            ui,
                            kit,
                            &mut self.agents,
                            tab,
                            view,
                            output,
                            &mut self.shared.settings.harness,
                            self.folder.as_deref(),
                        ) {
                            self.assistant.show(ui, kit, tab, view, connection, output);
                        }
                    }
                });
            });
            landmarks::splitter(ui, "assistant", landmarks::ASSISTANT_WIDTH, language);
        }
        if panels.shows(Panel::Inspector) {
            let right = Side::right("inspector")
                .resizable(true)
                .default_size(294.0)
                .size_range(258.0..=(ui.available_width() - 320.).clamp(258., 460.));
            right.frame(frame).show(ui, |ui| {
                Region::INSPECTOR.mark(ui, language);
                panel_heading(
                    ui,
                    language.pick("Инспектор", "Inspector"),
                    language.pick("Закрыть инспектор", "Close inspector"),
                    Panel::Inspector,
                    output,
                );
                steady(ui, "inspector", id, |ui| {
                    let view = self.views.get_mut(&id);
                    if let Some(tab) = self.window.tab(id) {
                        let kept = crate::inspector::Kept {
                            writer_counts: self.shared.settings.writer_counts,
                            ocr: &mut self.shared.settings.ocr,
                            stamps: &mut self.shared.stamps,
                            author: &self.shared.settings.author,
                            paper: self.papers.tree(id).map(|tree| &**tree),
                            pages: self.typesetting.known(id),
                        };
                        self.inspector
                            .show(ui, &mut self.shared.kit, tab, view, kept, output);
                    }
                });
            });
            landmarks::splitter(ui, "inspector", landmarks::INSPECTOR_WIDTH, language);
        }
    }

    /// Код лежит под документом: так видно, что в нём меняется.
    fn macros_panel(&mut self, ui: &mut Ui, output: &mut Vec<Request>) {
        let Some(tab) = self.window.active() else {
            return;
        };
        if !self.window.panels.shows(Panel::Macros) || !crate::macros::fits(&tab.document) {
            return;
        }
        let (id, language) = (tab.id(), self.shared.kit.language);
        let base = self.shared.kit.colors;
        let tint = self
            .window
            .tints_panels()
            .then(|| base.tinted(KindColor::Code));
        let height = ui.available_height();
        let below = Side::bottom("macros")
            .resizable(true)
            .default_size(height * 0.45)
            .size_range(120.0..=(height - 120.0).max(121.0))
            .frame(
                Frame::new()
                    .fill(tint.map_or(base.panel, |colors| colors.panel))
                    .inner_margin(Margin::symmetric(10, 6)),
            );
        let shown = below.show(ui, |ui| {
            if let Some(colors) = tint {
                colors.apply_local(ui);
                let top = ui.max_rect().top() - 5.;
                ui.painter()
                    .hline(ui.max_rect().x_range(), top, (2., colors.accent));
            }
            Region::MACROS.mark(ui, language);
            self.macros
                .show(ui, &mut self.shared.kit, id, &tab.document)
        });
        landmarks::splitter(ui, "macros", landmarks::MACROS_HEIGHT, language);
        output.extend(shown.inner.edits.into_iter().map(Request::Code));
        output.extend(shown.inner.launch.map(Request::RunMacro));
        if !shown.inner.is_open {
            self.window.panels.toggle(Panel::Macros);
            self.wants_focus = true;
        }
    }

    fn draw_document(&mut self, ui: &mut Ui, output: &mut Vec<Request>) {
        let Some(id) = self.window.active_id() else {
            return;
        };
        self.zoom_by_wheel(ui);
        self.shared.kit.people = self.coediting.people(id);
        if let Some(tab) = self.window.tab_mut(id) {
            crate::review::sign(tab, &self.shared.settings.author);
        }
        let is_behind = self.is_asking() || self.palette.is_some();
        let tab = self.window.tab(id);
        let hears_doubles = tab.is_some_and(|tab| self.macros.hears_double_click(tab));
        let shown = ui.push_id(("document", id.value()), |ui| {
            let view = self.views.get_mut(&id)?;
            view.stay_behind(is_behind);
            view.hand_over_doubles(hears_doubles);
            view.show(
                ui,
                &mut self.shared.kit,
                self.window.tab_mut(id)?,
                &self.shared.settings.author,
            )
        });
        let Some(Shown {
            response,
            error,
            link,
            name,
            page,
        }) = shown.inner
        else {
            return;
        };
        self.document = Some(response.id);
        let doubled = self.views.get_mut(&id).and_then(View::take_doubled);
        output.extend(doubled.map(|key| Request::CellDoubled(id, key)));
        // После правки из поля клавиатуру получает документ, если её не забрало
        // следующее поле.
        let is_free = ui.memory(|memory| memory.focused().is_none()) && !self.is_field_expected();
        self.wants_focus |= std::mem::take(&mut self.offers_focus) && is_free;
        // Ячейка с ошибкой сама вернёт себе клавиатуру.
        self.wants_focus &= !self.views.get(&id).is_some_and(View::is_broken);
        if self.wants_focus && !is_behind {
            response.request_focus();
            ui.ctx().request_repaint();
            self.wants_focus = false;
        }
        if let Some(error) = error {
            self.complain(&error);
        }
        output.extend(name.map(Request::FollowName));
        output.extend(page.map(|page| Request::FollowPage(page.file, page.at)));
        if let Some(address) = link {
            output.push(Request::OpenLink(address));
        }
        response.context_menu(|ui| self.context_menu(ui, output));
    }

    /// Колесо с Ctrl и жест на панели меняют масштаб документа.
    fn zoom_by_wheel(&mut self, ui: &Ui) {
        let is_over = ui.rect_contains_pointer(ui.max_rect());
        let change = ui.input(egui::InputState::zoom_delta);
        if is_over && change != 1.0 {
            let cursor = ui.input(|i| i.pointer.hover_pos());
            self.zoom_at(|zoom| zoom * change, cursor);
        }
    }

    fn context_menu(&self, ui: &mut Ui, output: &mut Vec<Request>) {
        let Some(tab) = self.window.active() else {
            return;
        };
        let (language, document) = (self.window.language, &tab.document);
        match self.views.get(&tab.id()) {
            Some(View::Slides(view)) if view.is_sorting() => match view.picked_section() {
                Some(section) => menu::section(ui, language, document, section, output),
                None => menu::slide(ui, language, document, output),
            },
            _ => {
                // Меню таблицы бывает выше окна.
                let height = ui.ctx().content_rect().height() - MENU_MARGIN;
                egui::ScrollArea::vertical()
                    .max_height(height)
                    // Место под указателем не ограничивает меню: оно сдвинется вверх.
                    .min_scrolled_height(height)
                    .show(ui, |ui| {
                        menu::spelling(ui, &self.shared.kit, document, output);
                        menu::document(ui, language, document, output);
                    });
            }
        }
    }

    fn overlays(&mut self, ui: &mut Ui, output: &mut Vec<Request>) {
        if let Some(palette) = &mut self.palette {
            let document = self.window.active().map(|tab| &tab.document);
            if !palette.show(ui, &self.shared.kit, document, output) {
                self.palette = None;
                self.wants_focus = true;
            }
        }
        self.show_printing(ui.ctx());
        self.show_details(ui.ctx());
        self.show_word_count(ui.ctx());
        self.show_updates(ui.ctx());
        self.show_review_settings(ui.ctx());
        self.show_versions(ui.ctx());
        self.show_macro(ui.ctx());
        self.show_coediting_dialog(ui.ctx());
        if let Some(mut question) = self.question.take() {
            match dialogs::ask(ui, &self.shared.kit, &self.window, &mut question) {
                Some(answer) => {
                    self.wants_focus = true;
                    self.answer(ui.ctx(), question, answer);
                }
                None => self.question = Some(question),
            }
        }
    }

    /// Вопрос о сохранении нужен только для изменённой вкладки.
    pub(crate) fn ask(&mut self, ctx: &Context, question: Question) {
        crate::popover::close(ctx);
        self.palette = None;
        self.printing = None;
        self.details = None;
        self.word_count = None;
        self.updates_page = None;
        self.review_settings = None;
        self.history = None;
        self.question = Some(question);
        // Кнопки вопроса получают фокус сами.
        ctx.memory_mut(|memory| {
            if let Some(id) = memory.focused() {
                memory.surrender_focus(id);
            }
        });
        ctx.request_repaint();
    }
}

fn panel_heading(ui: &mut Ui, title: &str, close: &str, panel: Panel, output: &mut Vec<Request>) {
    ui.horizontal(|ui| {
        ui.strong(title);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ro_view_kit::icon_button(ui, ro_view_kit::Icon::Close, close, true).clicked() {
                output.push(ro_shell::Command::Toggle(panel).into());
            }
        });
    });
}
