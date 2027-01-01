//! Восстанавливаем выбранные копии по очереди. Пока одна ждёт пароля,
//! следующая не открывается и не может перекрыть вопрос.
use std::{
    collections::{HashSet, VecDeque},
    sync::Arc,
};

use egui::Context;
use ro_i18n::{Localize, Phrase};
use ro_storage::Draft;

use crate::{app::App, jobs::Report};

pub(crate) struct Batch {
    pending: VecDeque<Draft>,
    // Другие окна видят слабую ссылку. Закрытие окна освобождает очередь,
    // в том числе если оно не дождалось очередного фонового задания.
    _owner: Arc<()>,
}

impl App {
    pub(crate) fn recover_selected(&mut self, ctx: &Context, ids: Vec<String>) {
        if self.shared.restoring.upgrade().is_some() || self.recovery.is_none() {
            return;
        }
        let mut ids: HashSet<_> = ids.into_iter().collect();
        let pending: VecDeque<_> = self
            .shared
            .drafts
            .iter()
            .filter(|draft| ids.remove(&draft.id))
            .cloned()
            .collect();
        if pending.is_empty() {
            return;
        }
        let owner = Arc::new(());
        self.shared.restoring = Arc::downgrade(&owner);
        self.recovering = Some(Batch {
            pending,
            _owner: owner,
        });
        self.is_typing_on = false;
        ctx.request_repaint();
    }

    /// Вызывается между отчётами, в той же очереди, что открытие файлов.
    pub(crate) fn next_draft(&mut self) {
        let Some(batch) = &mut self.recovering else {
            return;
        };
        if let Some(draft) = batch.pending.pop_front() {
            self.restore(draft);
        } else {
            self.recovering = None;
        }
    }

    pub(crate) fn restore(&mut self, draft: Draft) {
        let Some(recovery) = self.recovery.clone() else {
            return;
        };
        let (options, language) = (self.options(), self.window.language);
        let title = Phrase::new("Восстановление", "Recovery");
        self.is_opening = true;
        self.jobs.start(title, None, move || {
            let result = recovery.restore(&draft, &options, language);
            Report::Restored(Box::new(draft), result.map(Box::new))
        });
    }

    pub(crate) fn discard_draft(&mut self, draft: &Draft) {
        // Пока диалог был открыт, другая вкладка могла присоединить этот
        // черновик. Удалять снимок восстановленного документа нельзя.
        if self.shared.restoring.upgrade().is_none()
            && self.shared.drafts.contains(draft)
            && let Some(recovery) = &self.recovery
        {
            match recovery.discard(draft) {
                Ok(()) => self.shared.drafts.retain(|other| other.id != draft.id),
                Err(error) => self.complain(&error.localize(self.window.language)),
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod profile;
