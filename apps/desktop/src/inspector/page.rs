//! Страница PDF: пометки и проверка распознанного текста.

#[cfg(test)]
mod accessibility;
mod annotations;
mod content;
mod headers;
mod image;
mod links;
mod measure;
mod pen;
mod place;
mod polygon;
mod processing;
mod redact;
mod shapes;
mod words;

use egui::{ComboBox, RichText, TextEdit, Ui};
use ro_i18n::{Language, tr};
use ro_pdf::{Annotation, AnnotationId, AnnotationKind, OcrLayer, PdfSession};
use ro_pdf_view::{BlankTool, PdfView};
use ro_session::DocumentId;
use ro_shell::{Action, Command};
use ro_view_kit::{Icon, Kit, illustrated};

use super::heading;
use crate::request::Request;

/// Документ, страница и пометка: в разных файлах номера пометок совпадают.
type Mark = (DocumentId, usize, AnnotationId);

/// Текст заметки, который ещё не записан в документ.
#[derive(Default)]
pub struct Page {
    note: Option<(Mark, String)>,
    annotations: annotations::List,
    headers: headers::Headers,
    processing: processing::Processing,
    redact: redact::Find,
    links: links::Links,
    direction: ro_pdf_view::shapes::Direction,
    content: content::Content,
    words: words::Words,
    /// Поставить курсор в поле текста: надпись только что добавили.
    wants_focus: bool,
}

fn fill(ui: &mut Ui, language: Language, view: &mut PdfView, output: &mut Vec<Request>) -> bool {
    heading(ui, language.pick("Заполнить бланк", "Fill in a form"));
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().button_padding.x = 5.;
        ui.spacing_mut().item_spacing.x = 4.;
        for (tool, icon, label) in [
            (BlankTool::Text, Icon::Text, language.pick("Текст", "Text")),
            (
                BlankTool::Check,
                Icon::Check,
                language.pick("Галочка", "Check mark"),
            ),
            (
                BlankTool::Cross,
                Icon::Close,
                language.pick("Крестик", "Cross"),
            ),
        ] {
            let selected = view.blank_tool == Some(tool);
            if ui
                .add(illustrated(icon, label).selected(selected))
                .clicked()
            {
                view.blank_tool = (!selected).then_some(tool);
                output.push(Request::FocusDocument);
            }
        }
    });
    if let Some(tool) = view.blank_tool {
        ui.label(if tool == BlankTool::Text {
            language.pick(
                "Щёлкните на строке. Enter сохраняет надпись, Esc отменяет ввод.",
                "Click a line. Enter saves the text, Esc cancels typing.",
            )
        } else {
            language.pick(
                "Щёлкните в квадрате на бланке. Для каждой отметки доступна отмена.",
                "Click a box on the form. Undo removes one mark at a time.",
            )
        });
        if ui.button(language.pick("Готово", "Done")).clicked() {
            view.blank_tool = None;
            output.push(Request::FocusDocument);
        }
        return true;
    }
    false
}

impl Page {
    /// Набор новой надписи.
    pub(super) fn discussion(
        &mut self,
        ui: &mut Ui,
        language: Language,
        session: &PdfSession,
        output: &mut Vec<Request>,
    ) {
        let selection = session.selection();
        let Ok(page) = session.model().page(selection.page) else {
            return;
        };
        let chosen = selection
            .annotation
            .and_then(|id| page.annotations.iter().find(|mark| mark.id == id));
        if chosen.is_none() {
            ui.weak(language.pick(
                "Выделите область и выберите пометку на верхней панели.",
                "Select an area and choose an annotation above.",
            ));
        }
        let mut preview = image::Preview {
            page,
            view: None,
            editable: session.model().read_only.is_none(),
        };
        self.annotation(
            ui,
            language,
            (session.id(), selection.page),
            chosen,
            &mut preview,
            output,
        );
        self.annotations.show(ui, language, session, output);
    }

    pub fn write_text(&mut self) {
        self.wants_focus = true;
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        kit: &Kit,
        session: &PdfSession,
        mut view: Option<&mut PdfView>,
        ocr: &mut String,
        output: &mut Vec<Request>,
    ) {
        let language = kit.language;
        let selection = session.selection();
        let Ok(page) = session.model().page(selection.page) else {
            return;
        };
        let editable = session.model().read_only.is_none();
        let mut is_content = false;
        if let Some(view) = view.as_deref_mut() {
            is_content = view.is_editing_content();
            if view.review.is_some() {
                review(ui, kit, view, output);
                return;
            }
            if let Some(own) = &mut view.pen {
                pen::pen(ui, language, own);
                if editable && polygon::start(ui, language, &mut view.measurement, output) {
                    view.toggle_pen();
                    if view.is_editing_content() {
                        view.toggle_content(session);
                    }
                    return;
                }
            } else if !is_content {
                if view.measurement.tool() == Some(ro_pdf_view::MeasureTool::Polygon) {
                    polygon::show(ui, kit, session, view, output);
                    return;
                }
                if editable
                    && selection.annotation.is_none()
                    && view.blank_tool.is_none()
                    && view.measurement.tool().is_none()
                {
                    self.processing.show(ui, language, session, view, output);
                    self.redact.show(ui, language, session, output);
                }
                ui.checkbox(&mut view.night_mode, language.pick("Ночной режим чтения", "Night reading mode"))
                    .on_hover_text(language.pick(
                        "Тёмная бумага и светлый текст только на экране. При правке содержимого и рисовании возвращаются исходные цвета.",
                        "Dark paper and light text on screen only. Editing content or drawing restores the original colors.",
                    ));
                if selection.annotation.is_none()
                    && selection.region.is_none()
                    && selection.part.is_none()
                    && view.blank_tool.is_none()
                    && view.measurement.tool().is_none()
                {
                    ui.horizontal_wrapped(|ui| {
                        if ui.add(illustrated(Icon::SplitView, language.pick("Разворот", "Facing pages"))).clicked() {
                            output.push(Request::ReadPdf {spread:true});
                        }
                        if ui.add(illustrated(Icon::Preview, language.pick("Чтение в окне", "Read in window"))).clicked() {
                            output.push(Request::ReadPdfWindow);
                        }
                        if ui.add(illustrated(Icon::Play, language.pick("Показ PDF", "Present PDF"))).on_hover_text(language.pick(
                            "Во весь экран с текущей страницы. Стрелки листают, Esc завершает показ.",
                            "Full screen from this page. Use arrows to navigate and Esc to exit."
                        )).clicked() {
                            output.push(Request::ReadPdf {spread:false});
                        }
                    });
                }
                if editable && view.measurement.tool().is_none() && fill(ui, language, view, output)
                {
                    return;
                }
                if measure::show(ui, kit, session, &mut view.measurement, output) {
                    return;
                }
            }
        }
        let chosen = selection
            .annotation
            .and_then(|id| page.annotations.iter().find(|mark| mark.id == id));
        let place = (session.id(), selection.page);
        let mut preview = image::Preview {
            page,
            view,
            editable,
        };
        self.annotation(ui, language, place, chosen, &mut preview, output);
        self.content
            .show(ui, language, session, &mut preview, output);
        self.links.show(ui, kit, session, output);
        if editable {
            self.headers.show(ui, language, session, output);
        }
        if is_content {
            if selection.part.is_none() && chosen.is_none() {
                let hint = language.pick(
                    "Щёлкните по строке или изображению страницы. Двойной щелчок или Enter открывает набор, Tab переходит к соседнему, Escape заканчивает правку.",
                    "Click a line or an image of the page. Double-click or Enter edits the text, Tab goes to the next one, Escape ends editing.",
                );
                ui.add(egui::Label::new(RichText::new(hint).weak()).wrap());
            }
            return;
        }
        if selection.region.is_some() {
            heading(ui, language.pick("Выделенная область", "Selected region"));
            image::region(ui, language, output);
            if editable {
                languages(ui, language, ocr);
                let name = language.pick("Распознать текст", "Recognize text");
                if ui.add(illustrated(Icon::Recognize, name)).clicked() {
                    output.push(Command::Recognize.into());
                }
            }
        }
        if selection.region.is_some() && editable {
            ui.horizontal_wrapped(|ui| {
                for (name, kind) in [
                    (
                        language.pick("Выделить", "Highlight"),
                        AnnotationKind::Highlight,
                    ),
                    (
                        language.pick("Подчеркнуть", "Underline"),
                        AnnotationKind::Underline,
                    ),
                    (
                        language.pick("Зачеркнуть", "Strike out"),
                        AnnotationKind::Strikeout,
                    ),
                    (language.pick("Рамка", "Frame"), AnnotationKind::Rectangle),
                    (language.pick("Заметка", "Note"), AnnotationKind::Note),
                    (language.pick("Надпись", "Text"), AnnotationKind::TextBox),
                    (
                        language.pick("Отметить к удалению", "Mark for redaction"),
                        AnnotationKind::Redaction,
                    ),
                ] {
                    let icon = crate::bar::symbol::annotation(kind);
                    if ui.add(illustrated(icon, name)).clicked() {
                        output.push(Action::Annotate(kind).into());
                    }
                }
                let name = language.pick("Изображение…", "Image…");
                if ui.add(illustrated(Icon::Image, name)).clicked() {
                    output.push(Command::InsertImage.into());
                }
            });
            if let Some(view) = preview.view {
                shapes::show(
                    ui,
                    kit,
                    session,
                    view.shape_pen(),
                    &mut self.direction,
                    output,
                );
            }
        } else if chosen.is_none() && selection.part.is_none() && selection.region.is_none() {
            if editable && !page.scans().is_empty() {
                heading(ui, language.pick("Скан без текста", "Scan without text"));
                languages(ui, language, ocr);
                let name =
                    language.pick("Распознать весь документ", "Recognize the whole document");
                if ui.add(illustrated(Icon::Recognize, name)).clicked() {
                    output.push(Command::RecognizeAll.into());
                }
            }
            ui.add(
                egui::Label::new(
                    RichText::new(language.pick(
                        "Щёлкните по изображению, чтобы скопировать его. Протяните указатель по странице, чтобы выделить область для ссылки, копирования, пометки или OCR.",
                        "Click an image to copy it. Drag on the page to select an area to link, copy, annotate or recognize.",
                    ))
                    .weak(),
                )
                .wrap(),
            );
        }
        self.annotations.show(ui, language, session, output);
        self.words.show(ui, kit, session, output);
        if !page.ocr.is_empty() {
            heading(ui, language.pick("Распознанный текст", "Recognized text"));
            for layer in &page.ocr {
                ui.add(egui::Label::new(lines(layer)).wrap());
            }
        }
    }

    fn annotation(
        &mut self,
        ui: &mut Ui,
        language: Language,
        (document, page): (DocumentId, usize),
        chosen: Option<&Annotation>,
        preview: &mut image::Preview<'_>,
        output: &mut Vec<Request>,
    ) {
        let editable = preview.editable;
        let Some(mark) = chosen else {
            self.note = None;
            return;
        };
        heading(ui, kind(mark.kind, language));
        if !mark.author.is_empty() {
            ui.weak(&mark.author);
        }
        if mark.kind == AnnotationKind::Stamp {
            ui.push_id((document, page, mark.id), |ui| {
                image::tools(ui, language, preview, mark.rect, output)
            });
        }
        if mark.kind == AnnotationKind::Other || !editable {
            ui.add(egui::Label::new(&mark.contents).wrap());
            return;
        }
        if !mark.has_free_text() {
            ui.add(egui::Label::new(&mark.contents).wrap());
            let reason = language.pick(
                "Надпись сделана в другой программе, поэтому её можно только удалить.",
                "This text was made in another program, so it can only be deleted.",
            );
            ui.add(egui::Label::new(RichText::new(reason).weak()).wrap());
            remove(ui, language, output);
            return;
        }
        pen::style(ui, language, mark, output);
        if mark.kind == AnnotationKind::Redaction {
            let hint = language.pick(
                "Содержимое под отметкой пока на месте. Оно исчезнет только в отдельной копии.",
                "The content under the mark is still there. It disappears only in a separate copy.",
            );
            ui.add(egui::Label::new(RichText::new(hint).weak()).wrap());
            let name = language.pick("Удалить отмеченное безвозвратно…", "Remove marked content…");
            if ui.button(name).clicked() {
                output.push(Command::Redact.into());
            }
        }
        place::show(ui, language, mark, output);
        let place = (document, page, mark.id);
        if self.note.as_ref().is_none_or(|(known, _)| *known != place) {
            self.note = Some((place, mark.contents.clone()));
        }
        let Some((_, text)) = &mut self.note else {
            return;
        };
        let title = match mark.kind {
            AnnotationKind::Stamp => language.pick("Описание изображения", "Image description"),
            AnnotationKind::TextBox => language.pick("Текст надписи", "Text on the page"),
            _ => language.pick("Текст пометки", "Annotation text"),
        };
        // У каждой пометки своё поле. Иначе отмена вернула бы текст, набранный
        // в другой.
        let field = TextEdit::multiline(text)
            .id_salt(place)
            .hint_text(title)
            .desired_width(f32::INFINITY)
            .desired_rows(3);
        let field = ui.add(field).accessible_name(title);
        if std::mem::take(&mut self.wants_focus) {
            field.request_focus();
        }
        // Текст пометки входит в документ сразу, как набор в самом документе.
        if field.changed() && *text != mark.contents {
            output.push(Request::Commit(Action::NoteText(text.clone())));
        } else if !field.has_focus() && !field.lost_focus() {
            // Отмена и повтор меняют текст без участия поля.
            text.clone_from(&mark.contents);
        }
        remove(ui, language, output);
    }
}

fn remove(ui: &mut Ui, language: Language, output: &mut Vec<Request>) {
    let name = language.pick("Удалить пометку", "Delete annotation");
    if ui.button(name).clicked() {
        output.push(Action::Delete.into());
    }
}

fn kind(kind: AnnotationKind, language: Language) -> &'static str {
    match kind {
        AnnotationKind::Highlight => language.pick("Выделение цветом", "Highlight"),
        AnnotationKind::Rectangle => language.pick("Рамка", "Frame"),
        AnnotationKind::Note => language.pick("Заметка", "Note"),
        AnnotationKind::Underline => language.pick("Подчёркивание", "Underline"),
        AnnotationKind::Strikeout => language.pick("Зачёркивание", "Strikeout"),
        AnnotationKind::TextBox => language.pick("Надпись", "Text"),
        AnnotationKind::Ink => language.pick("Рисунок пером", "Pen drawing"),
        AnnotationKind::Stamp => language.pick("Изображение или штамп", "Image or stamp"),
        AnnotationKind::Redaction => language.pick("Отметка к удалению", "Redaction mark"),
        AnnotationKind::Other => language.pick("Пометка другого вида", "Other annotation"),
    }
}

fn languages(ui: &mut Ui, language: Language, ocr: &mut String) {
    let choices = [
        (
            "rus+eng",
            language.pick("Русский и английский", "Russian and English"),
        ),
        ("rus", language.pick("Русский", "Russian")),
        ("eng", language.pick("Английский", "English")),
        (
            ro_ocr::AUTO_LANGUAGES,
            language.pick("Авто (рус/англ)", "Auto (RU/EN)"),
        ),
    ];
    let name = choices.iter().find(|(code, _)| code == ocr);
    let name = name.map_or_else(|| ocr.clone(), |(_, name)| (*name).to_owned());
    ui.horizontal_wrapped(|ui| {
        let title = ui.label(language.pick("Язык скана", "Scan language"));
        ComboBox::from_id_salt("ocr language")
            .selected_text(name)
            .show_ui(ui, |ui| {
                for (code, name) in choices {
                    ui.selectable_value(ocr, code.to_owned(), name);
                }
            })
            .response
            .labelled_by(title.id);
    });
    if ocr.as_str() == ro_ocr::AUTO_LANGUAGES {
        ui.weak(language.pick(
            "Нужны словари rus и eng. Для каждой области выполняется до двух проходов. Если текст смешанный или язык неясен, используются оба словаря.",
            "Requires rus and eng. Each region takes up to two passes. Mixed or uncertain text uses both dictionaries.",
        ));
    }
}

/// Текст слоя по строкам скана.
fn lines(layer: &OcrLayer) -> String {
    let mut output = String::new();
    let mut last = None;
    for word in &layer.words {
        match last {
            Some(line) if line == word.line => output.push(' '),
            Some(_) => output.push('\n'),
            None => {}
        }
        last = Some(word.line);
        output.push_str(&word.text);
    }
    output
}

/// Слова до подтверждения: сомнительные выделены, каждое можно исправить.
fn review(ui: &mut Ui, kit: &Kit, view: &mut PdfView, output: &mut Vec<Request>) {
    let language = kit.language;
    let Some(review) = &mut view.review else {
        return;
    };
    heading(
        ui,
        language.pick("Проверка распознавания", "Check the recognized text"),
    );
    let used = &review.layer.language;
    if !used.is_empty() {
        ui.weak(tr!(
            language,
            "Словари OCR — {used}",
            "OCR dictionaries — {used}"
        ));
    }
    let words = &mut review.layer.words;
    let doubtful = words.iter().filter(|word| word.is_doubtful()).count();
    let count = words.len();
    let text = match count {
        0 => language
            .pick(
                "В области не нашлось текста.",
                "No text was found in the region.",
            )
            .to_owned(),
        _ => tr!(
            language,
            "Слов: {count}, сомнительных: {doubtful}. Исправьте их и добавьте текст в документ.",
            "Words: {count}, doubtful: {doubtful}. Correct them and add the text to the document."
        ),
    };
    ui.add(egui::Label::new(text).wrap());
    let mut is_done = false;
    ui.horizontal(|ui| {
        let accept = illustrated(Icon::Text, language.pick("Добавить текст", "Add the text"));
        if ui.add_enabled(count > 0, accept).clicked() {
            output.push(Request::AcceptOcr(review.page, review.layer.clone()));
            is_done = true;
        }
        if ui.button(language.pick("Отказаться", "Discard")).clicked() {
            is_done = true;
        }
    });
    ui.add_space(6.0);
    for (index, word) in review.layer.words.iter_mut().enumerate() {
        let is_chosen = review.word == Some(index);
        ui.horizontal(|ui| {
            let color = match word.is_doubtful() {
                true => kit.colors.warning,
                false => kit.colors.text,
            };
            let field = ro_view_kit::singleline(&mut word.text)
                .text_color(color)
                .desired_width(130.0);
            let field = ui.add(field);
            ui.ctx().accesskit_node_builder(field.id, |node| {
                let number = index + 1;
                node.set_label(tr!(
                    language,
                    "Распознанное слово {number} из {count}",
                    "Recognized word {number} of {count}"
                ));
            });
            if field.changed() {
                word.corrected = true;
            }
            if field.gained_focus() {
                review.word = Some(index);
            } else if is_chosen && !field.has_focus() {
                // Слово выбрали щелчком на странице.
                field.scroll_to_me(None);
            }
            if is_chosen && !field.has_focus() {
                let stroke = egui::Stroke::new(1.5, kit.colors.focus);
                let corners = ui.visuals().widgets.inactive.corner_radius;
                ui.painter()
                    .rect_stroke(field.rect, corners, stroke, egui::StrokeKind::Inside);
            }
            let confidence = match word.corrected {
                true => language.pick("исправлено", "corrected").to_owned(),
                false => format!("{} %", word.confidence.round()),
            };
            ui.label(RichText::new(confidence).color(color).small());
        });
    }
    if is_done {
        view.review = None;
        output.push(Request::FocusDocument);
    }
}
