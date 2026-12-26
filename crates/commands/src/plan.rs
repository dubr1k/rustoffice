//! Проверка списка правок до изменения документа.

use ro_documents::OpenDocument;
use ro_i18n::{Language, Phrase};
use ro_session::{Batch, Revision, Transaction};

use crate::scratch::Scratch;
use crate::surface::Surface;
use crate::{Change, CommandError, Edit, ErrorCode};

/// Проверенные правки. Принадлежат документу и ревизии, для которых собраны.
pub struct Plan {
    document: ro_session::DocumentId,
    revision: Revision,
    pub changes: Vec<Change>,
    /// Изменения, которые следуют из правок: пересчитанные ячейки.
    pub consequences: Vec<Change>,
    prepared: Prepared,
    /// Те же правки операциями: их переносят через новые правки документа.
    drafted: Option<Drafted>,
    /// С тех пор документ изменился, и правки уже перенесены.
    is_moved: bool,
    /// Расчёт по снимку нельзя переносить через изменения входных данных.
    needs_snapshot: bool,
}

enum Drafted {
    Writer(Batch<ro_writer::Operation>),
    Sheets(Batch<ro_sheets::Operation>),
    Slides(Batch<ro_slides::Operation>),
    Source(Batch<ro_source::Operation>),
    Pdf(Batch<ro_pdf::Operation>),
}

pub(crate) enum Prepared {
    Writer(Transaction<ro_writer::Document>),
    Sheets(Transaction<ro_sheets::Workbook>),
    Slides(Transaction<ro_slides::Presentation>),
    /// Исходник Markdown или LaTeX.
    Source(Transaction<ro_source::Source>),
    Pdf(Transaction<ro_pdf::Document>),
}

/// Больше изменений человек глазами не проверит, а поиск замечаний не бесплатный.
const MAX_DOUBTED: usize = 1000;

type Prepare<M> = (Transaction<M>, Vec<Change>, Vec<Change>);

fn prepare<M: Surface>(
    model: &M,
    edits: &[Edit],
    label: Phrase,
    language: Language,
    apply: impl Fn(&mut Scratch<M>, &Edit, Language) -> Result<Vec<Change>, CommandError>,
) -> Result<Prepare<M>, CommandError>
where
    M::Error: ro_i18n::Localize,
{
    let mut scratch = Scratch::new(model.clone());
    let mut changes = Vec::new();
    for (index, edit) in edits.iter().enumerate() {
        let done = crate::details::edit(&mut scratch, edit)
            .unwrap_or_else(|| apply(&mut scratch, edit, language))
            .map_err(|error| error.in_edit(index))?;
        changes.extend(done.into_iter().map(|change| Change {
            edit: Some(index),
            ..change
        }));
    }
    let (result, operations, selection) = scratch.into_model();
    for change in changes.iter_mut().take(MAX_DOUBTED) {
        if let Some(edit) = change.edit.and_then(|index| edits.get(index)) {
            change.doubts = result.doubts(model, edit, change, language);
        }
    }
    let consequences = result.consequences(model, language);
    let mut transaction = Transaction::new(label, operations);
    transaction.selection = selection;
    Ok((transaction, changes, consequences))
}

/// Проверяет правки на копии. Сам документ не меняется.
pub fn plan(
    document: &OpenDocument,
    edits: &[Edit],
    label: Phrase,
    language: Language,
) -> Result<Plan, CommandError> {
    if let Some(reason) = document.read_only() {
        return Err(CommandError::new(ErrorCode::Unsupported, &reason));
    }
    macro_rules! build {
        ($opened:expr, $variant:ident) => {
            build!($opened, $variant, $opened.session.model())
        };
        ($opened:expr, $variant:ident, $model:expr) => {{
            let (transaction, changes, consequences) =
                prepare($model, edits, label, language, Surface::edit)?;
            (Prepared::$variant(transaction), changes, consequences)
        }};
    }
    let (prepared, changes, consequences) = match document {
        OpenDocument::Writer(opened) => build!(opened, Writer, &*opened.session.model().whole()),
        OpenDocument::Sheets(opened) => build!(opened, Sheets),
        OpenDocument::Slides(opened) => build!(opened, Slides),
        OpenDocument::Markdown(opened) | OpenDocument::Latex(opened) => build!(opened, Source),
        OpenDocument::Pdf(opened) => {
            // Копия должна ссылаться на исходные потоки того же файла.
            let (transaction, changes, consequences) = prepare(
                opened.session.model(),
                edits,
                label,
                language,
                |scratch, edit, language| match edit {
                    Edit::DuplicatePages { pages } => {
                        crate::editors::duplicate_pages(scratch, &opened.file, pages)
                    }
                    _ => Surface::edit(scratch, edit, language),
                },
            )?;
            crate::editors::check_content(opened, &transaction)?;
            (Prepared::Pdf(transaction), changes, consequences)
        }
    };
    Ok(Plan {
        document: document.id(),
        revision: document.revision(),
        changes,
        consequences,
        prepared,
        drafted: None,
        is_moved: false,
        needs_snapshot: needs_snapshot(edits),
    })
}

// Перенос замен отдельных строк не перепроверяет размер и прямоугольность
// таблицы. Вложенная замена рисунка тоже требует прежней ревизии.
fn needs_snapshot(edits: &[Edit]) -> bool {
    edits.iter().any(|edit| match edit {
        // Новая ревизия могла сдвинуть строки абзаца или изменить содержимое копируемых страниц.
        Edit::SetParagraph { .. } | Edit::DuplicatePages { .. } => true,
        Edit::TransformRange { .. } | Edit::ReplacePicture { .. } => true,
        Edit::EditBand { edits, .. } => needs_snapshot(edits),
        _ => crate::editors::is_table_edit(edit),
    })
}

#[test]
fn structural_edit_checks_all_rows_even_if_a_new_one_was_appended() {
    assert!(needs_snapshot(&[Edit::DeleteGfmColumn {
        at: "1".into(),
        column: 2
    }]));
}

impl Plan {
    pub(crate) fn ready(
        document: ro_session::DocumentId,
        revision: Revision,
        prepared: Prepared,
    ) -> Self {
        Self {
            document,
            revision,
            changes: Vec::new(),
            consequences: Vec::new(),
            prepared,
            drafted: None,
            is_moved: false,
            needs_snapshot: false,
        }
    }

    /// Можно ли применить план: это тот же документ, и он не менялся.
    pub fn fits(&self, document: &OpenDocument) -> bool {
        self.document == document.id() && self.revision == document.revision()
    }

    /// Запоминает правки операциями. `applied` — черновик документа, к
    /// которому план уже применён.
    pub fn keep_draft(&mut self, applied: &mut OpenDocument) {
        self.drafted = match applied {
            OpenDocument::Writer(own) => own.session.next_batch().map(Drafted::Writer),
            OpenDocument::Sheets(own) => own.session.next_batch().map(Drafted::Sheets),
            OpenDocument::Slides(own) => own.session.next_batch().map(Drafted::Slides),
            OpenDocument::Markdown(own) | OpenDocument::Latex(own) => {
                own.session.next_batch().map(Drafted::Source)
            }
            OpenDocument::Pdf(own) => own.session.next_batch().map(Drafted::Pdf),
        };
    }

    /// Места правок сдвинулись вслед за документом.
    pub fn is_moved(&self) -> bool {
        self.is_moved
    }

    /// Переносит план через правки, которые документ получил после его
    /// подготовки. `false` — они спорят с планом, применять его нельзя.
    pub fn follow(&mut self, document: &OpenDocument) -> bool {
        if self.fits(document) {
            return true;
        }
        if self.needs_snapshot || self.document != document.id() {
            return false;
        }
        let result = match (&mut self.drafted, document) {
            (Some(Drafted::Writer(own)), OpenDocument::Writer(opened)) => {
                opened.session.advance(own)
            }
            (Some(Drafted::Sheets(own)), OpenDocument::Sheets(opened)) => {
                opened.session.advance(own)
            }
            (Some(Drafted::Slides(own)), OpenDocument::Slides(opened)) => {
                opened.session.advance(own)
            }
            (
                Some(Drafted::Source(own)),
                OpenDocument::Markdown(opened) | OpenDocument::Latex(opened),
            ) => opened.session.advance(own),
            (Some(Drafted::Pdf(own)), OpenDocument::Pdf(opened)) => opened.session.advance(own),
            _ => return false,
        };
        if result.is_err() {
            self.drafted = None;
            return false;
        }
        self.revision = document.revision();
        self.is_moved = true;
        true
    }

    /// Применяет правки одним шагом отмены. Если документ успел измениться
    /// или это другой документ, правка отклоняется.
    pub fn apply(self, document: &mut OpenDocument) -> Result<(), CommandError> {
        if !self.fits(document) {
            return Err(CommandError::new(
                ErrorCode::Conflict,
                &Phrase::new(
                    "документ изменился после подготовки правки",
                    "the document changed after the edit was prepared",
                ),
            ));
        }
        if self.is_moved {
            return self.adopt(document);
        }
        macro_rules! commit {
            ($opened:expr, $transaction:expr) => {
                $opened
                    .session
                    .commit($transaction)
                    .map_err(|error| CommandError::invalid(&error))
            };
        }
        match (self.prepared, document) {
            (Prepared::Writer(edit), OpenDocument::Writer(opened)) => {
                // Правки собраны для текста документа.
                ro_writer::close_band(&mut opened.session);
                commit!(opened, edit)
            }
            (Prepared::Sheets(edit), OpenDocument::Sheets(opened)) => commit!(opened, edit),
            (Prepared::Slides(edit), OpenDocument::Slides(opened)) => commit!(opened, edit),
            (
                Prepared::Source(edit),
                OpenDocument::Markdown(opened) | OpenDocument::Latex(opened),
            ) => commit!(opened, edit),
            (Prepared::Pdf(edit), OpenDocument::Pdf(opened)) => commit!(opened, edit),
            // Вид документа не меняется, а номер уже сверен.
            _ => Err(CommandError::invalid(&Phrase::new(
                "правка относится к документу другого вида",
                "the edit belongs to another kind of document",
            ))),
        }
    }

    fn adopt(self, document: &mut OpenDocument) -> Result<(), CommandError> {
        let result = match (self.drafted, document) {
            (Some(Drafted::Writer(own)), OpenDocument::Writer(opened)) => opened.session.adopt(own),
            (Some(Drafted::Sheets(own)), OpenDocument::Sheets(opened)) => opened.session.adopt(own),
            (Some(Drafted::Slides(own)), OpenDocument::Slides(opened)) => opened.session.adopt(own),
            (
                Some(Drafted::Source(own)),
                OpenDocument::Markdown(opened) | OpenDocument::Latex(opened),
            ) => opened.session.adopt(own),
            (Some(Drafted::Pdf(own)), OpenDocument::Pdf(opened)) => opened.session.adopt(own),
            _ => Err(ro_session::Loss::Rejected),
        };
        result.map_err(|_| {
            CommandError::new(
                ErrorCode::Conflict,
                &Phrase::new(
                    "правка больше не подходит к изменённому документу",
                    "the edit no longer fits the changed document",
                ),
            )
        })
    }
}
