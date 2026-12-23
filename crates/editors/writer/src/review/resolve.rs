//! Принятие и отклонение исправлений.

use std::ops::Range;

use ro_i18n::Phrase;

use super::rebuild::{End, Part, Rebuilt};
use super::spans::Revised;
use crate::{
    BandPlace, Document, EditError, Operation, Position, RevisionKind, RevisionMark, Selection,
    WriterSession, WriterTransaction,
};

/// Какие исправления решают. Пустой отбор означает все исправления документа.
#[derive(Debug, Clone, Default)]
pub struct ReviewScope {
    /// Начало, конец и входит ли в отрезок конец последнего абзаца.
    pub range: Option<(Position, Position, bool)>,
    pub author: Option<String>,
    pub id: Option<String>,
}

impl ReviewScope {
    pub fn one(revised: &Revised) -> Self {
        Self {
            range: Some((revised.start, revised.end, revised.with_end)),
            ..Self::default()
        }
    }

    fn picks(&self, mark: &RevisionMark) -> bool {
        self.id.as_ref().is_none_or(|id| *id == mark.id)
            && self.author.as_ref().is_none_or(|name| *name == mark.author)
    }
}

/// Что останется от пометки. `None` — текст с ней исчезает.
pub(super) fn settled(
    mark: &RevisionMark,
    accept: bool,
    picks: &dyn Fn(&RevisionMark) -> bool,
) -> Option<Option<RevisionMark>> {
    let beneath = match &mark.beneath {
        Some(beneath) => settled(beneath, accept, picks)?,
        None => None,
    };
    if !picks(mark) {
        return Some(Some(RevisionMark {
            beneath: beneath.map(Box::new),
            ..mark.clone()
        }));
    }
    ((mark.kind == RevisionKind::Inserted) == accept).then_some(beneath)
}

impl Document {
    /// Отбор для выделения. Без него это исправление у курсора.
    pub fn review_scope(&self, selection: &Selection) -> Option<ReviewScope> {
        if selection.is_caret() {
            return self
                .revision_at(selection)
                .map(|known| ReviewScope::one(&known));
        }
        let (start, end) = self.ordered(selection);
        // Целые абзацы выделяют вместе с их концом.
        let is_whole = start.offset == 0
            && self
                .paragraph(end.paragraph)
                .is_ok_and(|paragraph| paragraph.len() == end.offset);
        let scope = ReviewScope {
            range: Some((start, end, is_whole)),
            ..ReviewScope::default()
        };
        self.has_picked(&scope).then_some(scope)
    }

    fn has_picked(&self, scope: &ReviewScope) -> bool {
        let Ok((range, places)) = self.reviewed(scope) else {
            return false;
        };
        range.zip(places).any(|(index, (inside, with_end))| {
            let paragraph = &self.paragraphs()[index];
            let marked = with_end && paragraph.mark.is_some();
            let mut at = 0;
            marked
                || paragraph.content.runs().iter().any(|run| {
                    let start = at;
                    at += run.len;
                    run.format.revision.is_some() && start < inside.end && inside.start < at
                })
        })
    }

    /// Абзацы отбора: какая часть текста входит и входит ли конец.
    #[allow(clippy::type_complexity)]
    fn reviewed(
        &self,
        scope: &ReviewScope,
    ) -> Result<(Range<usize>, Vec<(Range<usize>, bool)>), EditError> {
        let count = self.paragraphs().len();
        let Some((start, end, with_end)) = scope.range else {
            let all = self.paragraphs().iter().map(|p| (0..p.len(), true));
            return Ok((0..count, all.collect()));
        };
        let first = self.index_of(start.paragraph)?;
        let last = self.index_of(end.paragraph)?;
        let places = (first..=last).map(|index| {
            let from = if index == first { start.offset } else { 0 };
            let to = match index == last {
                true => end.offset,
                false => self.paragraphs()[index].len(),
            };
            (from..to, index < last || with_end)
        });
        Ok((first..last + 1, places.collect()))
    }

    /// Решает исправления открытой части документа.
    fn settle_story(&self, scope: &ReviewScope, accept: bool) -> Result<Rebuilt, EditError> {
        let picks = |mark: &RevisionMark| scope.picks(mark);
        let change = |mark: Option<&RevisionMark>| match mark {
            Some(mark) => settled(mark, accept, &picks),
            None => Some(None),
        };
        let (range, places) = self.reviewed(scope)?;
        let mut parts = Vec::new();
        for (index, (inside, with_end)) in range.zip(places) {
            let paragraph = &self.paragraphs()[index];
            if paragraph.revisions().next().is_none() {
                continue;
            }
            let end = match with_end {
                true => change(paragraph.mark.as_ref()).map_or(End::Join, End::Keep),
                false => End::Keep(paragraph.mark.clone()),
            };
            parts.push(Part::new(self, index, inside, end, change)?);
        }
        self.rebuild(parts)
    }

    /// Принимает или отклоняет исправления. Место `caret` после правки
    /// остаётся у того же текста.
    pub fn resolve_revisions(
        &self,
        scope: &ReviewScope,
        accept: bool,
        caret: Option<Position>,
    ) -> Result<WriterTransaction, EditError> {
        self.refuse_protected()?;
        self.settle_all(scope, accept, caret)
    }

    fn settle_all(
        &self,
        scope: &ReviewScope,
        accept: bool,
        caret: Option<Position>,
    ) -> Result<WriterTransaction, EditError> {
        let mut operations = Vec::new();
        // Исправления колонтитулов решают вместе с текстом документа.
        if scope.range.is_none() && self.open_band().is_none() {
            let places = self.sections().flat_map(|(end, section)| {
                let bands = section.bands.iter().enumerate();
                bands.filter_map(move |(index, band)| {
                    let band = band.as_ref().filter(|band| !band.is_protected)?;
                    let mut paragraphs = band.story.paragraphs.iter();
                    let is_marked = paragraphs.any(|p| p.revisions().next().is_some());
                    is_marked.then_some(BandPlace { end, index })
                })
            });
            for place in places {
                let mut document = self.clone();
                document.enter_band(place)?;
                let inner = document.settle_story(scope, accept)?.operations;
                let inner = inner.into_iter().map(Box::new);
                operations.extend(inner.map(|operation| Operation::Within(place, operation)));
            }
        }
        let body = self.settle_story(scope, accept)?;
        let caret = caret.map(|caret| Selection::caret(body.position(caret)));
        operations.extend(body.operations);
        let is_one = scope.range.is_some() || scope.id.is_some();
        let label = match (accept, is_one) {
            (true, true) => Phrase::new("Принятие исправления", "Accept change"),
            (false, true) => Phrase::new("Отклонение исправления", "Reject change"),
            (true, false) => Phrase::new("Принятие всех исправлений", "Accept all changes"),
            (false, false) => Phrase::new("Отклонение всех исправлений", "Reject all changes"),
        };
        let mut edit = WriterTransaction::new(label, operations);
        if !edit.operations.is_empty() {
            edit.selection = caret;
        }
        Ok(edit)
    }

    /// Принимает или отклоняет одно исправление во всём документе.
    /// Остальные исправления не меняются.
    pub fn resolve_revision(&self, id: &str, accept: bool) -> Result<WriterTransaction, EditError> {
        let scope = ReviewScope {
            id: Some(id.to_owned()),
            ..ReviewScope::default()
        };
        self.resolve_revisions(&scope, accept, None)
    }

    /// Документ, в котором приняты или отклонены все исправления: итоговый
    /// или исходный вид.
    pub fn without_revisions(&self, accept: bool) -> Result<Document, EditError> {
        let edit = self.settle_all(&ReviewScope::default(), accept, None)?;
        // Ограничение относится к самому документу, а не к его виду.
        let mut document = self.clone();
        let protection = document.protection.take();
        let mut session = WriterSession::new(document);
        session.commit(edit)?;
        let mut document = session.model().clone();
        document.protection = protection;
        Ok(document)
    }
}
