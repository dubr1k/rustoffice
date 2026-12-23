//! Строки абзаца: текст, поля, ссылки, сноски, примечания и рисунки.

use std::sync::Arc;

use ro_manuscript as book;
use ro_manuscript::{Block, Comment, Note, Revision, RevisionKind, TextLook};

use super::looks::{self, twips};
use super::styles::Dress;
use super::{Writer, tables};
use crate::draw::{Item, Kind, Scene};
use crate::lost::Loss;
use crate::text::{Change, Line, Piece, Run};
use crate::{chart, ids, remarks};

fn revision(own: &Change) -> Revision {
    Revision {
        kind: match own.is_insertion {
            true => RevisionKind::Inserted,
            false => RevisionKind::Deleted,
        },
        author: own.author.clone(),
        date: own.moment.map_or_else(String::new, remarks::date),
    }
}

/// Первые буквы имени и фамилии.
fn initials(author: &str) -> String {
    let words = author.split_whitespace().take(3);
    words.filter_map(|word| word.chars().next()).collect()
}

/// Строка, которая собирается. Кусок ссылки копится отдельно.
#[derive(Default)]
struct Strip {
    pieces: Vec<book::Piece>,
    link: Option<(String, Vec<book::Piece>)>,
}

impl Strip {
    fn follow(&mut self, link: Option<&String>) {
        if self.link.as_ref().map(|own| &own.0) == link {
            return;
        }
        self.close();
        self.link = link.map(|own| (own.clone(), Vec::new()));
    }

    fn close(&mut self) {
        if let Some((target, pieces)) = self.link.take()
            && !pieces.is_empty()
        {
            self.pieces.push(book::Piece::Link(target, pieces));
        }
    }

    fn place(&mut self) -> &mut Vec<book::Piece> {
        match &mut self.link {
            Some((_, pieces)) => pieces,
            None => &mut self.pieces,
        }
    }
}

impl Writer<'_> {
    /// Куски строки. Таблицы и текст надписей уходят в `aside`: они встанут
    /// после абзаца.
    pub fn pieces(
        &mut self,
        line: &Line,
        dress: &Dress,
        aside: &mut Vec<Block>,
    ) -> Vec<book::Piece> {
        let mut strip = Strip::default();
        for run in &line.runs {
            self.follow_comment(run.comment, &mut strip);
            strip.follow(run.link.as_ref());
            self.run(run, dress, &mut strip, aside);
        }
        strip.close();
        strip.pieces
    }

    fn run(&mut self, run: &Run, dress: &Dress, strip: &mut Strip, aside: &mut Vec<Block>) {
        let size = run.letters.size.unwrap_or(dress.size);
        let mut look = looks::letters(&run.letters, size).over(&dress.text);
        look.revision = run.change.as_ref().map(revision);
        let field = |code: &str, look: TextLook| {
            let shown = book::Piece::Text("1".to_owned(), look);
            book::Piece::Field(code.to_owned(), vec![shown])
        };
        let piece = match &run.piece {
            Piece::Text(text) => return book::push(strip.place(), text, &look),
            Piece::Line => book::Piece::Break(book::Break::Line),
            Piece::Page => book::Piece::Break(book::Break::Page),
            Piece::Column => book::Piece::Break(book::Break::Column),
            Piece::PageNumber => field("PAGE", look),
            Piece::PageCount => field("NUMPAGES", look),
            Piece::Note(id) => {
                // Сноска внутри сноски — признак повреждённого файла.
                if self.depth > 0 {
                    return;
                }
                let own = self.file.get(Some(*id), &[ids::FOOTNOTE]);
                let storage = own.and_then(|own| own.reference(2)).unwrap_or(*id);
                let mut blocks = self.story(Some(storage));
                book::drop_leading_space(&mut blocks);
                self.book.notes.push(Note {
                    kind: self.notes,
                    blocks,
                });
                book::Piece::Note(self.book.notes.len() - 1, look)
            }
            Piece::Object(id) => {
                let own = self.file.get(Some(*id), &[ids::DRAWABLE_ATTACHMENT]);
                let id = own.and_then(|own| own.reference(1));
                if let Some(item) = id.and_then(|id| self.item(id)) {
                    let own = self.object(&item, book::Place::Inline, aside);
                    strip.place().extend(own);
                }
                return;
            }
        };
        strip.place().push(piece);
    }

    pub fn item(&mut self, id: u64) -> Option<Item> {
        Scene {
            file: self.file,
            texts: &mut self.texts,
            keeper: &mut self.lost,
        }
        .item(id)
    }

    /// Рисунки остаются в строке, остальное становится блоками после абзаца.
    pub fn object(
        &mut self,
        item: &Item,
        place: book::Place,
        aside: &mut Vec<Block>,
    ) -> Vec<book::Piece> {
        let picture = match &item.kind {
            Kind::Picture(own) => Some((own.data, own.crop)),
            Kind::Movie(own) => {
                self.lost.add(Loss::Media);
                own.poster.map(|own| (own, Default::default()))
            }
            Kind::Group(items) => {
                let mut output = Vec::new();
                for own in items {
                    // Места частей отсчитаны от угла группы.
                    let place = match place {
                        book::Place::Floating { left, top, wrap } => book::Place::Floating {
                            left: left + twips(own.place.x),
                            top: top + twips(own.place.y),
                            wrap,
                        },
                        book::Place::Inline => place,
                    };
                    output.extend(self.object(own, place, aside));
                }
                return output;
            }
            Kind::Table(id) => {
                match self.table(*id) {
                    Some((name, own)) => {
                        aside.extend(name.map(Block::Paragraph));
                        aside.push(Block::Table(own));
                    }
                    None => self.lost.add(Loss::Damaged),
                }
                None
            }
            Kind::Chart(id) => {
                if let Some(own) = chart::read(self.file, *id, &mut self.lost) {
                    self.lost.add(Loss::Charts);
                    aside.extend(tables::data(&own).map(Block::Table));
                }
                None
            }
            Kind::Figure(own) => {
                let body = own.body.as_ref();
                let blocks = body.map(|own| self.story(Some(own.storage)));
                let blocks = blocks.unwrap_or_default();
                let is_blank = blocks.iter().all(|own| match own {
                    Block::Paragraph(own) => own.is_empty(),
                    Block::Table(_) => false,
                });
                match is_blank {
                    true => self.lost.add(Loss::Shapes),
                    false => {
                        self.lost.add(Loss::TextBoxes);
                        aside.extend(blocks);
                    }
                }
                None
            }
            Kind::Remark(id) => {
                let known = self.comment(*id);
                let start = known.iter().map(|own| book::Piece::CommentStart(*own));
                let end = known.iter().map(|own| book::Piece::CommentEnd(*own));
                return start.chain(end).collect();
            }
        };
        let picture = picture.and_then(|(id, crop)| {
            let data = self.file.data(id)?;
            Some(book::Picture {
                extension: book::Picture::sniff(data)?,
                data: Arc::from(data),
                width: twips(item.place.width).max(1),
                height: twips(item.place.height).max(1),
                crop: [crop.left, crop.top, crop.right, crop.bottom].map(|own| own / 100),
                description: item.description.clone(),
                place,
            })
        });
        if picture.is_some() && item.place.turn != 0.0 {
            self.lost.add(Loss::Effect);
        }
        let picture = picture.map(book::Piece::Picture);
        match item.link.clone() {
            Some(link) => picture
                .map(|own| book::Piece::Link(link, vec![own]))
                .into_iter()
                .collect(),
            None => picture.into_iter().collect(),
        }
    }

    /// Номера примечания и ответов на него в документе.
    fn comment(&mut self, id: u64) -> Vec<usize> {
        const MAX_REPLIES: usize = 1_000;
        let file = self.file;
        let Some(own) = file.get(Some(id), &[ids::COMMENT]) else {
            return Vec::new();
        };
        let replies = own.references(4).take(MAX_REPLIES);
        let replies = replies.filter_map(|id| file.get(Some(id), &[ids::COMMENT]));
        let mut output = Vec::new();
        for own in std::iter::once(own).chain(replies) {
            let (author, date, text) = remarks::read(file, own);
            let blocks = text.split('\n').map(|line| {
                let mut paragraph = book::Paragraph::default();
                paragraph.push(line, &TextLook::default());
                Block::Paragraph(paragraph)
            });
            self.book.comments.push(Comment {
                initials: initials(&author),
                author,
                date,
                blocks: blocks.collect(),
            });
            output.push(self.book.comments.len() - 1);
        }
        output
    }

    /// Открывает и закрывает примечания у границ их текста.
    fn follow_comment(&mut self, id: Option<u64>, strip: &mut Strip) {
        if self.remark.as_ref().map(|own| own.0) == id {
            return;
        }
        strip.close();
        strip.pieces.extend(self.close_comment());
        let Some(id) = id else {
            return;
        };
        let known = self.comment(id);
        let start = known.iter().map(|own| book::Piece::CommentStart(*own));
        strip.pieces.extend(start);
        self.remark = Some((id, known));
    }

    pub fn close_comment(&mut self) -> Vec<book::Piece> {
        let known = self.remark.take().map(|own| own.1).unwrap_or_default();
        known.into_iter().map(book::Piece::CommentEnd).collect()
    }
}
