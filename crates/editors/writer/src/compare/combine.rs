//! Объединение правок двух рецензентов одного документа. Исходный текст у них
//! общий, поэтому вставки и удаления переносятся по его местам.

use std::collections::BTreeSet;

use ro_comments::{CommentId, Remark, free_id};
use ro_difference::compare;

use super::blocks::{Block, entries, place_in};
use super::build::Build;
use super::carry::Carried;
use super::pieces::{Finish, Piece, Row, Source};
use super::streams::{Insert, Stream, is_added_end, is_original};
use super::tables::{table_block, table_of};
use crate::{Comment, Document, EditError, Operation, Paragraph, ParagraphId, Place, RevisionKind};

/// Абзацы одного исходного абзаца, таблица или поле.
struct Group {
    blocks: Vec<Block>,
    /// Исходный текст: по нему группы двух экземпляров находят друг друга.
    original: Vec<String>,
}

fn original(paragraph: &Paragraph) -> String {
    let mut at = 0;
    let runs = paragraph.content.runs().iter();
    let parts = runs.filter_map(|run| {
        let start = at;
        at += run.len;
        is_original(&run.format).then(|| &paragraph.text()[start..at])
    });
    parts.collect()
}

fn groups(document: &Document, place: Place) -> Result<Vec<Group>, EditError> {
    let mut output: Vec<Group> = Vec::new();
    let mut is_open = false;
    for entry in entries(document, place, &|_| None) {
        let block = entry.block;
        let paragraph = document.paragraph(block.first())?;
        match block {
            Block::Paragraph(_) => {
                let text = original(paragraph);
                match output.last_mut().filter(|_| is_open) {
                    Some(group) => {
                        group.blocks.push(block);
                        if let Some(last) = group.original.last_mut() {
                            last.push_str(&text);
                        }
                    }
                    None => output.push(Group {
                        blocks: vec![block],
                        original: vec![text],
                    }),
                }
                is_open = is_added_end(paragraph);
            }
            Block::Table(_) => {
                let Place::Cell { table, .. } = paragraph.place else {
                    continue;
                };
                let all = document.paragraphs().iter();
                let own = all.filter(|own| place_in(document, table as usize, own.place).is_some());
                output.push(Group {
                    blocks: vec![block],
                    original: own.map(original).collect(),
                });
                is_open = false;
            }
            Block::Fixed(_) => {
                output.push(Group {
                    blocks: vec![block],
                    original: Vec::new(),
                });
                is_open = false;
            }
        }
    }
    Ok(output)
}

/// Абзац, который заканчивается в одном из экземпляров.
struct Part {
    end: Option<(bool, ParagraphId)>,
    content: Carried,
    finish: Finish,
}

impl Build<'_> {
    pub(super) fn combine_place(
        &mut self,
        other: &Document,
        place: Place,
        to: Place,
    ) -> Result<(), EditError> {
        let old = groups(self.work(), place)?;
        let new = groups(other, to)?;
        let key = |group: &Group| {
            let kind = std::mem::discriminant(&group.blocks[0]);
            (kind, group.original.clone())
        };
        let (a, b): (Vec<_>, Vec<_>) =
            (old.iter().map(key).collect(), new.iter().map(key).collect());
        let mut rows: Vec<Row> = Vec::new();
        let mut tables = Vec::new();
        for step in compare(&a, &b) {
            if !step.is_same {
                self.losses.skipped += step.old.len().max(step.new.len());
                rows.extend(old[step.old].iter().flat_map(untouched));
                continue;
            }
            for (own, theirs) in old[step.old].iter().zip(&new[step.new]) {
                let pair = (table_block(own.blocks[0]), table_block(theirs.blocks[0]));
                if let (Some(own), Some(theirs)) = pair {
                    tables.push((own, theirs));
                }
                match (own.blocks[0], self.merged(other, own, theirs)?) {
                    (Block::Paragraph(_), Some(merged)) => rows.extend(merged),
                    _ => rows.extend(untouched(own)),
                }
            }
        }
        self.place_rows(rows, place)?;
        for (own, theirs) in tables {
            self.combine_table(other, (place, own), (to, theirs))?;
        }
        Ok(())
    }

    fn combine_table(
        &mut self,
        other: &Document,
        (place, own): (Place, ParagraphId),
        (to, theirs): (Place, ParagraphId),
    ) -> Result<(), EditError> {
        let table = table_of(self.work(), place, own)? as u32;
        let revised = table_of(other, to, theirs)? as u32;
        let shape = |document: &Document, table: u32| {
            let table = &document.tables[table as usize];
            (table.rows, table.columns, table.spans.clone())
        };
        if shape(self.work(), table) != shape(other, revised) {
            self.losses.skipped += 1;
            return Ok(());
        }
        let places = self.work().paragraphs().iter().map(|own| own.place);
        let places: BTreeSet<(u32, u32)> = places
            .filter_map(|place| match place {
                Place::Cell {
                    table: known,
                    row,
                    column,
                } if known == table => Some((row, column)),
                _ => None,
            })
            .collect();
        for (row, column) in places {
            let place = |table| Place::Cell { table, row, column };
            self.combine_place(other, place(table), place(revised))?;
        }
        Ok(())
    }

    /// Абзацы группы с правками обоих экземпляров. `None` — менять нечего или
    /// части нельзя совместить.
    fn merged(
        &mut self,
        other: &Document,
        own: &Group,
        theirs: &Group,
    ) -> Result<Option<Vec<Row>>, EditError> {
        let is_paragraphs = |group: &Group| matches!(group.blocks[0], Block::Paragraph(_));
        if !is_paragraphs(own) || !is_paragraphs(theirs) {
            return Ok(None);
        }
        let reviewed: Vec<&Paragraph> = paragraphs(other, theirs)?;
        let is_reviewed = reviewed.iter().any(|paragraph| {
            let mut runs = paragraph.content.runs().iter();
            paragraph.mark.is_some()
                || runs.any(|run| run.format.revision.is_some() || !run.format.comments.is_empty())
        });
        if !is_reviewed {
            return Ok(None);
        }
        let (mine, last) = {
            let known = paragraphs(self.work(), own)?;
            let last = known.last().map(|own| (own.id, own.mark.clone()));
            (Stream::new(&known)?, last)
        };
        let Some((last, last_mark)) = last else {
            return Ok(None);
        };
        let their_mark = reviewed.last().and_then(|own| own.mark.clone());
        let theirs = Stream::new(&reviewed)?;
        // Сноски и незнакомые части между абзацами не переносятся.
        let splits = theirs
            .inserts
            .iter()
            .any(|(_, insert)| matches!(insert, Insert::End(..)));
        if mine.length != theirs.length
            || (splits && !mine.objects().all(crate::InlineObject::is_removable))
        {
            self.losses.skipped += 1;
            return Ok(None);
        }
        let mut parts = self.weave(other, &mine, &theirs)?;
        let finish = match (last_mark, their_mark) {
            (None, Some(mark)) if mark.kind == RevisionKind::Deleted => {
                Finish::Marked(self.renamed(&mark))
            }
            _ => Finish::Same,
        };
        if let Some(part) = parts.last_mut() {
            part.end = Some((true, last));
            part.finish = finish;
        }
        let mut rows = Vec::new();
        for part in parts {
            let source = match part.end {
                Some((true, id)) => Source::Own(id),
                Some((false, id)) => self.like(other, other.paragraph(id)?)?,
                None => continue,
            };
            rows.push(Row::Piece(Box::new(Piece {
                source,
                content: Some(part.content),
                finish: part.finish,
            })));
        }
        Ok(Some(rows))
    }

    /// Общий текст с вставками и удалениями обоих экземпляров.
    fn weave(
        &mut self,
        other: &Document,
        mine: &Stream,
        theirs: &Stream,
    ) -> Result<Vec<Part>, EditError> {
        let bounds: BTreeSet<usize> = mine.bounds().chain(theirs.bounds()).collect();
        let bounds: Vec<usize> = bounds.into_iter().collect();
        let blank = || Part {
            end: None,
            content: Carried::default(),
            finish: Finish::Same,
        };
        let mut parts = vec![blank()];
        for (index, at) in bounds.iter().enumerate() {
            let mut fresh: Vec<Insert> = Vec::new();
            for insert in theirs.inserts_at(*at) {
                if !mine.inserts_at(*at).any(|own| own.repeats(insert)) {
                    fresh.push(insert.clone());
                }
            }
            let own = mine.inserts_at(*at).map(|insert| (true, insert.clone()));
            let all: Vec<_> = own
                .chain(fresh.into_iter().map(|own| (false, own)))
                .collect();
            for (is_own, insert) in all {
                let content = match (is_own, insert) {
                    (true, Insert::Text(text)) => Carried::own(text),
                    (false, Insert::Text(text)) => self.carry(other, &text, None),
                    (_, Insert::End(id, mark)) => {
                        let mark = if is_own { mark } else { self.renamed(&mark) };
                        if let Some(part) = parts.last_mut() {
                            part.end = Some((is_own, id));
                            part.finish = match is_own {
                                true => Finish::Same,
                                false => Finish::Marked(mark),
                            };
                        }
                        parts.push(blank());
                        continue;
                    }
                };
                if let Some(part) = parts.last_mut() {
                    part.content.push(content);
                }
            }
            let Some(next) = bounds.get(index + 1) else {
                continue;
            };
            let text = mine.part(*at, *next)?;
            let reviewed = theirs.part(*at, *next)?.format_after(0);
            let mark = reviewed.revision.as_ref().map(|mark| self.renamed(mark));
            let comments: Vec<CommentId> = reviewed
                .comments
                .iter()
                .filter_map(|id| self.known.comments.get(id).copied())
                .collect();
            let text = text.restyle(|format| {
                if format.revision.is_none() {
                    format.revision.clone_from(&mark);
                }
                format.comments.extend(&comments);
                format.comments.sort_unstable();
                format.comments.dedup();
            });
            if let Some(part) = parts.last_mut() {
                part.content.push(Carried::own(text));
            }
        }
        Ok(parts)
    }

    /// Готовит обсуждения другого экземпляра. Одинаковые не повторяются.
    pub(super) fn take_comments(&mut self, other: &Document) -> Result<(), EditError> {
        let mut comments = self.work().comments.clone();
        let ranges = other.comment_ranges();
        for theirs in &other.comments {
            let Some(first) = theirs.thread.remarks().next() else {
                continue;
            };
            let mut next = free_id(
                comments.iter().map(|own| &own.thread),
                &ro_session::Lane::HOST.range(),
            );
            let is_same = |a: &Remark, b: &Remark| a.signature == b.signature && a.text == b.text;
            let mut own = comments.iter_mut().map(|own| &mut own.thread);
            if let Some(own) = own.find(|own| is_same(&own.remark, first)) {
                self.known.comments.insert(first.id, own.id());
                for reply in &theirs.thread.replies {
                    if own.replies.iter().any(|known| is_same(known, reply)) {
                        continue;
                    }
                    own.replies.push(Remark {
                        id: next,
                        source: None,
                        ..reply.clone()
                    });
                    next = CommentId(next.0.saturating_add(1));
                }
                continue;
            }
            if !ranges.contains_key(&first.id) {
                self.losses.skipped += 1;
                continue;
            }
            self.known.comments.insert(first.id, next);
            let mut thread = theirs.thread.clone();
            for remark in thread.remarks_mut() {
                remark.id = next;
                remark.source = None;
                next = CommentId(next.0.saturating_add(1));
            }
            comments.push(Comment {
                thread,
                paragraph: None,
            });
        }
        match comments == self.work().comments {
            true => Ok(()),
            false => self.run(Operation::SetComments(comments)),
        }
    }
}

fn paragraphs<'a>(document: &'a Document, group: &Group) -> Result<Vec<&'a Paragraph>, EditError> {
    let ids = group.blocks.iter().map(|block| block.first());
    ids.map(|id| document.paragraph(id)).collect()
}

fn untouched(group: &Group) -> Vec<Row> {
    let rows = group.blocks.iter().map(|block| match block {
        Block::Paragraph(_) => Row::Piece(Box::new(Piece::own(*block))),
        _ => Row::Table(block.first()),
    });
    rows.collect()
}
