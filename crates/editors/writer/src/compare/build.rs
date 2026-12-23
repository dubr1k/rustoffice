//! Рабочая копия документа, на которой по шагам собирается правка.

use std::collections::HashMap;

use ro_comments::Signature;
use ro_i18n::Phrase;

use super::blocks::{Block, Pair, align, entries};
use super::carry::{Carried, Known};
use super::content::Content;
use super::pieces::{Finish, Piece, Row, Source, settle_ends};
use super::{Compared, Comparison, Losses};
use crate::{
    BandPlace, Document, EditError, Operation, Paragraph, ParagraphId, Place, RevisionKind,
    RevisionMark, WriterTransaction,
};

pub(super) struct Build<'a> {
    work: Document,
    operations: Vec<Operation>,
    /// Открытый колонтитул рабочей копии.
    band: Option<BandPlace>,
    own: Compared<'a>,
    pub other: Compared<'a>,
    reviewer: Signature,
    /// Последний занятый номер исправления.
    marks: u64,
    renamed: HashMap<(String, String), String>,
    pub known: Known,
    pub losses: Losses,
}

/// Таблицы, которые правятся после абзацев вокруг них.
enum Later {
    Compare(ParagraphId, ParagraphId),
    Strike(ParagraphId),
    /// Место среди строк, над которым встанет таблица другого документа.
    Add(usize, ParagraphId),
}

impl<'a> Build<'a> {
    pub fn new(own: Compared<'a>, other: Compared<'a>, reviewer: Signature) -> Self {
        let work = own.document.clone();
        let all = work.paragraphs().iter().chain(work.hidden_paragraphs());
        let marks = all.flat_map(Paragraph::revisions);
        let numbers = marks
            .flat_map(RevisionMark::chain)
            .filter_map(|mark| mark.id.strip_prefix('n')?.parse::<u64>().ok());
        Self {
            marks: numbers.max().unwrap_or(0),
            work,
            operations: Vec::new(),
            band: None,
            own,
            other,
            reviewer,
            renamed: HashMap::new(),
            known: Known::default(),
            losses: Losses::default(),
        }
    }

    pub fn work(&self) -> &Document {
        &self.work
    }

    pub fn is_body(&self) -> bool {
        self.band.is_none()
    }

    pub fn enter(&mut self, place: Option<BandPlace>) -> Result<(), EditError> {
        match place {
            Some(place) => self.work.enter_band(place)?,
            None => drop(self.work.leave_band()),
        }
        self.band = place;
        Ok(())
    }

    pub fn run(&mut self, operation: Operation) -> Result<(), EditError> {
        self.work.run(&operation)?;
        self.operations.push(match self.band {
            Some(place) => Operation::Within(place, Box::new(operation)),
            None => operation,
        });
        Ok(())
    }

    pub fn finish(self, label: Phrase) -> Comparison {
        Comparison {
            edit: WriterTransaction::new(label, self.operations),
            losses: self.losses,
        }
    }

    fn next_mark(&mut self) -> String {
        self.marks = self.marks.saturating_add(1);
        format!("n{}", self.marks)
    }

    pub fn mark(&mut self, kind: RevisionKind) -> RevisionMark {
        RevisionMark {
            id: self.next_mark(),
            kind,
            author: self.reviewer.author.clone(),
            created: self.reviewer.created.clone(),
            beneath: None,
        }
    }

    /// То же исправление под номером, свободным в этом документе.
    pub fn renamed(&mut self, mark: &RevisionMark) -> RevisionMark {
        let key = (mark.id.clone(), mark.author.clone());
        let id = match self.renamed.get(&key) {
            Some(known) => known.clone(),
            None => {
                let id = self.next_mark();
                self.renamed.insert(key, id.clone());
                id
            }
        };
        let beneath = mark.beneath.as_deref();
        RevisionMark {
            id,
            beneath: beneath.map(|mark| Box::new(self.renamed(mark))),
            ..mark.clone()
        }
    }

    /// Сравнивает абзацы и таблицы одного места.
    pub fn compare_place(
        &mut self,
        other: &Document,
        place: Place,
        to: Place,
    ) -> Result<(), EditError> {
        let old = entries(&self.work, place, self.own.resource);
        let new = entries(other, to, self.other.resource);
        let mut rows = Vec::new();
        let mut later = Vec::new();
        for pair in align(&old, &new) {
            let row = match pair {
                Pair::Same(Block::Paragraph(id), _) => {
                    Row::Piece(Box::new(Piece::own(Block::Paragraph(id))))
                }
                Pair::Same(own, _) | Pair::Changed(own @ Block::Fixed(_), _) => {
                    Row::Table(own.first())
                }
                Pair::Changed(Block::Table(own), theirs) => {
                    later.push(Later::Compare(own, theirs.first()));
                    Row::Table(own)
                }
                Pair::Changed(own, theirs) => {
                    let theirs = other.paragraph(theirs.first())?;
                    let content = self.changed(other, own.first(), theirs)?;
                    Row::Piece(Box::new(Piece {
                        content: Some(content),
                        ..Piece::own(own)
                    }))
                }
                Pair::Removed(Block::Fixed(id)) => {
                    self.losses.skipped += 1;
                    Row::Table(id)
                }
                Pair::Removed(Block::Table(id)) => {
                    later.push(Later::Strike(id));
                    Row::Table(id)
                }
                Pair::Removed(own) => {
                    let mark = self.mark(RevisionKind::Deleted);
                    let content = self.work.paragraph(own.first())?.content.clone();
                    let content = content.restyle(|format| format.revision = Some(mark.clone()));
                    Row::Piece(Box::new(Piece {
                        finish: Finish::Marked(mark),
                        ..Piece::own(own).with(content)
                    }))
                }
                Pair::Added(Block::Fixed(_)) => {
                    self.losses.skipped += 1;
                    continue;
                }
                Pair::Added(theirs) => {
                    let paragraph = other.paragraph(theirs.first())?;
                    let mark = self.mark(RevisionKind::Inserted);
                    let is_table = matches!(theirs, Block::Table(_));
                    let (source, content) = match is_table {
                        true => {
                            later.push(Later::Add(rows.len(), theirs.first()));
                            let source = Source::New {
                                style: None,
                                format: crate::ParagraphFormat::default(),
                                list: None,
                            };
                            (source, Carried::default())
                        }
                        false => (
                            self.like(other, paragraph)?,
                            self.carry(other, &paragraph.content, Some(&mark)),
                        ),
                    };
                    Row::Piece(Box::new(Piece {
                        source,
                        content: Some(content),
                        finish: Finish::Marked(mark),
                    }))
                }
            };
            rows.push(row);
        }
        self.settle(&mut rows);
        let placed = self.place_rows(rows, place)?;
        for step in later {
            match step {
                Later::Compare(own, theirs) => {
                    self.compare_table(other, (place, own), (to, theirs))?;
                }
                Later::Strike(own) => self.strike_table(place, own)?,
                Later::Add(row, theirs) => {
                    self.add_table(other, (place, placed[row]), (to, theirs))?;
                }
            }
        }
        Ok(())
    }

    pub fn settle(&self, rows: &mut [Row]) {
        settle_ends(rows, |id| {
            let paragraph = self.work.paragraph(id);
            paragraph.is_ok_and(|paragraph| paragraph.section.is_some())
        });
    }

    /// Абзац с удалёнными и вставленными словами.
    fn changed(
        &mut self,
        other: &Document,
        own: ParagraphId,
        theirs: &Paragraph,
    ) -> Result<Carried, EditError> {
        let own = self.work.paragraph(own)?.content.clone();
        let steps = {
            let old = Content::new(&own, &self.work, self.own.resource);
            old.changes(&Content::of(theirs, other, self.other.resource))
        };
        let mut output = Carried::default();
        for step in steps {
            let old = own.slice(step.old)?;
            if step.is_same {
                output.push(Carried::own(old));
                continue;
            }
            if !old.is_empty() {
                let mark = self.mark(RevisionKind::Deleted);
                let old = old.restyle(|format| format.revision = Some(mark.clone()));
                output.push(Carried::own(old));
            }
            let new = theirs.content.slice(step.new)?;
            if !new.is_empty() {
                let mark = self.mark(RevisionKind::Inserted);
                let new = self.carry(other, &new, Some(&mark));
                output.push(new);
            }
        }
        Ok(output)
    }

    pub fn resources(&self) -> (super::ReadResource<'a>, super::ReadResource<'a>) {
        (self.own.resource, self.other.resource)
    }
}
