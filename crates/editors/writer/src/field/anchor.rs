//! Служебные закладки, на которые ссылаются оглавление и перекрёстные ссылки.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use crate::{Document, EditError, Operation, ParagraphId, Selection};

/// Первый номер служебной закладки. Word пишет девять цифр.
const FIRST: u64 = 100_000_001;

/// Закладки одного абзаца.
type Marks = Vec<(Range<usize>, Arc<str>)>;

/// Закладки одного вида и следующий свободный номер.
pub(super) struct Anchors {
    prefix: &'static str,
    known: HashMap<ParagraphId, Marks>,
    next: u64,
}

impl Anchors {
    pub(super) fn new(document: &Document, prefix: &'static str) -> Self {
        let mut known: HashMap<_, Marks> = HashMap::new();
        let mut next = FIRST;
        for own in document
            .bookmarks()
            .into_iter()
            .filter(|own| own.is_hidden())
        {
            let digits = own
                .name
                .trim_start_matches(|symbol: char| !symbol.is_ascii_digit());
            if let Ok(number) = digits.parse::<u64>() {
                next = next.max(number.saturating_add(1));
            }
            if own.name.starts_with(prefix) && own.from.paragraph == own.to.paragraph {
                let range = own.from.offset..own.to.offset;
                known
                    .entry(own.from.paragraph)
                    .or_default()
                    .push((range, own.name));
            }
        }
        Self {
            prefix,
            known,
            next,
        }
    }

    /// Имя закладки на абзаце целиком и правка, которая её ставит. Подходит
    /// любая закладка этого вида внутри абзаца: заголовок могли дописать.
    pub(super) fn paragraph(
        &mut self,
        document: &Document,
        id: ParagraphId,
    ) -> Result<(Arc<str>, Vec<Operation>), EditError> {
        if let Some((_, name)) = self.known.get(&id).and_then(|known| known.first()) {
            return Ok((name.clone(), Vec::new()));
        }
        let end = document.paragraph(id)?.len();
        self.create(document, id, 0..end)
    }

    /// Имя закладки ровно на этом тексте.
    pub(super) fn range(
        &mut self,
        document: &Document,
        id: ParagraphId,
        range: Range<usize>,
    ) -> Result<(Arc<str>, Vec<Operation>), EditError> {
        let mut known = self.known.get(&id).into_iter().flatten();
        match known.find(|(own, _)| *own == range) {
            Some((_, name)) => Ok((name.clone(), Vec::new())),
            None => self.create(document, id, range),
        }
    }

    fn create(
        &mut self,
        document: &Document,
        id: ParagraphId,
        range: Range<usize>,
    ) -> Result<(Arc<str>, Vec<Operation>), EditError> {
        let name: Arc<str> = format!("{}{}", self.prefix, self.next).into();
        self.next = self.next.saturating_add(1);
        let steps = document.restyle_text(&Selection::within(id, range.clone()), |format| {
            crate::bookmark::add(format, &name, None);
        })?;
        let known = self.known.entry(id).or_default();
        known.push((range, name.clone()));
        Ok((name, steps))
    }
}
