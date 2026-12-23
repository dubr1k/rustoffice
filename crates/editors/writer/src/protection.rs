//! Ограничение правки: что разрешено менять в документе, пока его не сняли.
//! Это договорённость между людьми, а не шифрование: текст файла открыт.

use ro_i18n::Phrase;
use ro_protection::Lock;

use crate::{
    Document, EditError, Fragment, Operation, ParagraphId, RevisionKind, TextFormat,
    WriterTransaction,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum ProtectionMode {
    /// Ничего менять нельзя.
    ReadOnly,
    /// Только обсуждения.
    Comments,
    /// Любая правка остаётся исправлением, решать их нельзя.
    TrackedChanges,
    /// Только заполнение элементов управления.
    Forms,
}

impl ProtectionMode {
    pub const ALL: [Self; 4] = [
        Self::ReadOnly,
        Self::Comments,
        Self::TrackedChanges,
        Self::Forms,
    ];

    pub fn label(self) -> Phrase {
        match self {
            Self::ReadOnly => Phrase::new("только чтение", "read only"),
            Self::Comments => Phrase::new("только примечания", "comments only"),
            Self::TrackedChanges => Phrase::new("только исправления", "tracked changes only"),
            Self::Forms => Phrase::new("только заполнение форм", "filling in forms only"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Protection {
    pub mode: ProtectionMode,
    /// Без пароля ограничение снимает любой.
    pub lock: Option<Lock>,
}

impl Document {
    /// Включает ограничение.
    pub fn protect(
        &self,
        mode: ProtectionMode,
        lock: Option<Lock>,
    ) -> Result<WriterTransaction, EditError> {
        self.refuse_protected()?;
        let mut operations = Vec::new();
        if mode == ProtectionMode::TrackedChanges && !self.tracks_changes {
            operations.push(Operation::TrackChanges(true));
        }
        let protection = Box::new(Protection { mode, lock });
        operations.push(Operation::Protect(Some(protection)));
        let label = Phrase::new("Ограничение правки", "Restrict editing");
        Ok(WriterTransaction::new(label, operations))
    }

    /// Снимает ограничение. Запись исправлений остаётся как была.
    pub fn unprotect(&self, password: &str) -> Result<WriterTransaction, EditError> {
        let label = Phrase::new("Снятие ограничения правки", "Stop restricting editing");
        let Some(protection) = &self.protection else {
            return Ok(WriterTransaction::new(label, Vec::new()));
        };
        if let Some(lock) = &protection.lock {
            match lock.accepts(password) {
                Some(true) => {}
                Some(false) => return Err(EditError::WrongPassword),
                None => return Err(EditError::UncheckedPassword),
            }
        }
        Ok(WriterTransaction::new(
            label,
            vec![Operation::Protect(None)],
        ))
    }

    /// Закрыт ли сам текст для любой правки.
    pub fn is_frozen(&self) -> bool {
        let mode = self.protection.as_ref().map(|known| known.mode);
        matches!(
            mode,
            Some(ProtectionMode::ReadOnly | ProtectionMode::Comments)
        )
    }

    /// Отказывает в правке, которую ограничение не разрешает ни в каком виде.
    pub(crate) fn refuse_protected(&self) -> Result<(), EditError> {
        match &self.protection {
            Some(protection) => Err(EditError::Protected(protection.mode)),
            None => Ok(()),
        }
    }

    /// Разрешены ли операции. Список может сам снять или поставить ограничение.
    pub(crate) fn check_protection(&self, operations: &[Operation]) -> Result<(), EditError> {
        let changes = |operation: &Operation| matches!(bare(operation), Operation::Protect(_));
        if self.protection.is_none() && !operations.iter().any(changes) {
            return Ok(());
        }
        let mut known: Option<Document> = None;
        for part in operations.split_inclusive(changes) {
            let document = known.as_ref().unwrap_or(self);
            document.check_part(part)?;
            let mut next = document.clone();
            next.replay(part)?;
            known = Some(next);
        }
        Ok(())
    }

    fn replay(&mut self, operations: &[Operation]) -> Result<(), EditError> {
        for operation in operations {
            ro_session::Model::apply(self, operation)?;
        }
        Ok(())
    }

    fn check_part(&self, operations: &[Operation]) -> Result<(), EditError> {
        let Some(protection) = &self.protection else {
            return Ok(());
        };
        let mode = protection.mode;
        let is_free = |operation: &Operation| {
            matches!(bare(operation), Operation::Open(_) | Operation::Protect(_))
        };
        let edits: Vec<_> = operations.iter().filter(|item| !is_free(item)).collect();
        let is_allowed = match mode {
            ProtectionMode::ReadOnly => edits.is_empty(),
            ProtectionMode::Comments => {
                self.each(&edits, |document, operation| match operation {
                    Operation::SetComments(_) => true,
                    Operation::Replace {
                        paragraph,
                        range,
                        with,
                    } => document.is_same(*paragraph, range, with, without_comments),
                    _ => false,
                })?
            }
            ProtectionMode::Forms => self.each(&edits, |document, operation| match operation {
                Operation::Replace {
                    paragraph,
                    range,
                    with,
                } => document.fills_control(*paragraph, range, with),
                _ => false,
            })?,
            ProtectionMode::TrackedChanges => match edits.as_slice() {
                [
                    Operation::Replace {
                        paragraph,
                        range,
                        with,
                    },
                ] if self.is_same(*paragraph, range, with, original) => true,
                [] | [Operation::SetComments(_)] => true,
                _ => {
                    edits.iter().all(|item| is_textual(item)) && self.keeps_original(operations)?
                }
            },
        };
        match is_allowed {
            true => Ok(()),
            false => Err(EditError::Protected(mode)),
        }
    }

    /// Проверяет операции по одной: место каждой верно только после прежних.
    fn each(
        &self,
        operations: &[&Operation],
        is_allowed: impl Fn(&Document, &Operation) -> bool,
    ) -> Result<bool, EditError> {
        if let [only] = operations {
            return Ok(is_allowed(self, only));
        }
        let mut document = self.clone();
        for operation in operations {
            if !is_allowed(&document, operation) {
                return Ok(false);
            }
            ro_session::Model::apply(&mut document, operation)?;
        }
        Ok(true)
    }

    /// Остаётся ли участок прежним, если смотреть на него через `view`.
    fn is_same(
        &self,
        paragraph: ParagraphId,
        range: &std::ops::Range<usize>,
        with: &Fragment,
        view: impl Fn(&Fragment) -> Option<Fragment>,
    ) -> bool {
        let old = self.paragraph(paragraph);
        let old = old.and_then(|old| old.content.slice(range.clone()));
        let old = old.ok().and_then(|old| view(&old));
        old.is_some() && old == view(with)
    }

    /// Меняется ли только содержимое одного элемента управления, а сам он
    /// остаётся на месте.
    fn fills_control(
        &self,
        paragraph: ParagraphId,
        range: &std::ops::Range<usize>,
        with: &Fragment,
    ) -> bool {
        let Ok(known) = self.paragraph(paragraph) else {
            return false;
        };
        let content = &known.content;
        let Ok(old) = content.slice(range.clone()) else {
            return false;
        };
        let id = |format: &TextFormat| format.control.as_ref().map(|control| control.id);
        let mut touched = old.runs().iter().chain(with.runs());
        let Some(first) = touched.next() else {
            return true;
        };
        let own = id(&first.format);
        let stays = !with.is_empty()
            || range.start > 0 && id(&content.format_before(range.start)) == own
            || range.end < content.len() && id(&content.format_after(range.end)) == own;
        let is_inside = !old.is_empty()
            || id(&content.format_before(range.start)) == own
            || id(&content.format_after(range.end)) == own;
        own.is_some() && stays && is_inside && touched.all(|run| id(&run.format) == own)
    }

    /// Вернёт ли отклонение всех исправлений тот же текст, что и до правки.
    fn keeps_original(&self, operations: &[Operation]) -> Result<bool, EditError> {
        let mut after = self.clone();
        after.replay(operations)?;
        let mut before = self.clone();
        before.leave_band();
        after.leave_band();
        let before = before.without_revisions(false)?;
        let after = after.without_revisions(false)?;
        let old = before.paragraphs().iter().chain(before.hidden_paragraphs());
        let new = after.paragraphs().iter().chain(after.hidden_paragraphs());
        Ok(old.map(Kept::of).eq(new.map(Kept::of)))
    }
}

/// То, что в абзаце не должно меняться без исправления.
#[derive(PartialEq)]
struct Kept<'a> {
    text: Option<Fragment>,
    style: &'a Option<String>,
    format: &'a crate::ParagraphFormat,
    list: &'a Option<crate::ListMark>,
    place: crate::Place,
}

impl<'a> Kept<'a> {
    fn of(paragraph: &'a crate::Paragraph) -> Self {
        Self {
            text: without_comments(&paragraph.content),
            style: &paragraph.style,
            format: &paragraph.format,
            list: &paragraph.list,
            place: paragraph.place,
        }
    }
}

fn bare(operation: &Operation) -> &Operation {
    match operation {
        Operation::Within(_, inner) => bare(inner),
        other => other,
    }
}

/// Операции, которые запись исправлений умеет помечать.
fn is_textual(operation: &Operation) -> bool {
    matches!(
        bare(operation),
        Operation::Replace { .. }
            | Operation::Split { .. }
            | Operation::Insert { .. }
            | Operation::Remove { .. }
            | Operation::Mark(..)
            | Operation::InsertNote(_)
            | Operation::RemoveNote(_)
            | Operation::SetComments(_)
            | Operation::SetStyle { .. }
            | Operation::SetList { .. }
            | Operation::SetAlignment { .. }
            | Operation::ParagraphLayout(..)
            | Operation::PutList(_, Some(_))
            | Operation::TrackChanges(true)
    )
}

fn without_comments(content: &Fragment) -> Option<Fragment> {
    Some(content.clone().restyle(|format| format.comments.clear()))
}

/// Текст, каким он был до исправлений.
fn original(content: &Fragment) -> Option<Fragment> {
    let is_old = |format: &TextFormat| {
        let mut marks = format.revision.iter().flat_map(|mark| mark.chain());
        marks.all(|mark| mark.kind != RevisionKind::Inserted)
    };
    let old = content.only(is_old).ok()?;
    Some(old.restyle(|format| {
        format.revision = None;
        format.comments.clear();
    }))
}

#[cfg(test)]
mod tests {
    use ro_comments::Signature;
    use ro_protection::Owner;

    use super::*;
    use crate::{
        CommentEdit, Control, ControlValue, FormatChange, Position, Selection, WriterSession,
    };

    fn session(mode: ProtectionMode, prepare: impl Fn(&mut WriterSession)) -> WriterSession {
        let mut session = WriterSession::new(Document::from_lines(["Первый", "Второй"]));
        session.brief(|document| {
            document.reviewer = Signature::new("А", "2026-12-22T10:00:00Z".into())
        });
        prepare(&mut session);
        let lock = Lock::new(Owner::Word, "ключ", &[3; 16]);
        let edit = session.model().protect(mode, Some(lock)).unwrap();
        session.commit(edit).unwrap();
        session
    }

    fn first(session: &WriterSession, from: usize, to: usize) -> Selection {
        let paragraph = session.model().paragraphs()[0].id;
        Selection {
            anchor: Position::new(paragraph, from),
            head: Position::new(paragraph, to),
        }
    }

    #[test]
    fn reading_only_document_changes_after_the_right_password() {
        let mut session = session(ProtectionMode::ReadOnly, |_| {});
        let at = first(&session, 0, 0);
        let typed = session.model().insert_text(&at, "а").unwrap();
        let refused = EditError::Protected(ProtectionMode::ReadOnly);
        assert_eq!(session.commit(typed.clone()), Err(refused));
        assert_eq!(
            session.model().unprotect("Ключ").err(),
            Some(EditError::WrongPassword)
        );
        let edit = session.model().unprotect("ключ").unwrap();
        session.commit(edit).unwrap();
        session.commit(typed).unwrap();
    }

    #[test]
    fn comments_are_the_only_change() {
        let mut session = session(ProtectionMode::Comments, |_| {});
        let at = first(&session, 0, 12);
        let comment = CommentEdit::Add {
            signature: Signature::new("Б", String::new()),
            text: "Почему?".into(),
        };
        let edit = session.model().edit_comments(&at, &comment).unwrap();
        session.commit(edit).unwrap();
        let bold = session.model().set_format(&at, FormatChange::Bold(true));
        assert!(session.commit(bold.unwrap()).is_err());
    }

    #[test]
    fn every_edit_stays_a_tracked_change() {
        let mut session = session(ProtectionMode::TrackedChanges, |_| {});
        assert!(session.model().tracks_changes);
        let at = first(&session, 0, 4);
        let typed = session.model().insert_text(&at, "Но\nвый").unwrap();
        session.commit(typed).unwrap();
        let bold = session.model().set_format(&at, FormatChange::Bold(true));
        assert!(session.commit(bold.unwrap()).is_err());
        let off = session.model().track_changes(false);
        assert!(session.commit(off).is_err());
        let all = crate::ReviewScope::default();
        assert!(session.model().resolve_revisions(&all, true, None).is_err());
    }

    #[test]
    fn only_controls_are_filled_in() {
        let mut session = session(ProtectionMode::Forms, |session| {
            let at = first(session, 12, 12);
            let control = Control::default();
            let edit = session.model().insert_control(&at, &control).unwrap();
            session.commit(edit).unwrap();
        });
        let id = session.model().controls()[0].control.id;
        let value = ControlValue::Text("Иван".into());
        let edit = session.model().fill_control(id, &value).unwrap();
        session.commit(edit).unwrap();
        let at = first(&session, 0, 0);
        let typed = session.model().insert_text(&at, "а").unwrap();
        assert!(session.commit(typed).is_err());
    }
}
