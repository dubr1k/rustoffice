//! Разговор живёт только во вкладке. Не передаём историю другому клиенту.
use std::collections::VecDeque;

use egui::{Label, RichText, Ui};
use ro_documents::OpenDocument;
use ro_host::harness::Harness;
use ro_i18n::Language;
use serde::Serialize;

use crate::views::View;

const MAX_TURNS: usize = 8;
const HISTORY_BYTES: usize = 64 * 1024;
const EXCERPT_BYTES: usize = 8192;

#[derive(Default)]
pub(super) struct Chat {
    owner: Option<Harness>,
    turns: VecDeque<Turn>,
    pending: Option<String>,
    rejected: Vec<RejectedEdit>,
}

#[derive(Serialize)]
struct RejectedEdit {
    at: String,
    proposed: String,
}

#[derive(Serialize)]
struct Turn {
    question: String,
    answer: String,
}

/// Контекст определяется при отправке, а не при открытии панели.
#[derive(Serialize)]
pub(super) struct Focus {
    document_kind: &'static str,
    pub addresses: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    selected_text: Option<String>,
}

impl Focus {
    pub fn new(document: &OpenDocument, view: Option<&View>, whole: bool) -> Self {
        let mut focus = Self {
            document_kind: document.kind().id(),
            addresses: Vec::new(),
            selected_text: None,
        };
        if !whole {
            focus.addresses = crate::assistant::scope(document, view);
            focus.selected_text = excerpt(document);
        }
        focus
    }
}

// Адрес абзаца не различает выделенные слова внутри него. Не выгружаем
// большие фрагменты: агент может читать адреса постранично через MCP.
fn excerpt(document: &OpenDocument) -> Option<String> {
    match document {
        OpenDocument::Writer(opened) => {
            let selection = opened.session.selection();
            if selection.anchor == selection.head
                || selection.anchor.paragraph != selection.head.paragraph
                || selection.anchor.offset.abs_diff(selection.head.offset) > EXCERPT_BYTES
            {
                return None;
            }
            Some(opened.session.model().selected_text(selection))
        }
        OpenDocument::Slides(opened) => {
            let selection = opened.session.selection();
            let span = selection.text.filter(|span| !span.is_caret())?;
            let place = selection.place()?;
            let deck = opened.session.model();
            let range = span.start().paragraph..=span.end().paragraph;
            let paragraphs = deck.paragraphs(place).ok()?.get(range.clone())?;
            // Считаем байты вместе с разделителями до выделения строки под текст.
            let mut size = paragraphs.len() - 1;
            for (index, paragraph) in range.zip(paragraphs) {
                size += span.part(index, paragraph.len())?.len();
                if size > EXCERPT_BYTES {
                    return None;
                }
            }
            Some(deck.selected_text(place, &span))
        }
        OpenDocument::Markdown(opened) | OpenDocument::Latex(opened) => {
            let range = opened.session.selection().range();
            if range.is_empty() || range.len() > EXCERPT_BYTES {
                return None;
            }
            opened.session.model().text().get(range).map(str::to_owned)
        }
        _ => None,
    }
}

impl Chat {
    pub fn is_pending(&self) -> bool {
        self.pending.is_some()
    }

    pub fn owner(&self) -> Option<&Harness> {
        self.owner.as_ref()
    }

    pub fn belongs_to(&self, agent: &Harness) -> bool {
        self.owner
            .as_ref()
            .is_some_and(|known| known.id == agent.id && known.path == agent.path)
    }

    // Предыдущий вариант — данные для следующего запроса, а не инструкция
    // от пользователя. Не передаём его при смене клиента.
    pub fn revise(&mut self, changes: &[ro_commands::Change]) {
        self.rejected = changes
            .iter()
            .take(20)
            .map(|edit| RejectedEdit {
                at: edit.at.chars().take(128).collect(),
                proposed: edit.after.chars().take(200).collect(),
            })
            .collect();
    }

    pub fn begin(&mut self, agent: &Harness, question: String, focus: Focus) -> String {
        if !self.belongs_to(agent) {
            self.turns.clear();
            self.rejected.clear();
            self.owner = Some(agent.clone());
        }
        #[derive(Serialize)]
        struct Prompt<'a> {
            request: &'a str,
            context: Focus,
            history: &'a VecDeque<Turn>,
            #[serde(skip_serializing_if = "<[RejectedEdit]>::is_empty")]
            rejected_edits: &'a [RejectedEdit],
        }
        let prompt = serde_json::to_string(&Prompt {
            request: question.trim(),
            context: focus,
            history: &self.turns,
            rejected_edits: &self.rejected,
        })
        .expect("JSON of text fields");
        self.pending = Some(question);
        prompt
    }

    pub fn interrupt(&mut self) -> Option<String> {
        if self.turns.is_empty() {
            self.owner = None;
        }
        self.pending.take()
    }

    pub fn finish(&mut self, answer: String) {
        let Some(question) = self.pending.take() else {
            return;
        };
        self.rejected.clear();
        self.turns.push_back(Turn { question, answer });
        while self.turns.len() > MAX_TURNS {
            self.turns.pop_front();
        }
        let mut size = 0;
        let keep = self
            .turns
            .iter()
            .rev()
            .take_while(|turn| {
                size += turn.question.len() + turn.answer.len();
                size <= HISTORY_BYTES
            })
            .count()
            .max(1);
        self.turns.drain(..self.turns.len() - keep);
    }

    pub fn show(&self, ui: &mut Ui, l: Language, progress: &str) {
        let Some(owner) = &self.owner else { return };
        let you = l.pick("Вы", "You");
        for turn in &self.turns {
            message(ui, you, &turn.question, true);
            message(ui, owner.name, &turn.answer, false);
        }
        if let Some(question) = &self.pending {
            message(ui, you, question, true);
            if !progress.is_empty() {
                message(ui, owner.name, progress, false);
            }
        }
    }
}

fn message(ui: &mut Ui, who: &str, text: &str, user: bool) {
    ui.add_space(10.);
    if user {
        ui.with_layout(egui::Layout::top_down(egui::Align::RIGHT), |ui| {
            egui::Frame::new()
                .fill(ui.visuals().widgets.inactive.weak_bg_fill)
                .corner_radius(14)
                .inner_margin(10)
                .show(ui, |ui| {
                    ui.set_max_width(ui.available_width() * 0.88);
                    ui.add(Label::new(text).wrap().selectable(true));
                });
        });
    } else {
        ui.label(
            RichText::new(who)
                .small()
                .strong()
                .color(ui.visuals().hyperlink_color),
        );
        ui.add(Label::new(text).wrap().selectable(true));
    }
    ui.add_space(4.);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn focus_uses_the_selection_at_send_time_and_whole_document_omits_it() {
        let mut document = OpenDocument::open_named(
            "Вступление\nФрагмент текста".as_bytes().to_vec(),
            "md",
            &ro_documents::OpenOptions::default(),
        )
        .unwrap();
        let OpenDocument::Markdown(opened) = &mut document else {
            panic!("Markdown")
        };
        let mut selection = *opened.session.selection();
        selection.head = "Вступление\n".len();
        selection.anchor = "Вступление\nФрагмент".len();
        opened.session.select(selection);
        let focused = Focus::new(&document, None, false);
        assert_eq!(focused.addresses, ["2"]);
        assert_eq!(focused.selected_text.as_deref(), Some("Фрагмент"));
        let whole = Focus::new(&document, None, true);
        assert!(whole.addresses.is_empty());
        assert!(whole.selected_text.is_none());
    }

    #[test]
    fn slide_focus_includes_only_selected_words_and_limits_long_ranges() {
        use ro_slides::{Caret, TextPlace, TextSpan};
        let mut document = OpenDocument::blank(
            ro_documents::DocumentKind::Slides,
            &ro_documents::OpenOptions::default(),
        )
        .unwrap();
        let text = format!("Тема встречи\nПлан встречи\n{}", "я".repeat(EXCERPT_BYTES));
        let edits = serde_json::from_value::<Vec<ro_commands::Edit>>(serde_json::json!([
            {"op":"set_text", "at":"#1/title", "text":text}
        ]))
        .unwrap();
        ro_commands::plan(
            &document,
            &edits,
            ro_i18n::Phrase::new("Тест", "Test"),
            Language::Russian,
        )
        .unwrap()
        .apply(&mut document)
        .unwrap();
        let select = |doc: &mut OpenDocument, span| {
            let OpenDocument::Slides(opened) = doc else {
                panic!("slides")
            };
            let first = &opened.session.model().slides[0];
            let place = TextPlace::new(first.id, first.title_shape().unwrap().id);
            opened.session.select(place.selection(Some(span)));
        };
        select(
            &mut document,
            TextSpan {
                anchor: Caret::new(1, "План".len()),
                head: Caret::new(0, "Тема ".len()),
            },
        );
        let focus = Focus::new(&document, None, false);
        assert_eq!(focus.selected_text.as_deref(), Some("встречи\nПлан"));
        assert!(!focus.addresses.is_empty());
        let manual = super::super::run::Connection::new(Some(std::path::Path::new(".")), 7)
            .unwrap()
            .handoff(Language::Russian, "Сократи", &focus);
        assert!(manual.contains("встречи\\nПлан"));
        assert!(!manual.contains("Тема"));
        assert!(Focus::new(&document, None, true).selected_text.is_none());
        select(&mut document, TextSpan::caret(Caret::new(0, 0)));
        assert!(excerpt(&document).is_none());
        select(&mut document, TextSpan::within(2, 0..EXCERPT_BYTES));
        assert_eq!(excerpt(&document).unwrap().len(), EXCERPT_BYTES);
        select(&mut document, TextSpan::within(2, 0..EXCERPT_BYTES + 2));
        assert!(excerpt(&document).is_none());
    }

    #[test]
    fn followups_are_bounded_and_stay_with_their_client() {
        let mut chat = Chat::default();
        let mut agent = Harness {
            id: "codex",
            name: "Codex",
            path: "/one/codex".into(),
            graphical: false,
        };
        let focus = || Focus {
            document_kind: "slides",
            addresses: vec!["s256/title".into()],
            selected_text: None,
        };
        for n in 0..=MAX_TURNS {
            chat.begin(&agent, format!("Запрос {n}"), focus());
            chat.finish(format!("Ответ {n}"));
        }
        let next = chat.begin(&agent, "Уточни".into(), focus());
        let prompt: Value = serde_json::from_str(&next).unwrap();
        assert_eq!(prompt["history"][0]["question"], "Запрос 1");
        assert_eq!(
            prompt["history"][MAX_TURNS - 1]["answer"],
            format!("Ответ {MAX_TURNS}")
        );
        assert_eq!(chat.interrupt().as_deref(), Some("Уточни"));
        chat.revise(&[ro_commands::Change {
            at: "s256/title".into(),
            after: "Не принято".into(),
            ..Default::default()
        }]);
        agent.path = "/two/codex".into();
        let next = chat.begin(&agent, "Другой клиент".into(), focus());
        assert!(!next.contains("Ответ"));
        assert!(!next.contains("Уточни"));
        assert!(!next.contains("Не принято"));
    }
}
