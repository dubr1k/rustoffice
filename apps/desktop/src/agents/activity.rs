//! Реальные обращения к документу. Поисковые строки и содержимое не журналируем.
use super::run::Run;
use egui::Ui;
use ro_agent_access::Request;
use ro_i18n::{Language, Phrase};
use std::{
    collections::VecDeque,
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
    },
};

#[derive(Default)]
pub(super) struct Activity {
    events: VecDeque<Event>,
    /// Общая настройка задаёт только начальный выбор новой вкладки.
    pub agent: Option<&'static str>,
    pub chat: super::chat::Chat,
    pub tray: super::chooser::Tray,
    pub progress: String,
    pub streaming: bool,
    pub whole_document: bool,
    pub task: String,
    pub run: Option<Run>,
    pub opened_for_run: bool,
    pub reply: String,
}
#[derive(Clone, Default)]
pub(super) struct Receipt(Arc<AtomicU8>);
impl Receipt {
    pub fn finish(self, ok: bool) {
        self.0.store(if ok { 1 } else { 2 }, Ordering::Relaxed);
    }
}
struct Event {
    title: Phrase,
    detail: String,
    result: Receipt,
}
impl Activity {
    /// При отзыве доступа завершаем запуск и забываем всё, кроме выбора клиента.
    pub fn revoke(&mut self) {
        *self = Self {
            agent: self.agent,
            ..Self::default()
        };
    }

    pub fn reset(&mut self) {
        debug_assert!(self.run.is_none());
        self.chat = Default::default();
        self.tray = Default::default();
        self.task.clear();
        self.reply.clear();
    }

    pub fn interrupt(&mut self) {
        self.progress.clear();
        self.streaming = false;
        if let Some(task) = self.chat.interrupt() {
            self.task = task;
        }
    }

    pub fn record(&mut self, ru: &'static str, en: &'static str) {
        self.push(
            Phrase::new(ru, en),
            String::new(),
            Receipt(Arc::new(AtomicU8::new(1))),
        );
    }
    fn push(&mut self, title: Phrase, detail: String, result: Receipt) {
        if self.events.len() == 50 {
            self.events.pop_front();
        }
        self.events.push_back(Event {
            title,
            detail,
            result,
        });
    }
    pub fn request(&mut self, order: &Request) -> Receipt {
        let (ru, en, at) = match order {
            Request::Inspect(_) => ("Обзор документа", "Inspect", None),
            Request::Read(q) => ("Чтение", "Read", q.at.as_deref()),
            Request::Search(q) => ("Поиск", "Search", q.at.as_deref()),
            Request::Spelling(_) => ("Орфография", "Spelling", None),
            Request::Snapshot(_) => ("Снимок", "Snapshot", None),
            Request::Preview(_) => ("Проверка правок", "Preview", None),
            Request::Propose(_) => ("Предложение правок", "Propose", None),
            _ => return Receipt::default(),
        };
        let detail = at
            .unwrap_or_default()
            .chars()
            .filter(|c| !c.is_control())
            .take(56)
            .collect();
        let status = Receipt::default();
        self.push(Phrase::new(ru, en), detail, status.clone());
        status
    }
    pub fn show(&self, ui: &mut Ui, l: Language) {
        if self.events.is_empty() {
            return;
        }
        ui.strong(l.pick("Действия во вкладке", "Tab activity"));
        egui::ScrollArea::vertical()
            .id_salt("activity")
            .max_height(112.)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for event in self.events.iter().rev() {
                    let result = event.result.0.load(Ordering::Relaxed);
                    let mark = match result {
                        1 => "✓",
                        2 => "!",
                        _ => "…",
                    };
                    let title = event.title.get(l);
                    let mut line = format!("{mark}  {title}");
                    if !event.detail.is_empty() {
                        line.push_str(" · ");
                        line.push_str(&event.detail);
                    }
                    if result == 2 {
                        line.push_str(l.pick(" · ошибка", " · failed"));
                        ui.colored_label(ui.visuals().error_fg_color, line);
                    } else {
                        ui.label(line);
                    }
                }
            });
        ui.separator();
    }
}
