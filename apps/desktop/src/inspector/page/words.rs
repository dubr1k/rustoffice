//! Сомнительные слова распознанного текста, который уже вошёл в документ.

use egui::Ui;
use ro_i18n::tr;
use ro_pdf::{Destination, LinkTarget, PdfSession};
use ro_session::DocumentId;
use ro_shell::Action;
use ro_view_kit::Kit;

use crate::inspector::heading;
use crate::request::Request;

/// Больше слов на панели не проверить.
const MAX_WORDS: usize = 200;

/// Набор одного слова.
#[derive(Default)]
pub struct Words {
    typed: Option<((DocumentId, [usize; 3]), String)>,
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
        let doubtful = words.filter(|(_, word)| word.is_doubtful());
        let doubtful: Vec<_> = doubtful.collect();
        let next = model.next_doubt(page).filter(|next| *next != page);
        if model.read_only.is_some() || doubtful.is_empty() && next.is_none() {
            return;
        }
        let title = language.pick("Сомнительные слова", "Doubtful words");
        heading(ui, title);
        for (place, word) in doubtful.iter().take(MAX_WORDS) {
            let key = (session.id(), *place);
            let typed = self.typed.as_ref().filter(|(known, _)| *known == key);
            let mut text = typed.map_or_else(|| word.text.clone(), |(_, text)| text.clone());
            ui.horizontal(|ui| {
                let field = ro_view_kit::singleline(&mut text)
                    .id_salt(key)
                    .text_color(kit.colors.warning)
                    .desired_width(130.0);
                let field = ui.add(field);
                let known = &word.text;
                ui.ctx().accesskit_node_builder(field.id, |node| {
                    node.set_label(tr!(
                        language,
                        "Сомнительное слово «{known}»",
                        "Doubtful word “{known}”"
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
                    if !text.is_empty() {
                        output.push(Request::Commit(Action::OcrWord(*place, text.to_owned())));
                    }
                }
            });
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
