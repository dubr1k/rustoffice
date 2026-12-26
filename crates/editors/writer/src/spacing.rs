//! Интервалы в выделении с учётом стилей документа, абзаца и таблицы.
use crate::{Document, EditError, LayoutEdit, LineSpacing, ParagraphFormat, Selection};

/// Если у стиля нет интервала, Word добавляет 12 пт.
const DEFAULT_GAP: i32 = 12 * 20;

#[derive(Clone, Copy, Debug)]
pub struct ParagraphSpacing {
    /// None означает разные значения на выделенных абзацах.
    pub line: Option<LineSpacing>,
    pub before: bool,
    pub after: bool,
    restore_before: bool,
    restore_after: bool,
}

impl ParagraphSpacing {
    pub fn toggle_before(self) -> LayoutEdit {
        if self.before {
            LayoutEdit::Before(0)
        } else if self.restore_before {
            LayoutEdit::InheritBefore
        } else {
            LayoutEdit::Before(DEFAULT_GAP)
        }
    }

    pub fn toggle_after(self) -> LayoutEdit {
        if self.after {
            LayoutEdit::After(0)
        } else if self.restore_after {
            LayoutEdit::InheritAfter
        } else {
            LayoutEdit::After(DEFAULT_GAP)
        }
    }
}

fn gaps(f: &ParagraphFormat) -> (bool, bool) {
    (
        f.auto_before == Some(true) || f.space_before.unwrap_or(0) > 0,
        f.auto_after == Some(true) || f.space_after.unwrap_or(0) > 0,
    )
}

impl Document {
    /// Применяем те же границы, что и при правке. Убираем интервал, если
    /// он есть хотя бы в одном абзаце. Для добавления предпочитаем стиль,
    /// когда он даёт ненулевой интервал всем выбранным абзацам.
    pub fn paragraph_spacing(&self, selection: &Selection) -> Result<ParagraphSpacing, EditError> {
        let mut result = ParagraphSpacing {
            line: None,
            before: false,
            after: false,
            restore_before: true,
            restore_after: true,
        };
        for (index, p) in self.touched(selection)?.enumerate() {
            let f = self.paragraph_format(p);
            let line = f.line.unwrap_or(LineSpacing::Multiple(240));
            if index == 0 {
                result.line = Some(line);
            } else if result.line != Some(line) {
                result.line = None;
            }
            let (before, after) = gaps(&f);
            result.before |= before;
            result.after |= after;
            if (!result.before && result.restore_before) || (!result.after && result.restore_after)
            {
                let base = self.resolve_paragraph_format(p, ParagraphFormat::default());
                let (before, after) = gaps(&base);
                result.restore_before &= before;
                result.restore_after &= after;
            }
            if result.line.is_none() && result.before && result.after {
                break;
            }
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ParagraphId, Position, WriterSession};

    #[test]
    fn spacing_restores_normal_and_keeps_each_side_independent() {
        let mut session = WriterSession::new(Document::from_lines(["Строка"]));
        let state = |s: &WriterSession| s.model().paragraph_spacing(s.selection()).unwrap();
        let initial = state(&session);
        assert_eq!(initial.line, Some(LineSpacing::Multiple(259)));
        assert_eq!(initial.toggle_before(), LayoutEdit::Before(240));
        assert_eq!(initial.toggle_after(), LayoutEdit::After(0));
        for change in [initial.toggle_before(), initial.toggle_after()] {
            let edit = session
                .model()
                .layout_edit(session.selection(), &change)
                .unwrap();
            session.commit(edit).unwrap();
        }
        let current = state(&session);
        assert_eq!(current.toggle_before(), LayoutEdit::Before(0));
        assert_eq!(current.toggle_after(), LayoutEdit::InheritAfter);
        assert_eq!(current.line, initial.line);
    }

    #[test]
    fn mixed_selection_has_no_common_multiple_and_auto_counts_as_a_gap() {
        let mut doc = Document::from_lines(["Один", "Два"]);
        let first = &mut doc.paragraphs[0].format;
        first.auto_before = Some(true);
        first.space_before = Some(0);
        first.line = Some(LineSpacing::Exact(240));
        let last = Position::new(ParagraphId(1), "Два".len());
        let back = Selection {
            anchor: last,
            head: Position::default(),
        };
        let both = doc.paragraph_spacing(&back).unwrap();
        assert_eq!(both.line, None);
        assert_eq!(both.toggle_before(), LayoutEdit::Before(0));
        assert_eq!(
            doc.paragraph_spacing(&Selection::caret(last))
                .unwrap()
                .toggle_before(),
            LayoutEdit::Before(240)
        );
    }
}
