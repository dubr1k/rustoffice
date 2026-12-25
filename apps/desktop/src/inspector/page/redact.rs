//! Поиск не удаляет данных. Удаление выполняется отдельно, после просмотра отметок.
use crate::request::Request;
use egui::Ui;
use ro_i18n::{Language, Localize, tr};
use ro_pdf::PdfSession;
use ro_session::{DocumentId, Revision};
use ro_shell::{Action, actions::PageAction};
use ro_view_kit::{Icon, illustrated};

#[derive(Default)]
pub(super) struct Find {
    source: Option<(DocumentId, Revision)>,
    text: String,
    result: Option<Result<(usize, String), String>>,
}

impl Find {
    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        l: Language,
        session: &PdfSession,
        out: &mut Vec<Request>,
    ) {
        let key = (session.id(), session.revision());
        if self.source != Some(key) {
            *self = Self {
                source: Some(key),
                ..Self::default()
            };
        }
        let title = l.pick("Отметить данные по поиску", "Mark matches for redaction");
        ui.push_id(("pdf redact", session.id()), |ui| {
            ui.collapsing(title, |ui| self.search(ui, l, session, out));
        });
    }

    fn search(&mut self, ui: &mut Ui, l: Language, session: &PdfSession, out: &mut Vec<Request>) {
        ui.weak(l.pick(
                "Будут отмечены целые строки и отдельные слова OCR. Поиск учитывает регистр. Текст на рисунках без OCR не виден.",
                "Marks entire lines and individual OCR words. Case-sensitive. Images without OCR are not searched.",
            ));
        let label = ui.label(l.pick("Найти в документе", "Find in document"));
        if ui
            .add(
                ro_view_kit::singleline(&mut self.text)
                    .char_limit(256)
                    .desired_width(f32::INFINITY),
            )
            .labelled_by(label.id)
            .changed()
        {
            self.result = None;
        }
        if ui
            .add_enabled(
                !self.text.trim().is_empty(),
                illustrated(
                    Icon::Search,
                    l.pick("Проверить совпадения", "Check matches"),
                ),
            )
            .clicked()
        {
            self.result = Some(
                session
                    .model()
                    .lines_to_mark(&self.text)
                    .map(|hits| {
                        let mut pages = hits.iter().map(|(page, _)| page + 1).collect::<Vec<_>>();
                        pages.dedup();
                        let mut list = pages
                            .iter()
                            .take(15)
                            .map(usize::to_string)
                            .collect::<Vec<_>>()
                            .join(", ");
                        if pages.len() > 15 {
                            list.push('…');
                        }
                        (hits.len(), list)
                    })
                    .map_err(|error| error.localize(l)),
            );
        }
        match &self.result {
            Some(Ok((0, _))) => {
                ui.label(l.pick("Совпадений нет", "No matches"));
            }
            Some(Ok((count, pages))) => {
                ui.label(tr!(
                    l,
                    "Областей — {count}. Страницы {pages}",
                    "Regions — {count}. Pages {pages}"
                ));
                if ui
                    .add(illustrated(
                        Icon::Redact,
                        l.pick("Отметить для проверки", "Mark for review"),
                    ))
                    .clicked()
                {
                    out.push(
                        Action::from(PageAction::MarkLines(std::mem::take(&mut self.text))).into(),
                    );
                    self.result = None;
                }
            }
            Some(Err(message)) => {
                ui.colored_label(ui.visuals().error_fg_color, message);
            }
            None => {}
        }
    }
}
