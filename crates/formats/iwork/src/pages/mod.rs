//! Документ Pages. Фигур поверх страниц в тексте Writer нет: их рисунки
//! остаются на своих местах, а текст надписей встаёт рядом.

mod inline;
mod lists;
mod looks;
mod sections;
mod styles;
mod tables;

use std::collections::BTreeMap;

use ro_i18n::Phrase;
use ro_manuscript::{
    Block, Manuscript, NoteKind, PageSetup, Paragraph, Place, Section, Start, Wrap,
};

use crate::IworkError;
use crate::edit::Spot;
use crate::file::{File, Message};
use crate::ids;
use crate::lost::{Loss, Lost};
use crate::text::{Line, Texts};
use lists::Lists;
use looks::twips;
use styles::Styles;

/// Надпись в надписи глубже бывает только у повреждённого файла.
const MAX_DEPTH: usize = 8;
/// Больше страниц с объектами читать незачем.
const MAX_PAGES: u64 = 100_000;

struct Writer<'a> {
    file: &'a File,
    texts: Texts<'a>,
    lost: Lost,
    book: Manuscript,
    styles: Styles,
    lists: Lists,
    page: PageSetup,
    notes: NoteKind,
    /// Открытое примечание и его номера в документе.
    remark: Option<(u64, Vec<usize>)>,
    depth: usize,
    spots: Vec<Spot>,
}

/// Объект поверх страницы и стоит ли он за текстом.
type Floating = (u64, bool);

/// Документ, замечания и места его абзацев в файле.
pub type Read = (Manuscript, Vec<Phrase>, Vec<Spot>);

pub fn read(file: &File) -> Result<Read, IworkError> {
    let root = file.all(ids::PAGES_DOCUMENT);
    let root = root.first().ok_or(IworkError::Damaged)?.message;
    let settings = file.get(root.reference(7), &[ids::SETTINGS]);
    let settings = settings.unwrap_or_default();
    let mut writer = Writer {
        file,
        texts: Texts::new(file),
        lost: Lost::default(),
        book: Manuscript::default(),
        styles: Styles::new(),
        lists: Lists::default(),
        page: sections::page(root),
        notes: match settings.number(30).unwrap_or(0) {
            0 => NoteKind::Footnote,
            _ => NoteKind::Endnote,
        },
        remark: None,
        depth: 0,
        spots: Vec::new(),
    };
    writer.body(root, settings.flag(1).unwrap_or(true));
    if file.has_damage {
        writer.lost.add(Loss::Damaged);
    }
    let mut book = writer.book;
    book.styles = writer.styles.list;
    book.lists = writer.lists.list;
    Ok((book, writer.lost.phrases(), writer.spots))
}

/// Объекты страниц по номерам с нуля.
fn floating(file: &File, root: Message) -> BTreeMap<u64, Vec<Floating>> {
    let mut output: BTreeMap<u64, Vec<Floating>> = BTreeMap::new();
    let own = file.get(root.reference(3), &[ids::FLOATING]);
    for group in own.unwrap_or_default().messages(1) {
        let page = group.number(1).unwrap_or(0).min(MAX_PAGES);
        let list = output.entry(page).or_default();
        for (field, is_behind) in [(2, true), (3, false), (4, false)] {
            let items = group.messages(field).filter_map(|own| own.reference(1));
            list.extend(items.map(|id| (id, is_behind)));
        }
    }
    output
}

impl Writer<'_> {
    fn body(&mut self, root: Message, has_body: bool) {
        let storage = root.reference(4);
        let lines = self.texts.read(storage);
        let mut objects = floating(self.file, root);
        let mut section = match root.reference(5) {
            Some(id) => self.section(id),
            None => Section {
                page: self.page,
                ..Section::default()
            },
        };
        section.start = Start::NextPage;
        self.book.sections = vec![section];
        // Раздел, который только что открыт, ещё можно менять.
        let mut start = 0;
        let mut page = 0;
        for (index, line) in lines.iter().enumerate() {
            let mut is_new = false;
            if let Some(id) = line.section {
                let last = self.book.sections.last();
                let (columns, gap) = last.map_or((1, 0), |own| (own.columns, own.gap));
                let own = Section {
                    columns,
                    gap,
                    ..self.section(id)
                };
                is_new = index > 0;
                self.open(own, is_new);
                start = self.book.blocks.len();
            }
            if let Some(id) = line.columns {
                let (columns, gap) = self.columns(id);
                let is_free = start == self.book.blocks.len();
                self.change_columns(columns, gap, is_free);
                start = self.book.blocks.len();
            }
            if is_new {
                page += 1;
            }
            let mut blocks = self.line(line, storage.map(|id| Spot::Line(id, index)));
            // Объекты встают к первому абзацу своей страницы. Границы страниц
            // видны только там, где их поставил человек.
            while let Some(own) = objects.first_entry().filter(|own| *own.key() <= page) {
                let own = own.remove();
                self.float(&own, &mut blocks);
            }
            page += u64::from(ends_page(line));
            self.book.blocks.append(&mut blocks);
        }
        for (number, own) in objects {
            // В документе без основного текста страницы состоят из объектов.
            let mut paragraph = Paragraph::default();
            if !has_body && number > page {
                paragraph.look.page_break = Some(true);
                page = number;
            }
            let mut blocks = vec![Block::Paragraph(paragraph)];
            self.float(&own, &mut blocks);
            self.book.blocks.append(&mut blocks);
        }
        self.finish_comment();
    }

    fn open(&mut self, own: Section, is_new: bool) {
        let end = self.book.blocks.len();
        if let Some(last) = self.book.sections.last_mut() {
            if !is_new {
                *last = Section {
                    start: Start::NextPage,
                    ..own
                };
                return;
            }
            last.end = end;
        }
        self.book.sections.push(own);
    }

    /// Колонки меняются посреди страницы, поэтому раздел продолжает её.
    fn change_columns(&mut self, columns: u32, gap: i32, is_free: bool) {
        let end = self.book.blocks.len();
        let Some(last) = self.book.sections.last_mut() else {
            return;
        };
        if (last.columns.max(1), last.gap) == (columns, gap) {
            return;
        }
        if is_free {
            (last.columns, last.gap) = (columns, gap);
            return;
        }
        last.end = end;
        let own = Section {
            start: Start::Continuous,
            page: self.page,
            columns,
            gap,
            ..Section::default()
        };
        self.book.sections.push(own);
    }

    /// Ставит объекты страницы к первому из блоков.
    fn float(&mut self, items: &[Floating], blocks: &mut Vec<Block>) {
        for (id, is_behind) in items {
            let Some(item) = self.item(*id) else {
                continue;
            };
            let place = Place::Floating {
                left: twips(item.place.x) - self.page.left,
                top: twips(item.place.y) - self.page.top,
                wrap: match is_behind {
                    true => Wrap::Behind,
                    false => Wrap::Around,
                },
            };
            let mut aside = Vec::new();
            let pieces = self.object(&item, place, &mut aside);
            if let Some(Block::Paragraph(own)) = blocks.first_mut() {
                own.pieces.splice(0..0, pieces);
            }
            blocks.append(&mut aside);
        }
    }

    /// Абзац и то, что стоит после него.
    fn line(&mut self, line: &Line, spot: Option<Spot>) -> Vec<Block> {
        let mut dress = self.styles.dress(line.style.steps());
        let mut aside = Vec::new();
        let pieces = self.pieces(line, &dress, &mut aside);
        if let Some(list) = self.lists.place(self.file, line.list) {
            dress.paragraph.list = Some(list);
            // Отступы пункта задаёт уровень списка.
            (dress.paragraph.start, dress.paragraph.first) = (None, None);
        }
        let mut blocks = vec![Block::Paragraph(Paragraph {
            style: dress.style,
            look: dress.paragraph,
            mark: dress.text,
            pieces,
            origin: spot.map(|own| self.spot(own)),
        })];
        blocks.append(&mut aside);
        blocks
    }

    /// Номер места, под которым его запомнит абзац.
    fn spot(&mut self, own: Spot) -> u32 {
        self.spots.push(own);
        self.spots.len() as u32 - 1
    }

    /// Отдельный поток: колонтитул, сноска, надпись или ячейка.
    fn story(&mut self, storage: Option<u64>) -> Vec<Block> {
        if self.depth == MAX_DEPTH {
            self.lost.add(Loss::Damaged);
            return Vec::new();
        }
        self.depth += 1;
        // Примечание основного текста здесь не продолжается.
        let outer = self.remark.take();
        let lines = self.texts.read(storage);
        self.lists.restart();
        let mut blocks = Vec::with_capacity(lines.len());
        for (index, line) in lines.iter().enumerate() {
            let spot = storage.map(|id| Spot::Line(id, index));
            blocks.append(&mut self.line(line, spot));
        }
        let end = self.close_comment();
        if let Some(Block::Paragraph(own)) = last_paragraph(&mut blocks) {
            own.pieces.extend(end);
        }
        self.lists.restart();
        self.remark = outer;
        self.depth -= 1;
        blocks
    }

    fn finish_comment(&mut self) {
        let end = self.close_comment();
        if let Some(Block::Paragraph(own)) = last_paragraph(&mut self.book.blocks) {
            own.pieces.extend(end);
        }
    }
}

fn last_paragraph(blocks: &mut [Block]) -> Option<&mut Block> {
    let mut blocks = blocks.iter_mut().rev();
    blocks.find(|own| matches!(own, Block::Paragraph(_)))
}

fn ends_page(line: &Line) -> bool {
    let last = line.runs.last();
    last.is_some_and(|own| own.piece == crate::text::Piece::Page)
}
