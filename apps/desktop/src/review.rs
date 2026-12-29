//! Запись исправлений в окне: подпись и вид без пометок.

mod settings;
mod tools;
use ro_comments::Signature;
use ro_documents::{OpenDocument, zoned_stamp};
use ro_shell::{Action, Tab};
use ro_writer::ReviewView;
pub(crate) use settings::Settings;

use crate::app::App;
use crate::views::View;

/// Сообщает документу, чем подписывать исправления. Время нужно с точностью до
/// минуты, как в Word.
pub fn sign(tab: &mut Tab, author: &str) {
    let OpenDocument::Writer(opened) = &mut tab.document else {
        return;
    };
    let session = &mut opened.session;
    if !session.model().tracks_changes {
        return;
    }
    let mut created = zoned_stamp(ro_host::utc_offset_minutes());
    if created.is_char_boundary(17) && created.len() >= 19 {
        created.replace_range(17..19, "00");
    }
    let signature = Signature::new(author, created);
    if session.model().reviewer != signature {
        session.brief(|document| document.reviewer = signature);
    }
}

impl App {
    pub(crate) fn review(&mut self, kind: ReviewView) {
        let id = self.window.active_id();
        let view = id.and_then(|id| self.views.get_mut(&id));
        if let Some(View::Writer(view)) = view {
            view.review = kind;
            self.wants_focus = true;
        }
    }

    /// Правка меняет сам документ, поэтому возвращает вид с пометками.
    pub(crate) fn show_markup_for(&mut self, action: &Action) {
        let keeps_view = matches!(
            action,
            Action::SelectAll | Action::Undo | Action::Redo | Action::ToggleTracking
        );
        if !keeps_view {
            let id = self.window.active_id();
            if let Some(View::Writer(view)) = id.and_then(|id| self.views.get_mut(&id)) {
                view.show_markup();
            }
        }
    }
}
