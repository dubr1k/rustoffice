//! Выбор установленного агента и явный запуск для одной вкладки.
use super::{activity::Activity, run::Connection};
use egui::{Align2, Color32, FontId, Popup, Response, RichText, Sense, Ui, vec2};
use ro_host::harness::{self, Harness};
use ro_view_kit::{Icon, Kit};
use std::sync::mpsc::{self, Receiver, TryRecvError};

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
        activity: Option<&mut Activity>,
    ) {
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
        ui.horizontal(|ui| {
            ui.strong(l.pick("Установленные агенты", "Installed agents"));
            if self.pending.is_some() {
                ui.spinner();
            } else if ui.button(l.pick("Обновить", "Refresh")).clicked() {
                self.refresh(ui);
            }
        });
        let Some(list) = &self.list else {
            return;
        };
        let Some(first) = list.first() else {
            ui.label(l.pick(
                "Установленные агенты не найдены.",
                "No installed agents found.",
            ));
            if let Some(activity) = activity {
                activity.show(ui, l);
            }
            return;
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
        let Some(cx) = connection else {
            ui.label(l.pick("Не найден сервер MCP", "MCP server unavailable"));
            return;
        };
        let direct = agent.id == "codex" && !agent.graphical;
        let config = cx.config(agent.id);
        ui.collapsing(
            l.pick("Подключение MCP", "MCP connection"),
            |ui| {
                ui.label(l.pick(
                    "Команда для этой вкладки. Для клиентов без MCP используйте RustOffice CLI.",
                    "This tab only. For clients without MCP use the RustOffice CLI.",
                ));
                ui.add(egui::Label::new(RichText::new(&config).monospace().size(12.)).wrap());
                if ui
                    .button(l.pick("Скопировать настройки", "Copy configuration"))
                    .clicked()
                {
                    ui.ctx().copy_text(config);
                }
            },
        );
        let Some(activity) = activity else {
            ui.label(l.pick(
                "Для запуска откройте агенту доступ к этой вкладке.",
                "Share this tab to launch an agent.",
            ));
            return;
        };
        if let Some(run) = &activity.run {
            let result = run.recv.try_recv();
            if !matches!(result, Err(TryRecvError::Empty)) {
                activity.reply = match result {
                    Ok(Ok(reply)) => reply,
                    Ok(Err(err)) => format!("{} · {err}", l.pick("Ошибка запуска", "Launch error")),
                    Err(_) => l.pick("Связь прервана", "Disconnected").into(),
                };
                activity.run = None;
            }
        }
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
            ui.label(l.pick("Скопируйте задание с адресом вкладки и вставьте в открывшийся агент. Для работы нужен MCP или доступ к CLI.", "Copy the task with its tab address and paste it into the launched agent. Requires MCP or CLI access."));
            let button = egui::Button::new(l.pick("Скопировать задание", "Copy task"));
            if ui
                .add_enabled(!activity.task.trim().is_empty(), button)
                .clicked()
            {
                ui.ctx().copy_text(cx.handoff(l, activity.task.trim()));
            }
        }
        ui.add(egui::Label::new(RichText::new(l.pick("Агент может отправить прочитанное своему провайдеру. Правки требуют вашего решения.","The agent may send what it reads to its provider. You approve edits.")).weak()).wrap());
        if busy {
            ui.horizontal(|ui| {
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
            let name = format!("{} {}", l.pick("Запустить", "Launch"), agent.name);
            let enabled = !direct || !activity.task.trim().is_empty();
            let button = egui::Button::new(&name)
                .min_size(vec2(ui.available_width(), 34.))
                .fill(ui.visuals().selection.bg_fill);
            let start = ui.add_enabled(enabled, button);
            ro_view_kit::paint_icon(
                ui.painter(),
                egui::Rect::from_center_size(
                    start.rect.left_center() + vec2(16., 0.),
                    vec2(16., 16.),
                ),
                Icon::Play,
                ui.visuals().text_color(),
            );
            if start.clicked() {
                *selected = Some(agent.id.into());
                activity.reply.clear();
                activity.run = Some(cx.start(
                    agent.clone(),
                    if direct {
                        activity.task.clone()
                    } else {
                        String::new()
                    },
                    ui.ctx().clone(),
                    l,
                ));
            }
        }
        activity.show(ui, l);
        if !activity.reply.is_empty() {
            ui.add(egui::Label::new(&activity.reply).wrap().selectable(true));
        }
    }
}

/// Цветной знак различим и без цвета, в том числе в списке выбора.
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
    let (glyph, rgb) = match agent.id {
        "codex" => (">_", 0x186c64),
        "claude" => ("", 0xb54b23),
        "pi" => ("π", 0x6340b2),
        "omp" => ("Ω", 0x2559b1),
        "hermes" => ("H", 0x98601c),
        "openclaw" => ("OC", 0xc13e46),
        "opencode" => ("[]", 0x344356),
        "mimo" => ("Mi", 0x116caa),
        "pi-bolt" => ("π+", 0x9b491d),
        "agy" => ("Λ", 0x435bdd),
        "dsh" => ("DS", 0x1d63bb),
        _ => (&agent.name[..1], 0x526479),
    };
    let center = rect.left_center() + vec2(20., 0.);
    p.rect_filled(
        egui::Rect::from_center_size(center, vec2(27., 27.)),
        7.,
        Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8),
    );
    if agent.id == "claude" {
        for i in 0..12 {
            let v = egui::Vec2::angled(i as f32 * std::f32::consts::TAU / 12.);
            p.line_segment([center + v * 1.5, center + v * 9.5], (2., Color32::WHITE));
        }
    }
    p.text(
        center,
        Align2::CENTER_CENTER,
        glyph,
        FontId::proportional(if glyph.chars().count() > 1 { 13. } else { 17. }),
        Color32::WHITE,
    );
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
