//! Свойства текста Writer и Markdown.
pub(crate) mod alignment;

mod bookmark;
mod borders;
mod comments;
mod control;
mod index;
mod layout;
mod link;
mod list;
mod mailing;
mod note;
pub(crate) mod picture;
mod protection;
mod reference;
mod review;
pub(crate) mod section;
mod source;
mod style;

pub(super) use bookmark::Editor as BookmarkEditor;
pub(super) use comments::show as comments;
pub(super) use control::Editor as ControlEditor;
use egui::{RichText, Ui};
pub(super) use index::Editor as IndexEditor;
pub(super) use link::Editor as LinkEditor;
pub(super) use mailing::Editor as MailingEditor;
pub(super) use note::Editor as NoteEditor;
pub(super) use protection::Editor as ProtectionEditor;
pub(super) use reference::Editor as ReferenceEditor;
pub(super) use review::show as review;
use ro_i18n::Language;
use ro_markdown::{LineEnding, MarkdownSession};
use ro_session::{DocumentId, Revision};
use ro_shell::actions::FigureAction;
use ro_shell::{Action, TextState};
use ro_view_kit::Kit;
use ro_writer::{PageRule, ParagraphFormat, WriterSession};
pub(super) use source::Editor as SourceEditor;
pub(super) use style::Editor as StyleEditor;

use super::{grid, heading, row};
use crate::request::Request;

/// Не копируем большое выделение повторно в каждом кадре.
#[derive(Default)]
pub(super) struct SelectionSize {
    previous: Option<(DocumentId, Revision, ro_writer::Selection)>,
    characters: usize,
}

impl SelectionSize {
    pub fn show(&mut self, ui: &mut Ui, language: Language, session: &WriterSession) {
        let selection = session.selection();
        if selection.is_caret() {
            return;
        }
        let key = (session.id(), session.revision(), *selection);
        if self.previous != Some(key) {
            self.characters = session.model().selected_text(selection).chars().count();
            self.previous = Some(key);
        }
        grid(ui, "selection-size", |ui| {
            row(
                ui,
                language.pick("Символов в выделении", "Selected characters"),
                &self.characters.to_string(),
            );
        });
    }
}

pub fn writer(
    ui: &mut Ui,
    kit: &Kit,
    session: &WriterSession,
    state: &TextState,
    output: &mut Vec<Request>,
) {
    let language = kit.language;
    let (document, head) = (session.model(), session.selection().head);
    let Ok(paragraph) = document.paragraph(head.paragraph) else {
        return;
    };
    layout::sizes(ui, language, session, output);
    if let Some(chart) = document.chart(session.selection()) {
        ui.push_id(("chart", session.id(), head.paragraph.0), |ui| {
            let own = (&chart.look, chart.source.is_some());
            super::chart::embedded(ui, kit, own, output);
        });
    }
    if let Some(shape) = document.shape(session.selection()) {
        ui.push_id(("shape", session.id(), head.paragraph.0), |ui| {
            shape_fields(ui, kit, document, shape, output);
        });
    }
    section::show(ui, language, session, output);
    let format = document.paragraph_format(paragraph);
    heading(ui, language.pick("Абзац", "Paragraph"));
    paragraph_fields(ui, language, &format, &paragraph.format, output);
    list::show(ui, language, session, paragraph, output);
    heading(ui, language.pick("Положение на странице", "Pagination"));
    rules(ui, language, &format, &mut |rule, enabled| {
        output.push(Action::PageRule(rule, enabled).into());
    });
    font(ui, kit, state, output);
}

pub(crate) fn shape_fields(
    ui: &mut Ui,
    kit: &Kit,
    document: &ro_writer::Document,
    shape: &ro_writer::EmbeddedShape,
    output: &mut Vec<Request>,
) {
    let language = kit.language;
    let mut commit = |change| {
        let action = FigureAction::Change(Box::new(change));
        output.push(Request::Commit(Action::Figure(action)));
    };
    if let Some(own) = shape.art.diagram() {
        if let Some(change) = super::diagram::show(ui, kit, &document.theme, own) {
            commit(change);
        }
        return;
    }
    let Some(figure) = shape.art.figure() else {
        ui.weak(language.pick(
            "Группу можно двигать, растягивать и удалять.",
            "A group can be moved, resized and deleted.",
        ));
        return;
    };
    if shape.is_locked {
        ui.weak(language.pick(
            "Внутри таблица, поле или ссылка: текст меняется в Word.",
            "It holds a table, a field or a link: the text is edited in Word.",
        ));
    }
    if let Some(change) = super::figure::show(ui, kit, &document.theme, figure) {
        commit(change);
    }
}

/// Правила размещения абзаца или стиля на странице.
fn rules(
    ui: &mut Ui,
    language: Language,
    format: &ParagraphFormat,
    output: &mut dyn FnMut(PageRule, bool),
) {
    for (rule, label) in [
        (
            PageRule::WidowControl,
            language.pick("Запрет висячих строк", "Widow/orphan control"),
        ),
        (
            PageRule::KeepNext,
            language.pick("Не отрывать от следующего", "Keep with next"),
        ),
        (
            PageRule::KeepLines,
            language.pick("Не разрывать абзац", "Keep lines together"),
        ),
        (
            PageRule::BreakBefore,
            language.pick("С новой страницы", "Page break before"),
        ),
    ] {
        let mut enabled = rule.enabled(format);
        if ui.checkbox(&mut enabled, label).changed() {
            output(rule, enabled);
        }
    }
}

/// Кегль шрифта. Остальные свойства меняет панель команд.
pub fn font(ui: &mut Ui, kit: &Kit, state: &TextState, output: &mut Vec<Request>) {
    let language = kit.language;
    heading(ui, language.pick("Шрифт", "Font"));
    grid(ui, "font", |ui| {
        if let Some(size) = size(ui, language, state.size) {
            output.push(Request::Commit(Action::Size(size)));
        }
    });
}

/// Строка с кеглем. Возвращает новое значение в конце правки.
fn size(ui: &mut Ui, language: Language, current: Option<f64>) -> Option<f64> {
    ui.label(RichText::new(language.pick("Кегль", "Size")).weak());
    let size = ui
        .horizontal(|ui| {
            crate::toolbar::stepper::joined(ui, |ui| {
                let typed = crate::toolbar::typeface::size(
                    ui,
                    language,
                    current,
                    1638.,
                    crate::toolbar::stepper::FIELD_WIDTH,
                );
                let labels = [
                    language.pick("Увеличить кегль", "Increase font size"),
                    language.pick("Уменьшить кегль", "Decrease font size"),
                ];
                crate::toolbar::stepper::buttons(ui, labels)
                    .map(|sign| {
                        (typed.or(current).unwrap_or(11.) + f64::from(sign)).clamp(1., 1638.)
                    })
                    .or(typed)
                    .filter(|n| Some(*n) != current)
            })
        })
        .inner;
    ui.end_row();
    size
}

pub fn markdown(ui: &mut Ui, kit: &Kit, session: &MarkdownSession) {
    let language = kit.language;
    let source = session.model();
    let (lines, words, characters) = source.text_counts();
    heading(ui, language.pick("Файл", "File"));
    let names = [
        language.pick("Строк", "Lines"),
        language.pick("Слов", "Words"),
        language.pick("Знаков", "Characters"),
    ];
    grid(ui, "file", |ui| {
        for (name, count) in names.into_iter().zip([lines, words, characters]) {
            row(ui, name, &count.to_string());
        }
        let ending = match source.line_ending() {
            LineEnding::Lf => "LF",
            LineEnding::CrLf => "CRLF",
        };
        row(ui, language.pick("Конец строки", "Line ending"), ending);
    });
}

pub(crate) fn paragraph_fields(
    ui: &mut Ui,
    language: Language,
    format: &ParagraphFormat,
    own: &ParagraphFormat,
    output: &mut Vec<Request>,
) {
    grid(ui, "paragraph", |ui| {
        layout::paragraph(ui, language, format, own, output)
    });
}
