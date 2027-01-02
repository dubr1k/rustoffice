//! Правая панель: свойства выделения.

pub(crate) mod cells;
pub(crate) mod chart;
pub(crate) mod chart_table;
mod comments;
pub(crate) mod crop;
pub(crate) mod diagram;
mod discussion;
mod effects;
mod equation;
mod figure;
mod latex;
mod look;
mod page;
pub(crate) mod slides;
mod source;
pub(crate) mod text;

use egui::{RichText, ScrollArea, Ui};
use ro_documents::OpenDocument;
use ro_i18n::{Language, tr};
use ro_session::DocumentId;
use ro_shell::{Tab, actions};
use ro_view_kit::Kit;
use ro_writer::{ProtectionMode, WriterSession};

use crate::request::Request;
use crate::views::View;

pub(crate) use chart::kind_title;

/// Настройки окна, которые правят прямо в панели.
pub struct Kept<'a> {
    pub writer_counts: crate::word_count::Counters,
    /// Языки распознавания.
    pub ocr: &'a mut String,
    /// Подписи и штампы текущего запуска.
    pub stamps: &'a mut crate::stamps::Stamps,
    /// Имя автора примечаний.
    pub author: &'a str,
    /// Проект LaTeX этой вкладки.
    pub paper: Option<&'a ro_latex_files::Tree>,
    /// Последняя сборка страниц LaTeX.
    pub pages: Option<&'a crate::typesetting::Known>,
}

/// Правки в полях панели до подтверждения.
#[derive(Default)]
pub struct Inspector {
    link: text::LinkEditor,
    bookmark: text::BookmarkEditor,
    reference: text::ReferenceEditor,
    index: text::IndexEditor,
    sources: text::SourceEditor,
    mailing: text::MailingEditor,
    protection: text::ProtectionEditor,
    control: text::ControlEditor,
    note: text::NoteEditor,
    style: text::StyleEditor,
    page: page::Page,
    equation: equation::Editor,
    comments: std::collections::HashMap<DocumentId, comments::Editor>,
    cells: cells::State,
    shows: slides::Shows,
    motion: bool,
}

impl Inspector {
    /// Есть ли в документе формула, новую запись которой ещё не дописали.
    pub fn is_unfinished(&self, session: &WriterSession) -> bool {
        self.equation.is_unfinished(session)
    }

    /// Есть ли сноска, которую набрали, но не вставили.
    pub fn has_note(&self, document: DocumentId) -> bool {
        self.note.is_unfinished(document)
    }

    /// Есть ли примечание, которое набрали, но не отправили.
    pub fn has_comment(&self, document: DocumentId) -> bool {
        self.comments
            .get(&document)
            .is_some_and(comments::Editor::is_unfinished)
    }

    /// Ставит курсор в поле с адресом ссылки.
    pub fn edit_link(&mut self, is_book: bool) {
        match is_book {
            true => self.cells.edit_link(),
            false => self.link.focus(),
        }
    }

    /// Ставит курсор в поле с именем новой закладки.
    pub fn edit_bookmark(&mut self) {
        self.bookmark.focus();
    }

    /// Открывает список мест для перекрёстной ссылки.
    pub fn edit_reference(&mut self) {
        self.reference.open();
    }

    /// Открывает отметки предметного указателя.
    pub fn edit_index(&mut self) {
        self.index.open();
    }

    /// Открывает рассылку.
    pub fn edit_mailing(&mut self) {
        self.mailing.open();
    }

    /// Открывает ограничение правки.
    pub fn edit_protection(&mut self) {
        self.protection.open();
    }

    pub fn set_recipients(&mut self, recipients: std::sync::Arc<crate::mailing::Recipients>) {
        self.mailing.set(recipients);
    }

    /// Открывает источники литературы.
    pub fn edit_sources(&mut self) {
        self.sources.open();
    }

    /// Ставит курсор в поле с текстом новой надписи PDF.
    pub fn write_text(&mut self) {
        self.page.write_text();
    }

    /// Открывает поле с текстом сноски. `None` — сноска у курсора.
    pub fn edit_note(&mut self, kind: Option<ro_writer::NoteKind>) {
        self.note.open(kind);
    }

    /// Открывает поле новой формулы.
    pub fn insert_equation(&mut self, document: DocumentId) {
        self.equation.open(document);
    }

    /// Открывает поле с именем нового стиля.
    pub fn new_style(&mut self) {
        self.style.open_new();
    }

    /// Открывает условие отбора для столбца активной ячейки.
    pub fn filter_rule(&mut self) {
        self.cells.filter_rule();
    }

    /// Открывает подбор параметра и сценарии.
    pub fn what_if(&mut self) {
        self.cells.what_if();
    }

    /// Открывает настройку показа.
    pub fn set_up_show(&mut self) {
        self.shows.open();
    }

    /// Открывает вкладку анимации на панели свойств презентации.
    pub fn open_motion(&mut self) {
        self.motion = true;
    }

    /// Открывает раздел внешних данных.
    pub fn external_data(&mut self) {
        self.cells.external_data();
    }

    /// Открывает запросы или модель данных.
    pub fn analysis(&mut self, is_model: bool) {
        self.cells.analysis.open(is_model);
    }

    pub(crate) fn range_ready(&mut self, ready: cells::transform::Ready) {
        self.cells.transform.receive(ready);
    }

    pub(crate) fn range_job_failed(&mut self, title: ro_i18n::Phrase) {
        self.cells.transform.job_failed(title);
        self.cells.analysis.job_failed(title);
    }

    /// Ответ расчёта запросов. Готовую правку применяет окно.
    pub(crate) fn analyzed(
        &mut self,
        done: cells::analysis::Done,
    ) -> Option<(ro_shell::Target, Box<ro_sheets::SheetsTransaction>, String)> {
        self.cells.analysis.receive(done)
    }

    /// Ставит курсор в раздел защиты листа.
    pub fn protect_sheet(&mut self) {
        self.cells.protect_sheet();
    }

    /// Открывает поле нового примечания.
    pub fn add_comment(&mut self, document: DocumentId) {
        self.comments.entry(document).or_default().open();
    }

    /// Забывает недописанное в закрытом документе.
    pub fn forget(&mut self, document: DocumentId) {
        self.equation.forget(document);
        self.note.forget(document);
        self.comments.remove(&document);
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        kit: &mut Kit,
        tab: &Tab,
        view: Option<&mut View>,
        kept: Kept<'_>,
        output: &mut Vec<Request>,
    ) {
        let comments = self.comments.entry(tab.document.id()).or_default();
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if let Some(reason) = tab.document.read_only() {
                    let language = kit.language;
                    let title = language.pick("Только чтение", "Read only");
                    ui.label(RichText::new(title).strong().color(kit.colors.warning));
                    ui.label(reason.get(language));
                    ui.add_space(8.0);
                }
                source::show(ui, kit, tab, output);
                let state = actions::state(&tab.document);
                match &tab.document {
                    OpenDocument::Writer(opened) => {
                        let mode = opened.session.model().protection.as_ref();
                        let mode = mode.map(|protection| protection.mode);
                        let editable = mode.is_none();
                        let discusses = matches!(
                            mode,
                            None | Some(ProtectionMode::Comments | ProtectionMode::TrackedChanges)
                        );
                        let source = match &view {
                            Some(View::Writer(v)) => v.statistics_source(&opened.session).1,
                            _ => &opened.session,
                        };
                        if let Some(stats) = kept.writer_counts.selection(ui.ctx(), source) {
                            text::selection_size(ui, kit.language, stats.characters);
                        }
                        self.protection.show(ui, kit, &opened.session, output);
                        self.equation
                            .show(ui, kit, &opened.session, editable, output);
                        if editable || mode == Some(ProtectionMode::Forms) {
                            self.control.show(ui, kit, &opened.session, output);
                        }
                        if editable {
                            self.bookmark.show(ui, kit, &opened.session, output);
                            self.reference.show(ui, kit, &opened.session, output);
                            self.index.show(ui, kit, &opened.session, output);
                            self.sources.show(ui, kit, &opened.session, output);
                            self.mailing.show(ui, kit, &opened.session, output);
                            self.note.show(ui, kit, &opened.session, output);
                        }
                        self.style.show(ui, kit, &opened.session, editable, output);
                        if editable {
                            text::writer(ui, kit, &opened.session, &state, output);
                            self.link.show(ui, kit, &opened.session, output);
                        }
                        text::comments(
                            ui,
                            kit,
                            &opened.session,
                            comments,
                            (kept.author, discusses),
                            output,
                        );
                    }
                    OpenDocument::Sheets(opened) => {
                        let picked = match &view {
                            Some(View::Sheets(view)) => cells::Picked {
                                chart: view.picked_chart(),
                                figure: view.picked_figure(),
                                slicer: view.picked_slicer(),
                            },
                            _ => cells::Picked::default(),
                        };
                        let session = &opened.session;
                        cells::show(ui, kit, (session, picked), &mut self.cells, output);
                        let editable = tab.document.read_only().is_none();
                        cells::comments(
                            ui,
                            kit,
                            &opened.session,
                            comments,
                            (kept.author, editable),
                            output,
                        );
                    }
                    OpenDocument::Slides(opened) => {
                        let editable = tab.document.read_only().is_none();
                        slides::show(
                            ui,
                            kit,
                            (&tab.document, &opened.session),
                            editable,
                            &state,
                            slides::Desk {
                                view,
                                comments,
                                author: kept.author,
                                shows: &mut self.shows,
                                motion: &mut self.motion,
                            },
                            output,
                        );
                    }
                    OpenDocument::Markdown(opened) => text::markdown(ui, kit, &opened.session),
                    OpenDocument::Latex(opened) => {
                        text::markdown(ui, kit, &opened.session);
                        latex::show(ui, kit, kept.paper, output);
                        latex::built(ui, kit, kept.pages, output);
                    }
                    OpenDocument::Pdf(opened) => {
                        let view = view.and_then(View::pdf_mut);
                        kept.stamps
                            .show(ui, kit.language, tab, view.as_deref(), output);
                        self.page
                            .show(ui, kit, &opened.session, view, kept.ocr, output);
                    }
                }
                notes(ui, kit, &tab.document);
                ui.add_space(12.0);
            });
    }
}

fn heading(ui: &mut Ui, title: &str) {
    ui.add_space(5.);
    ui.separator();
    ui.add_space(3.);
    ui.label(RichText::new(title).size(14.).strong());
    ui.add_space(3.);
}

/// Строка «название — значение».
fn row(ui: &mut Ui, name: &str, value: &str) {
    ui.label(RichText::new(name).weak());
    ui.add(egui::Label::new(value).wrap());
    ui.end_row();
}

fn grid(ui: &mut Ui, id: &str, content: impl FnOnce(&mut Ui)) {
    egui::Grid::new(id)
        .num_columns(2)
        .spacing([12.0, 6.0])
        .show(ui, content);
}

/// Кто подписал открытый файл и что с ним стало. Доверие к сертификату не
/// проверяется, и об этом сказано рядом с именем.
fn signature(known: &ro_pdf::Signature, language: Language) -> String {
    let verdict = known.verdict(language);
    let title = match known.is_timestamp {
        true => language.pick("Отметка времени", "Timestamp"),
        false => language.pick("Подпись", "Signature"),
    };
    let name = match known.signer.as_str() {
        "" => known.field.as_str(),
        name => name,
    };
    let mut text = tr!(
        language,
        "{title} «{name}»: {verdict}.",
        "{title} “{name}”: {verdict}."
    );
    if !known.signed_at.is_empty() {
        let time = known.signed_at.replace('T', " ").replace('Z', " UTC");
        text.push_str(&tr!(
            language,
            " Время по словам подписавшего: {time}.",
            " Time stated by the signer: {time}."
        ));
    }
    if !known.issuer.is_empty() {
        let (issuer, until) = (&known.issuer, &known.valid_until);
        text.push_str(&tr!(
            language,
            " Сертификат выдал «{issuer}», действует до {until}. Надёжность сертификата программа не проверяет.",
            " The certificate is issued by “{issuer}” and valid until {until}. The program does not check whether it can be trusted."
        ));
    }
    text
}

/// Что в документе есть, но не показано или не выполняется.
fn notes(ui: &mut Ui, kit: &Kit, document: &OpenDocument) {
    let language = kit.language;
    let mut lines: Vec<String> = Vec::new();
    let traits = document.traits();
    let mut add = |is_on: bool, russian: &str, english: &str| {
        if is_on {
            lines.push(language.pick(russian, english).to_owned());
        }
    };
    add(
        traits.has_macros,
        "Макросы сохраняются, но не выполняются.",
        "Macros are kept but never run.",
    );
    add(
        traits.is_signed,
        "Документ подписан. После сохранения подпись перестанет подтверждать содержимое.",
        "The document is signed. Saving will make the signature stop covering its content.",
    );
    add(
        traits.has_active_content,
        "Вложения и активные элементы отключены.",
        "Embedded and active content is disabled.",
    );
    add(
        !traits.external_targets.is_empty(),
        "Внешние данные не загружаются без вашей команды.",
        "External data is not loaded unless you ask for it.",
    );
    let signatures = document.signatures().iter();
    lines.extend(signatures.map(|known| signature(known, language)));
    let notices = document.notices().into_iter();
    lines.extend(notices.map(|notice| notice.get(language).to_owned()));
    if lines.is_empty() {
        return;
    }
    ui.add_space(6.0);
    ui.separator();
    heading(ui, language.pick("Особенности файла", "About this file"));
    for line in lines {
        ui.horizontal_top(|ui| {
            ui.label("•");
            ui.add(egui::Label::new(line).wrap());
        });
    }
}
