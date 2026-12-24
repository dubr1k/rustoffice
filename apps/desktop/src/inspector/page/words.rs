//! Проверка сомнительных слов и корректура выделенной области скана.

use egui::Ui;
use ro_i18n::tr;
use ro_pdf::{Destination, LinkTarget, PdfSession};
use ro_session::{DocumentId, Revision};
use ro_shell::Action;
use ro_view_kit::Kit;

use crate::inspector::heading;
use crate::request::Request;

/// Больше слов на панели не проверить.
const MAX_WORDS: usize = 200;

type WordKey = (DocumentId, Revision, [usize; 3]);

/// Набор одного слова.
#[derive(Default)]
pub struct Words {
    typed: Option<(WordKey, String)>,
}

impl Words {
    pub fn show(
        &mut self,
        ui: &mut Ui,
        kit: &Kit,
        session: &PdfSession,
        output: &mut Vec<Request>,
    ) {
        let (language, model) = (kit.language, session.model());
        let page = session.selection().page;
        let layers = model.pages[page].ocr.iter().enumerate();
        let words = layers.flat_map(|(layer, content)| {
            let words = content.words.iter().enumerate();
            words.map(move |(word, known)| ([page, layer, word], known))
        });
        let area = session.selection().region;
        let mut selected = words
            .enumerate()
            .filter(|(_, (_, word))| match area {
                Some(rect) => rect.intersects(&word.rect),
                None => word.is_doubtful(),
            })
            .peekable();
        let next = model.next_doubt(page).filter(|next| *next != page);
        if model.read_only.is_some() {
            return;
        }
        if selected.peek().is_none() && next.is_none() {
            if area.is_none() && !model.pages[page].ocr.is_empty() {
                ui.weak(language.pick(
                    "Для исправления слова выделите его на скане.",
                    "Select a word on the scan to correct it.",
                ));
            }
            return;
        }
        let title = match area {
            Some(_) => language.pick("Распознанные слова", "Recognized words"),
            None => language.pick("Сомнительные слова", "Doubtful words"),
        };
        heading(ui, title);
        if model.is_signed {
            ui.colored_label(
                kit.colors.warning,
                language.pick(
                    "После исправления подпись не будет подтверждать копию.",
                    "The signature will not cover the corrected copy.",
                ),
            );
        }
        for (index, (place, word)) in selected.by_ref().take(MAX_WORDS) {
            let number = index + 1;
            let key = (session.id(), session.revision(), place);
            let typed = self.typed.as_ref().filter(|(known, _)| *known == key);
            let mut text = typed.map_or_else(|| word.text.clone(), |(_, text)| text.clone());
            ui.horizontal(|ui| {
                let field = ro_view_kit::singleline(&mut text)
                    .id_salt(key)
                    .desired_width(130.0);
                let field = if word.is_doubtful() {
                    field.text_color(kit.colors.warning)
                } else {
                    field
                };
                let field = ui.add(field);
                let known = &word.text;
                ui.ctx().accesskit_node_builder(field.id, |node| {
                    node.set_label(tr!(
                        language,
                        "Распознанное слово {number} «{known}»",
                        "Recognized word {number} “{known}”"
                    ));
                });
                if field.changed() {
                    self.typed = Some((key, text.clone()));
                }
                let is_right = ui.button(language.pick("Верно", "Correct")).clicked();
                let is_typed = self.typed.as_ref().is_some_and(|(known, _)| *known == key);
                if is_right || field.lost_focus() && is_typed {
                    self.typed = None;
                    let text = text.trim();
                    if !text.is_empty() && (text != known.as_str() || !word.corrected) {
                        output.push(Request::Commit(Action::OcrWord(place, text.to_owned())));
                    }
                }
            });
        }
        if selected.peek().is_some() {
            ui.weak(language.pick(
                "Показаны первые 200 слов. Выделите меньшую область.",
                "Showing the first 200 words. Select a smaller area.",
            ));
        }
        if let Some(next) = next {
            let number = next + 1;
            let name = tr!(language, "К странице {number}", "Go to page {number}");
            if ui.button(name).clicked() {
                let place = Destination::new(&model.pages[next], None);
                output.push(Request::GoTo(LinkTarget::Place(place)));
            }
        }
    }
}
