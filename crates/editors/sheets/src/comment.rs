//! Примечания к ячейкам: обсуждения с ответами и заметки прежнего вида.

use ro_calc::syntax::StructureEdit;
use ro_calc::{Cell, CellKey, Range, SheetId};
use ro_comments::{CommentId, Remark, Signature, Thread, ThreadEdit, free_id};
use ro_i18n::Phrase;

use crate::{EditError, Operation, Selection, SheetsTransaction, Workbook};

const TAKEN: Phrase = Phrase::new(
    "в этой ячейке уже есть примечание, ответьте на него",
    "this cell already has a comment, reply to it instead",
);
const NOTE: Phrase = Phrase::new(
    "заметку без обсуждения нельзя отметить решённой, сначала ответьте на неё",
    "a note without a discussion cannot be resolved, reply to it first",
);

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SheetComment {
    pub cell: Cell,
    pub thread: Thread,
    /// Заметка прежнего вида: один текст, без времени, ответов и отметки о
    /// решении. Ответ превращает её в обсуждение.
    pub is_note: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommentEdit {
    /// Начинает обсуждение активной ячейки.
    Add {
        signature: Signature,
        text: String,
    },
    Thread(ThreadEdit),
}

/// Примечание вместе с листом: номера у книги общие.
struct Owned {
    sheet: SheetId,
    comment: SheetComment,
}

impl AsRef<Thread> for Owned {
    fn as_ref(&self) -> &Thread {
        &self.comment.thread
    }
}

impl AsMut<Thread> for Owned {
    fn as_mut(&mut self) -> &mut Thread {
        &mut self.comment.thread
    }
}

impl Workbook {
    pub fn comments(&self, sheet: SheetId) -> &[SheetComment] {
        self.layout(sheet)
            .map_or(&[], |layout| layout.comments.as_slice())
    }

    pub fn comment_at(&self, key: CellKey) -> Option<&SheetComment> {
        let mut known = self.comments(key.sheet).iter();
        known.find(|comment| comment.cell == key.cell)
    }

    /// Обсуждение, в котором лежит примечание или ответ.
    pub fn comment(&self, id: CommentId) -> Option<(SheetId, &SheetComment)> {
        self.layouts.iter().find_map(|layout| {
            let mut known = layout.comments.iter();
            let found = known.find(|comment| comment.thread.find(id).is_some())?;
            Some((layout.id, found))
        })
    }

    /// Все обсуждения книги по листам.
    pub fn threads(&self) -> impl Iterator<Item = &Thread> {
        let comments = self.layouts.iter().flat_map(|layout| &layout.comments);
        comments.map(|comment| &comment.thread)
    }

    pub fn edit_comments(
        &self,
        selection: &Selection,
        edit: &CommentEdit,
    ) -> Result<SheetsTransaction, EditError> {
        match edit {
            CommentEdit::Add { signature, text } => {
                let sheet = selection.sheet;
                let mut cell = selection.active;
                let layout = self.layout(sheet);
                if let Some(merged) = layout.and_then(|layout| layout.merged_at(cell)) {
                    cell = merged.start;
                }
                if self.comment_at(CellKey::new(sheet, cell)).is_some() {
                    return Err(EditError::Rule(TAKEN));
                }
                let id = free_id(self.threads(), &self.lane.range());
                let mut comments = self.comments(sheet).to_vec();
                comments.push(SheetComment {
                    cell,
                    thread: Thread::new(Remark::new(id, signature, text)?),
                    is_note: false,
                });
                arrange(&mut comments);
                let label = Phrase::new("Новое примечание", "New comment");
                let operation = Operation::SetComments { sheet, comments };
                Ok(SheetsTransaction::single(label, operation))
            }
            CommentEdit::Thread(edit) => self.edit_thread(edit),
        }
    }

    fn edit_thread(&self, edit: &ThreadEdit) -> Result<SheetsTransaction, EditError> {
        let (ThreadEdit::Reply { to: id, .. }
        | ThreadEdit::SetText(id, _)
        | ThreadEdit::Resolve(id, _)
        | ThreadEdit::Remove(id)) = edit;
        let (sheet, known) = self
            .comment(*id)
            .ok_or(ro_comments::CommentError::Unknown(*id))?;
        if known.is_note && matches!(edit, ThreadEdit::Resolve(..)) {
            return Err(EditError::Rule(NOTE));
        }
        let cell = known.cell;
        let mut all: Vec<Owned> = self
            .layouts
            .iter()
            .flat_map(|layout| {
                let comments = layout.comments.iter().cloned();
                comments.map(|comment| Owned {
                    sheet: layout.id,
                    comment,
                })
            })
            .collect();
        let label = ro_comments::edit(&mut all, edit, &self.lane.range())?;
        let own = all.into_iter().filter(|owned| owned.sheet == sheet);
        let mut comments: Vec<SheetComment> = own.map(|owned| owned.comment).collect();
        if let ThreadEdit::Reply { signature, .. } = edit
            && let Some(note) = comments
                .iter_mut()
                .find(|comment| comment.is_note && comment.cell == cell)
        {
            note.is_note = false;
            // У заметки времени нет, а обсуждение без него не бывает.
            let created = &mut note.thread.remark.signature.created;
            created.clone_from(&signature.created);
        }
        let mut operations = Vec::new();
        if comments != self.comments(sheet) {
            operations.push(Operation::SetComments { sheet, comments });
        }
        Ok(SheetsTransaction::new(label, operations))
    }

    pub(crate) fn apply_comments(
        &mut self,
        sheet: SheetId,
        comments: &[SheetComment],
    ) -> Result<Operation, EditError> {
        self.check_rules_lock(sheet)?;
        let known = &mut self.sheet_layout(sheet)?.comments;
        Ok(Operation::SetComments {
            sheet,
            comments: std::mem::replace(known, comments.to_vec()),
        })
    }
}

/// Построчно, как в списке Excel.
fn arrange(comments: &mut [SheetComment]) {
    comments.sort_by_key(|comment| (comment.cell.row, comment.cell.column));
}

/// Примечания после вставки или удаления строк и столбцов.
pub(crate) fn shift(comments: &mut Vec<SheetComment>, edit: StructureEdit) {
    comments.retain_mut(|comment| match edit.cell(comment.cell) {
        Some(cell) => {
            comment.cell = cell;
            true
        }
        None => false,
    });
}

/// Примечания после перестановки строк области.
pub(crate) fn reorder(comments: &[SheetComment], area: Range, places: &[u32]) -> Vec<SheetComment> {
    let mut output = comments.to_vec();
    for comment in &mut output {
        if area.contains(comment.cell) {
            let row = (comment.cell.row - area.start.row) as usize;
            comment.cell.row = area.start.row + places[row];
        }
    }
    arrange(&mut output);
    output
}

/// Номера примечаний скопированного листа.
pub(crate) fn renumber(comments: &mut [SheetComment], first: CommentId) {
    let remarks = comments.iter_mut().flat_map(|c| c.thread.remarks_mut());
    for (number, remark) in (first.0..).zip(remarks) {
        remark.id = CommentId(number);
    }
}
