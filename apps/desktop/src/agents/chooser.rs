//! Выбор установленного агента и явный запуск для одной вкладки.
use super::{activity::Activity, run::Connection};
use egui::{Align2, FontId, Popup, Response, RichText, Sense, Ui, vec2};
use ro_host::harness::{self, Harness};
use ro_view_kit::{Icon, Kit};
use std::sync::mpsc::{self, Receiver, TryRecvError};

pub(super) enum Action {
    Launch(Harness),
    Share,
}

#[derive(Default)]
pub(super) struct Chooser {
    pub shown: bool,
    pending: Option<Receiver<Vec<Harness>>>,
    list: Option<Vec<Harness>>,
}

impl Chooser {
    fn refresh(&mut self, ui: &Ui) {
        let ctx = ui.ctx().clone();
        let (send, recv) = mpsc::channel();
        self.pending = Some(recv);
        std::thread::spawn(move || {
            let _ = send.send(harness::discover());
            ctx.request_repaint();
        });
    }
    pub fn show(
        &mut self,
        ui: &mut Ui,
        kit: &Kit,
        selected: &mut Option<String>,
        connection: Option<Connection>,
        activity: &mut Activity,
        shared: bool,
    ) -> Option<Action> {
        let l = kit.language;
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(list) => {
                    self.list = Some(list);
                    self.pending = None;
                }
                Err(TryRecvError::Disconnected) => {
                    self.list = Some(Vec::new());
                    self.pending = None;
                }
                Err(TryRecvError::Empty) => {}
            }
        } else if self.list.is_none() {
            self.refresh(ui);
        }
        ui.horizontal_wrapped(|ui| {
            ui.strong(l.pick("Установленные агенты", "Installed agents"));
            if self.pending.is_some() {
                ui.spinner();
            } else if ui.button(l.pick("Обновить", "Refresh")).clicked() {
                self.refresh(ui);
            }
        });
        let list = self.list.as_ref()?;
        let Some(cx) = connection else {
            ui.label(l.pick("Не найден сервер MCP", "MCP server unavailable"));
            return None;
        };
        let Some(first) = list.first() else {
            ui.label(l.pick(
                "Установленные агенты не найдены.",
                "No installed agents found.",
            ));
            activity.show(ui, l);
            return manual(ui, kit, &cx, "", shared);
        };
        let agent = list
            .iter()
            .find(|a| Some(a.id) == selected.as_deref())
            .unwrap_or(first);
        let width = ui.available_width();
        let button = row(ui, agent, true, false);
        Popup::menu(&button).show(|ui| {
            ui.set_width((width - 12.).max(190.));
            egui::ScrollArea::vertical()
                .max_height(460.)
                .show(ui, |ui| {
                    for a in list {
                        if row(ui, a, false, a.id == agent.id).clicked() {
                            *selected = Some(a.id.into());
                            ui.close();
                        }
                    }
                });
        });
        let direct = agent.id == "codex" && !agent.graphical;
        let mut action = None;
        let busy = activity.run.is_some();
        let heading = l.pick("Задание агенту", "Agent task");
        {
            let label = ui.strong(heading);
            ui.add_enabled(
                !busy,
                egui::TextEdit::multiline(&mut activity.task)
                    .desired_rows(3)
                    .desired_width(f32::INFINITY)
                    .char_limit(8000)
                    .hint_text(l.pick(
                        "Например, исправь опечатки в заголовке",
                        "For example, fix typos in the heading",
                    )),
            )
            .labelled_by(label.id);
        }
        if !direct {
            ui.label(l.pick(
                "Скопируйте задание и вставьте его в окно агента после запуска.",
                "Copy the task and paste it into the agent after launch.",
            ));
            let button = egui::Button::new(l.pick("Скопировать задание", "Copy task"));
            if ui
                .add_enabled(!activity.task.trim().is_empty(), button)
                .clicked()
            {
                ui.ctx().copy_text(cx.handoff(l, activity.task.trim()));
            }
        }
        if !shared {
            notice(ui, kit);
        }
        if busy {
            ui.horizontal_wrapped(|ui| {
                ui.spinner();
                if let Some(run) = &activity.run {
                    ui.strong(run.name);
                }
                if ui.button(l.pick("Остановить", "Stop")).clicked() {
                    activity.run = None;
                    activity.record("Запуск остановлен", "Run stopped");
                }
            });
        } else {
            let name = if shared {
                format!("{} {}", l.pick("Запустить", "Launch"), agent.name)
            } else {
                l.pick("Дать доступ и запустить", "Share tab and launch")
                    .to_owned()
            };
            let enabled = !direct || !activity.task.trim().is_empty();
            let start = ui
                .add_enabled_ui(enabled, |ui| {
                    ui.vertical_centered(|ui| {
                        let play = egui::IdSalt::new("launch");
                        let icon = egui::Atom::custom(play, vec2(16., 16.));
                        let button = egui::Button::new((icon, name))
                            .gap(8.)
                            .min_size(vec2(ui.available_width(), 36.))
                            .fill(ui.visuals().selection.bg_fill)
                            .atom_ui(ui);
                        if let Some(rect) = button.rect(play) {
                            ro_view_kit::paint_icon(
                                ui.painter(),
                                rect,
                                Icon::Play,
                                ui.visuals().text_color(),
                            );
                        }
                        button.response
                    })
                    .inner
                })
                .inner;
            if start.clicked() {
                *selected = Some(agent.id.into());
                action = Some(Action::Launch(agent.clone()));
            }
        }
        activity.show(ui, l);
        if !activity.reply.is_empty() {
            ui.add(egui::Label::new(&activity.reply).wrap().selectable(true));
        }
        ui.separator();
        action.or_else(|| manual(ui, kit, &cx, agent.id, shared))
    }
}

fn notice(ui: &mut Ui, kit: &Kit) {
    ui.add(egui::Label::new(kit.language.pick(
        "Локальные агенты смогут читать эту вкладку с несохранёнными правками и передавать данные своим провайдерам. Правки утверждаете вы.",
        "Local agents can read this tab, including unsaved edits, and send data to their providers. You approve changes.",
    )).wrap());
}

fn manual(ui: &mut Ui, kit: &Kit, cx: &Connection, id: &str, shared: bool) -> Option<Action> {
    let l = kit.language;
    let mut action = None;
    ui.collapsing(
        l.pick("Подключить вручную (MCP)", "Connect manually (MCP)"),
        |ui| {
            let config = cx.config(id);
            ui.add(egui::Label::new(RichText::new(&config).monospace().size(12.)).wrap());
            if ui
                .button(l.pick("Скопировать настройки", "Copy configuration"))
                .clicked()
            {
                ui.ctx().copy_text(config);
            }
            if !shared {
                if id.is_empty() {
                    notice(ui, kit);
                }
                if ui
                    .button(l.pick("Открыть доступ к вкладке", "Share this tab"))
                    .clicked()
                {
                    action = Some(Action::Share);
                }
            }
        },
    );
    action
}

/// Выбранный агент и пункты меню используют одну разметку.
fn row(ui: &mut Ui, agent: &Harness, menu: bool, selected: bool) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 40.), Sense::click());
    r.widget_info(|| {
        egui::WidgetInfo::selected(egui::accesskit::Role::Button, true, selected, agent.name)
    });
    let vis = ui.style().interact_selectable(&r, selected);
    let p = ui.painter();
    p.rect_filled(rect, 7., vis.weak_bg_fill);
    if r.has_focus() || selected {
        p.rect_stroke(
            rect,
            7.,
            ui.visuals().selection.stroke,
            egui::StrokeKind::Inside,
        );
    }
    super::icons::paint(ui, agent.id, rect.left_center() + vec2(20., 0.));
    p.text(
        rect.left_center() + vec2(42., 0.),
        Align2::LEFT_CENTER,
        agent.name,
        FontId::proportional(14.),
        vis.text_color(),
    );
    if menu || selected {
        let icon = if menu { Icon::ChevronDown } else { Icon::Check };
        ro_view_kit::paint_icon(
            p,
            egui::Rect::from_center_size(rect.right_center() - vec2(17., 0.), vec2(16., 16.)),
            icon,
            vis.text_color(),
        );
    }
    r.on_hover_text(agent.path.display().to_string())
}

#[cfg(test)]
mod tests;
