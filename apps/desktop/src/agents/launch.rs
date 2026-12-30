//! Запуск из панели привязан к вкладке, в которой нажата кнопка.
use super::chat::Focus;
use super::run::{Connection, Update, direct};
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
        if activity.run.is_some() || (direct(&agent) && activity.task.trim().is_empty()) {
            return;
        }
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
        let task = if direct(&agent) {
            let tab = self.window.tab(id).expect("active tab");
            let focus = Focus::new(&tab.document, self.views.get(&id), activity.whole_document);
            activity
                .chat
                .begin(&agent, std::mem::take(&mut activity.task), focus)
        } else {
            String::new()
        };
        activity.progress.clear();
        activity.reply.clear();
        activity.opened_for_run = opened;
        activity.run = Some(cx.start(agent, task, ctx.clone(), l));
        ctx.request_repaint();
    }

    pub(crate) fn stop_agent(&mut self, id: TabId) {
        let Some(activity) = self.agents.activity.get_mut(&id) else {
            return;
        };
        if activity.run.take().is_none() {
            return;
        }
        activity.interrupt();
        activity.record("Запуск остановлен", "Run stopped");
        if activity.opened_for_run && !self.agents.offers.contains_key(&id) {
            self.revoke_agent_access(id);
        }
    }

    /// Обрабатываем завершение и при скрытой панели, в том числе в фоновых вкладках.
    pub(crate) fn check_agent_runs(&mut self) {
        let l = self.window.language;
        let mut revoke = Vec::new();
        'tabs: for (&id, activity) in &mut self.agents.activity {
            let Some(run) = &activity.run else { continue };
            let result = loop {
                match run.recv.try_recv() {
                    Ok(Update::Progress(text)) => {
                        activity.streaming = false;
                        activity.progress = text;
                    }
                    Ok(Update::Text(delta)) => {
                        if !activity.streaming {
                            activity.progress.clear();
                            activity.streaming = true;
                        }
                        activity.progress.push_str(&delta);
                    }
                    Ok(Update::Finished(result)) => break result,
                    Err(TryRecvError::Empty) => continue 'tabs,
                    Err(TryRecvError::Disconnected) => {
                        break Err(std::io::Error::other(
                            l.pick("Связь прервана", "Disconnected"),
                        ));
                    }
                }
            };
            activity.run = None;
            match result {
                Ok(reply) => {
                    activity.progress.clear();
                    activity.streaming = false;
                    if activity.chat.is_pending() {
                        activity.chat.finish(reply);
                    } else {
                        activity.reply = reply;
                    }
                    continue;
                }
                Err(err) => {
                    activity.interrupt();
                    activity.reply =
                        format!("{} · {err}", l.pick("Ошибка запуска", "Launch error"));
                }
            }
            if activity.opened_for_run && !self.agents.offers.contains_key(&id) {
                revoke.push(id);
            }
        }
        for id in revoke {
            self.revoke_agent_access(id);
        }
    }
}
