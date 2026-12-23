//! Абзацы одного места после сравнения и правки, которые к ним приводят.

use super::blocks::Block;
use super::build::Build;
use super::carry::Carried;
use crate::{
    EditError, Fragment, Operation, Paragraph, ParagraphFormat, ParagraphId, Place, RevisionMark,
};

/// Конец абзаца: прежний или с новым исправлением.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Finish {
    Same,
    Marked(RevisionMark),
}

/// Абзац этого документа или новый.
#[derive(serde::Serialize, serde::Deserialize)]
pub(super) enum Source {
    Own(ParagraphId),
    New {
        style: Option<String>,
        format: ParagraphFormat,
        list: Option<crate::ListMark>,
    },
}

pub(super) struct Piece {
    pub source: Source,
    /// Новое содержимое. `None` — прежнее.
    pub content: Option<Carried>,
    pub finish: Finish,
}

/// Строка блоков одного места.
pub(super) enum Row {
    Piece(Box<Piece>),
    /// Таблица этого документа: абзацы по её сторонам не соединяются.
    Table(ParagraphId),
}

impl Row {
    fn first(&self) -> Option<ParagraphId> {
        match self {
            Self::Table(id) => Some(*id),
            Self::Piece(piece) => match piece.source {
                Source::Own(id) => Some(id),
                Source::New { .. } => None,
            },
        }
    }
}

/// Последний абзац перед таблицей, границей раздела и концом места не с чем
/// соединить, поэтому исправление его конца переходит на предыдущий абзац.
pub(super) fn settle_ends(rows: &mut [Row], is_break: impl Fn(ParagraphId) -> bool) {
    let mut start = 0;
    for index in 0..rows.len() {
        let is_table = matches!(rows[index], Row::Table(_));
        let is_last = index + 1 == rows.len()
            || matches!(rows[index + 1], Row::Table(_))
            || rows[index].first().is_some_and(&is_break);
        if is_table {
            start = index + 1;
        } else if is_last {
            shift(&mut rows[start..=index]);
            start = index + 1;
        }
    }
}

fn shift(rows: &mut [Row]) {
    let mut ends: Vec<&mut Finish> = rows
        .iter_mut()
        .filter_map(|row| match row {
            Row::Piece(piece) => Some(&mut piece.finish),
            Row::Table(_) => None,
        })
        .collect();
    let from = ends.iter().rposition(|end| **end == Finish::Same);
    for index in from.unwrap_or(0)..ends.len() {
        let next = ends.get(index + 1).map(|end| (**end).clone());
        *ends[index] = next.unwrap_or(Finish::Same);
    }
}

impl Build<'_> {
    /// Применяет абзацы одного места по порядку. Возвращает первый абзац
    /// каждой строки.
    pub fn place_rows(
        &mut self,
        rows: Vec<Row>,
        place: Place,
    ) -> Result<Vec<ParagraphId>, EditError> {
        let mut placed = Vec::with_capacity(rows.len());
        let anchors: Vec<Option<ParagraphId>> = rows.iter().map(Row::first).collect();
        let mut last = None;
        for (index, row) in rows.into_iter().enumerate() {
            let piece = match row {
                Row::Table(id) => {
                    placed.push(id);
                    continue;
                }
                Row::Piece(piece) => piece,
            };
            let mark = match piece.finish {
                Finish::Same => None,
                Finish::Marked(mark) => Some(mark),
            };
            match piece.source {
                Source::Own(id) => {
                    last = Some(id);
                    placed.push(id);
                    if let Some(carried) = piece.content {
                        self.fill(id, carried)?;
                    }
                    if mark.is_some() {
                        self.run(Operation::Mark(id, mark))?;
                    }
                }
                Source::New {
                    style,
                    format,
                    list,
                } => {
                    let next = anchors[index..].iter().flatten().next();
                    let at = match (next, last) {
                        (Some(next), _) => self.work().index_of(*next)?,
                        (None, Some(last)) => self.work().index_of(last)? + 1,
                        (None, None) => self.work().paragraphs().len(),
                    };
                    let id = ParagraphId(self.work().next_id);
                    let paragraph = Paragraph {
                        place,
                        style,
                        format,
                        list,
                        mark,
                        ..Paragraph::new(id, "")
                    };
                    self.run(Operation::Insert {
                        index: at,
                        paragraph: Box::new(paragraph),
                    })?;
                    if let Some(carried) = piece.content {
                        self.fill(id, carried)?;
                    }
                    last = Some(id);
                    placed.push(id);
                }
            }
        }
        Ok(placed)
    }

    /// Ставит содержимое, затем знаки новых сносок.
    fn fill(&mut self, id: ParagraphId, carried: Carried) -> Result<(), EditError> {
        let length = self.work().paragraph(id)?.len();
        self.run(Operation::Replace {
            paragraph: id,
            range: 0..length,
            with: carried.content,
        })?;
        for note in carried.notes {
            self.add_note(id, note)?;
        }
        Ok(())
    }
}

impl Piece {
    pub fn own(block: Block) -> Self {
        Self {
            source: Source::Own(block.first()),
            content: None,
            finish: Finish::Same,
        }
    }

    pub fn with(mut self, content: Fragment) -> Self {
        self.content = Some(Carried::own(content));
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::RevisionKind;

    fn row(id: Option<u32>, mark: Option<&str>) -> Row {
        let source = match id {
            Some(id) => Source::Own(ParagraphId(id)),
            None => Source::New {
                style: None,
                format: ParagraphFormat::default(),
                list: None,
            },
        };
        let finish = mark.map_or(Finish::Same, |id| {
            Finish::Marked(RevisionMark {
                id: id.to_owned(),
                kind: RevisionKind::Inserted,
                author: String::new(),
                created: String::new(),
                beneath: None,
            })
        });
        Row::Piece(Box::new(Piece {
            source,
            content: None,
            finish,
        }))
    }

    fn ends(rows: &[Row]) -> Vec<&str> {
        let ends = rows.iter().map(|row| match row {
            Row::Piece(piece) => match &piece.finish {
                Finish::Same => "",
                Finish::Marked(mark) => &mark.id,
            },
            Row::Table(_) => "|",
        });
        ends.collect()
    }

    #[test]
    fn the_last_end_is_never_marked() {
        let mut rows = [
            row(Some(0), None),
            row(None, Some("a")),
            row(None, Some("b")),
        ];
        settle_ends(&mut rows, |_| false);
        assert_eq!(ends(&rows), ["a", "b", ""]);
        let mut rows = [
            row(None, Some("a")),
            row(Some(0), None),
            row(Some(1), Some("b")),
            Row::Table(ParagraphId(2)),
            row(Some(3), None),
        ];
        settle_ends(&mut rows, |_| false);
        assert_eq!(ends(&rows), ["a", "b", "", "|", ""]);
    }
}
