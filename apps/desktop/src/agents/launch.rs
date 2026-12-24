//! Запуск из панели привязан к вкладке, в которой нажата кнопка.
use super::run::Connection;
use crate::app::App;
use egui::Context;
use ro_host::harness::Harness;
use ro_shell::TabId;
use std::sync::mpsc::TryRecvError;

impl App {
    pub(crate) fn launch_agent(&mut self, ctx: &Context, id: TabId, agent: Harness) {
        if self.window.active_id() != Some(id) || self.agents.offer(id).is_some() {
            return;
        }
        let Some(activity) = self.agents.activity.get(&id) else {
            return;
        };
        let direct = agent.id == "codex" && !agent.graphical;
        if activity.run.is_some() || (direct && activity.task.trim().is_empty()) {
            return;
        }
        let task = if direct {
            activity.task.clone()
        } else {
            String::new()
        };
        let l = self.window.language;
        let Some(folder) = self.folder.as_deref() else {
            return self.complain(l.pick(
                "Недоступна папка данных RustOffice",
                "RustOffice data folder unavailable",
            ));
        };
        let Some(cx) = Connection::new(Some(folder), id.value()) else {
            return self.complain(l.pick("Не найден сервер MCP", "MCP server unavailable"));
        };
        // Клиент может сразу запросить вкладку. Канал должен быть готов до запуска процесса.
        if let Err(error) = self.shared.link.keep(ctx, folder, true) {
            self.lose_agents(&error);
            return;
        }
        let opened = self.agents.open.insert(id);
        let activity = self.agents.activity.entry(id).or_default();
        activity.reply.clear();
        activity.opened_for_run = opened;
        activity.run = Some(cx.start(agent, task, ctx.clone(), l));
        ctx.request_repaint();
    }

    /// Обрабатываем завершение и при скрытой панели, в том числе в фоновых вкладках.
    pub(crate) fn check_agent_runs(&mut self) {
        let l = self.window.language;
        let mut revoke = Vec::new();
        for (&id, activity) in &mut self.agents.activity {
            let Some(run) = &activity.run else { continue };
            let result = run.recv.try_recv();
            let error = match result {
                Err(TryRecvError::Empty) => continue,
                Ok(Ok(reply)) => {
                    activity.reply = reply;
                    activity.run = None;
                    continue;
                }
                Ok(Err(err)) => format!("{} · {err}", l.pick("Ошибка запуска", "Launch error")),
                Err(_) => l.pick("Связь прервана", "Disconnected").to_owned(),
            };
            activity.reply = error;
            activity.run = None;
            if activity.opened_for_run && !self.agents.offers.contains_key(&id) {
                revoke.push(id);
            }
        }
        for id in revoke {
            self.revoke_agent_access(id);
        }
    }
}
