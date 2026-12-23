//! Новое содержимое соседних абзацев: пометки, вырезанный текст и соединение
//! абзацев, у которых исчез конец.

use std::collections::HashMap;
use std::ops::Range;

use ro_i18n::Phrase;

use crate::{
    Document, EditError, Fragment, InlineObject, NoteKind, OBJECT, Operation, Paragraph,
    ParagraphId, Position, RevisionMark,
};

/// Что стало с концом абзаца.
pub(super) enum End {
    Keep(Option<RevisionMark>),
    /// Конец исчез, следующий абзац продолжает этот.
    Join,
}

/// Абзац после правки: прежний текст с новыми пометками и места, которые
/// надо вырезать.
pub(super) struct Part {
    pub index: usize,
    pub content: Fragment,
    pub cuts: Vec<Range<usize>>,
    pub end: End,
}

impl Part {
    /// Меняет исправления отрезка. `None` от `change` вырезает текст.
    pub fn new(
        document: &Document,
        index: usize,
        range: Range<usize>,
        end: End,
        change: impl Fn(Option<&RevisionMark>) -> Option<Option<RevisionMark>>,
    ) -> Result<Self, EditError> {
        let source = &document.paragraphs()[index].content;
        let mut content = source.slice(0..range.start)?;
        let mut cuts: Vec<Range<usize>> = Vec::new();
        let mut at = range.start;
        for run in source.slice(range.clone())?.runs() {
            let place = at..at + run.len;
            at = place.end;
            let piece = source.slice(place.clone())?;
            match change(run.format.revision.as_ref()) {
                Some(mark) => {
                    content.extend(piece.restyle(|format| format.revision.clone_from(&mark)));
                }
                None => {
                    content.extend(piece);
                    match cuts.last_mut() {
                        Some(last) if last.end == place.start => last.end = place.end,
                        _ => cuts.push(place),
                    }
                }
            }
        }
        content.extend(source.slice(range.end..source.len())?);
        Ok(Self {
            index,
            content,
            cuts,
            end,
        })
    }

    fn untouched(document: &Document, index: usize) -> Self {
        let paragraph = &document.paragraphs()[index];
        Self {
            index,
            content: paragraph.content.clone(),
            cuts: Vec::new(),
            end: End::Keep(paragraph.mark.clone()),
        }
    }

    /// Содержимое без вырезанного.
    fn kept(&self) -> Result<Fragment, EditError> {
        let mut output = Fragment::default();
        let mut at = 0;
        for cut in &self.cuts {
            output.extend(self.content.slice(at..cut.start)?);
            at = cut.end;
        }
        output.extend(self.content.slice(at..self.content.len())?);
        Ok(output)
    }

    /// Знаки сносок в вырезанном тексте.
    fn cut_notes(&self) -> Vec<usize> {
        let places = self.content.text().match_indices(OBJECT);
        places
            .zip(self.content.objects())
            .filter(|((at, _), object)| {
                NoteKind::of(object).is_some() && self.cuts.iter().any(|cut| cut.contains(at))
            })
            .map(|((at, _), _)| at)
            .collect()
    }
}

/// Куда переехал текст абзаца.
struct Move {
    cuts: Vec<Range<usize>>,
    to: ParagraphId,
    before: usize,
}

#[derive(Default)]
pub(crate) struct Rebuilt {
    pub operations: Vec<Operation>,
    moves: HashMap<ParagraphId, Move>,
}

impl Rebuilt {
    /// Прежнее место после правки.
    pub fn position(&self, at: Position) -> Position {
        let Some(known) = self.moves.get(&at.paragraph) else {
            return at;
        };
        let cut: usize = known
            .cuts
            .iter()
            .map(|cut| cut.end.min(at.offset).saturating_sub(cut.start))
            .sum();
        Position::new(known.to, known.before + at.offset - cut)
    }
}

/// Объект, который запись файла умеет переносить в другой абзац.
fn is_movable(object: &InlineObject) -> bool {
    object.is_removable()
}

impl Document {
    /// Можно ли соединить абзац со следующим.
    pub(super) fn joins_next(&self, index: usize) -> bool {
        let paragraph = &self.paragraphs()[index];
        let next = self.paragraphs().get(index + 1);
        paragraph.section.is_none() && next.is_some_and(|next| next.place == paragraph.place)
    }

    /// Операции, после которых абзацы получат новое содержимое. Части идут в
    /// порядке документа.
    pub(super) fn rebuild(&self, parts: Vec<Part>) -> Result<Rebuilt, EditError> {
        let mut output = Rebuilt::default();
        let mut parts = parts.into_iter().peekable();
        while let Some(part) = parts.next() {
            let mut index = part.index;
            let mut chain = vec![part];
            while matches!(chain.last(), Some(Part { end: End::Join, .. }))
                && self.joins_next(index)
            {
                index += 1;
                let next = parts.next_if(|next| next.index == index);
                chain.push(next.unwrap_or_else(|| Part::untouched(self, index)));
            }
            self.join(chain, &mut output)?;
        }
        Ok(output)
    }

    /// Собирает цепочку в один абзац. Остаётся первый, в котором есть текст:
    /// у него оформление, которое видел читатель.
    fn join(&self, chain: Vec<Part>, output: &mut Rebuilt) -> Result<(), EditError> {
        let contents: Vec<Fragment> = chain.iter().map(Part::kept).collect::<Result<_, _>>()?;
        let is_fixed = |content: &Fragment| !content.objects().iter().all(is_movable);
        let fixed: Vec<usize> = (0..contents.len())
            .filter(|at| is_fixed(&contents[*at]))
            .collect();
        if chain.len() > 1 && fixed.len() > 1 {
            return Err(EditError::Structure(Phrase::new(
                "соединение абзацев со сносками и полями пока недоступно",
                "joining paragraphs with footnotes or fields is not available yet",
            )));
        }
        let filled = contents.iter().position(|content| !content.is_empty());
        let look = filled.unwrap_or(chain.len() - 1);
        // Сноски, поля и формулы остаются на месте, текст переезжает к ним.
        let head = match chain.len() {
            1 => 0,
            _ => fixed.first().copied().unwrap_or(look),
        };
        let own = &self.paragraphs()[chain[head].index];
        let mut before = 0;
        for (part, content) in chain.iter().zip(&contents) {
            let source = &self.paragraphs()[part.index];
            output.moves.insert(
                source.id,
                Move {
                    cuts: part.cuts.clone(),
                    to: own.id,
                    before,
                },
            );
            before += content.len();
        }
        self.replace_part(&chain[head], &contents[head], &mut output.operations);
        let gather = |range: Range<usize>| {
            let mut all = Fragment::default();
            contents[range]
                .iter()
                .for_each(|content| all.extend(content.clone()));
            all
        };
        let length = contents[head].len();
        for (at, with) in [
            (length, gather(head + 1..contents.len())),
            (0, gather(0..head)),
        ] {
            if !with.is_empty() {
                output.operations.push(Operation::Replace {
                    paragraph: own.id,
                    range: at..at,
                    with,
                });
            }
        }
        if look != head {
            self.wear(own, &self.paragraphs()[chain[look].index], output);
        }
        for (at, part) in chain.iter().enumerate() {
            if at != head {
                self.absorb(part, own.id, &mut output.operations);
            }
        }
        let mark = match chain.into_iter().next_back().map(|part| part.end) {
            Some(End::Keep(mark)) => mark,
            _ => None,
        };
        if own.mark != mark {
            output.operations.push(Operation::Mark(own.id, mark));
        }
        Ok(())
    }

    fn replace_part(&self, part: &Part, content: &Fragment, operations: &mut Vec<Operation>) {
        let source = &self.paragraphs()[part.index];
        if *content == source.content {
            return;
        }
        let notes = part.cut_notes();
        let length = source.len() - notes.len() * OBJECT.len_utf8();
        // С конца: места предыдущих знаков не сдвигаются.
        let notes = notes.into_iter().rev();
        operations.extend(notes.map(|at| Operation::RemoveNote(Position::new(source.id, at))));
        operations.push(Operation::Replace {
            paragraph: source.id,
            range: 0..length,
            with: content.clone(),
        });
    }

    /// Убирает абзац, текст которого уже переехал.
    fn absorb(&self, part: &Part, into: ParagraphId, operations: &mut Vec<Operation>) {
        let source = &self.paragraphs()[part.index];
        self.replace_part(part, &Fragment::default(), operations);
        if source.section.is_some() {
            operations.push(Operation::Section(Some(source.id), None));
            operations.push(Operation::Section(Some(into), source.section.clone()));
        }
        operations.push(Operation::Remove {
            paragraph: source.id,
        });
    }

    /// Переносит на абзац оформление соседа, с которым он соединён.
    fn wear(&self, own: &Paragraph, look: &Paragraph, output: &mut Rebuilt) {
        output.operations.extend([
            Operation::SetStyle {
                paragraph: own.id,
                style: look.style.clone(),
            },
            Operation::SetList {
                paragraph: own.id,
                list: look.list.clone(),
            },
            Operation::ParagraphLayout(own.id, Box::new(look.format.clone())),
        ]);
    }
}
