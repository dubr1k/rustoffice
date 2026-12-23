//! Исходный текст абзацев и правки рецензента по местам этого текста.

use crate::{EditError, Fragment, Paragraph, ParagraphId, RevisionKind, RevisionMark, TextFormat};

fn is_inserted(mark: Option<&RevisionMark>) -> bool {
    mark.is_some_and(|mark| mark.chain().any(|mark| mark.kind == RevisionKind::Inserted))
}

/// Был ли такой текст в исходном документе.
pub(super) fn is_original(format: &TextFormat) -> bool {
    !is_inserted(format.revision.as_ref())
}

/// Добавлен ли конец абзаца: в исходном документе следующий продолжал этот.
pub(super) fn is_added_end(paragraph: &Paragraph) -> bool {
    paragraph.section.is_none() && is_inserted(paragraph.mark.as_ref())
}

/// Вставка рецензента.
#[derive(Debug, Clone)]
pub(super) enum Insert {
    Text(Fragment),
    End(ParagraphId, RevisionMark),
}

impl Insert {
    /// Та же вставка того же автора уже есть в другом экземпляре.
    pub fn repeats(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Text(a), Self::Text(b)) => {
                let author = |own: &Fragment| {
                    let mark = own.runs().first()?.format.revision.as_ref()?;
                    Some((mark.author.clone(), mark.created.clone()))
                };
                a.text() == b.text() && author(a) == author(b)
            }
            (Self::End(_, a), Self::End(_, b)) => a.author == b.author && a.created == b.created,
            _ => false,
        }
    }
}

/// Абзацы, которые в исходном документе были одним.
#[derive(Debug, Default)]
pub(super) struct Stream {
    /// Части исходного текста и их места.
    kept: Vec<(usize, Fragment)>,
    pub inserts: Vec<(usize, Insert)>,
    pub length: usize,
}

impl Stream {
    pub fn new(paragraphs: &[&Paragraph]) -> Result<Self, EditError> {
        let mut output = Self::default();
        for (index, paragraph) in paragraphs.iter().enumerate() {
            let mut at = 0;
            for run in paragraph.content.runs() {
                let part = paragraph.content.slice(at..at + run.len)?;
                at += run.len;
                if is_original(&run.format) {
                    output.kept.push((output.length, part));
                    output.length += run.len;
                } else {
                    let insert = Insert::Text(part);
                    output.inserts.push((output.length, insert));
                }
            }
            if let Some(mark) = &paragraph.mark
                && index + 1 < paragraphs.len()
            {
                let insert = Insert::End(paragraph.id, mark.clone());
                output.inserts.push((output.length, insert));
            }
        }
        Ok(output)
    }

    /// Границы частей исходного текста.
    pub fn bounds(&self) -> impl Iterator<Item = usize> {
        let kept = self.kept.iter().map(|(at, _)| *at);
        let inserts = self.inserts.iter().map(|(at, _)| *at);
        kept.chain(inserts).chain([self.length])
    }

    pub fn inserts_at(&self, at: usize) -> impl Iterator<Item = &Insert> {
        let own = self.inserts.iter().filter(move |(place, _)| *place == at);
        own.map(|(_, insert)| insert)
    }

    /// Часть исходного текста между соседними границами.
    pub fn part(&self, from: usize, to: usize) -> Result<Fragment, EditError> {
        let index = self.kept.partition_point(|(at, _)| *at <= from);
        let (at, part) = index
            .checked_sub(1)
            .and_then(|index| self.kept.get(index))
            .ok_or(EditError::InvalidFragment)?;
        part.slice(from - at..to - at)
    }

    pub fn objects(&self) -> impl Iterator<Item = &crate::InlineObject> {
        let kept = self.kept.iter().map(|(_, part)| part);
        let inserts = self.inserts.iter().filter_map(|(_, insert)| match insert {
            Insert::Text(part) => Some(part),
            Insert::End(..) => None,
        });
        kept.chain(inserts).flat_map(Fragment::objects)
    }
}
