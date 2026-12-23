//! Нейтральный фрагмент в документ со стилями Word.

use ro_codecs::raster;
use ro_excerpt as excerpt;
use ro_manuscript::{
    Align, Block, Cell, Edge, List, Manuscript, Merge, Paragraph, Picture, Piece, Place, Row,
    Script, Table, TextLook, Underline,
};
use ro_properties::Property;

/// Ширина текста на листе A4 с обычными полями.
const TEXT_WIDTH: i32 = 9355;

#[derive(Default)]
struct Builder {
    lists: Vec<List>,
    /// Открытый список и вид его уровней: есть ли номера.
    open: Option<[Option<bool>; List::LEVELS as usize]>,
}

pub(super) fn manuscript(excerpt: &excerpt::Excerpt, title: &str) -> Manuscript {
    let mut manuscript = Manuscript::standard();
    let mut builder = Builder::default();
    manuscript.blocks = builder.blocks(&excerpt.blocks);
    manuscript.lists = builder.lists;
    manuscript.properties.set(Property::Title, title);
    manuscript
}

impl Builder {
    fn blocks(&mut self, blocks: &[excerpt::Block]) -> Vec<Block> {
        let blocks = blocks.iter().map(|block| match block {
            excerpt::Block::Paragraph(paragraph) => Block::Paragraph(self.paragraph(paragraph)),
            excerpt::Block::Table(table) => {
                self.open = None;
                let table = self.table(table);
                self.open = None;
                Block::Table(table)
            }
        });
        blocks.collect()
    }

    fn paragraph(&mut self, source: &excerpt::Paragraph) -> Paragraph {
        let mut paragraph = Paragraph {
            style: match source.kind {
                excerpt::Kind::Plain => None,
                excerpt::Kind::Heading(level) => Some(format!("Heading{}", level.clamp(1, 6))),
                excerpt::Kind::Quote => Some("Quote".to_owned()),
                excerpt::Kind::Code => Some("HTMLPreformatted".to_owned()),
            },
            ..Paragraph::default()
        };
        paragraph.look.align = source.align.map(|align| match align {
            excerpt::Align::Start => Align::Start,
            excerpt::Align::Center => Align::Center,
            excerpt::Align::End => Align::End,
            excerpt::Align::Justify => Align::Justify,
        });
        match source.item {
            Some(item) => {
                let level = item.level.min(List::LEVELS - 1);
                paragraph.look.list = Some((self.list(level, item.is_numbered), level));
                paragraph.look.contextual = Some(true);
            }
            None => self.open = None,
        }
        for piece in &source.pieces {
            match piece {
                excerpt::Piece::Text(text, look) => {
                    let own = text_look(look);
                    match &look.link {
                        Some(target) => {
                            let mut inner = Vec::new();
                            ro_manuscript::push(&mut inner, text, &own);
                            paragraph.pieces.push(Piece::Link(target.clone(), inner));
                        }
                        None => paragraph.push(text, &own),
                    }
                }
                excerpt::Piece::Picture(picture) => {
                    paragraph.pieces.extend(shot(picture).map(Piece::Picture));
                }
            }
        }
        paragraph
    }

    /// Соседние пункты — один список, пока вид уровня не изменился.
    fn list(&mut self, level: u8, is_numbered: bool) -> usize {
        let place = usize::from(level);
        let is_same = self
            .open
            .is_some_and(|levels| levels[place].is_none_or(|known| known == is_numbered));
        if !is_same {
            self.open = Some(Default::default());
            self.lists.push(List::simple(is_numbered));
        }
        let index = self.lists.len() - 1;
        if let Some(levels) = &mut self.open
            && levels[place].is_none()
        {
            levels[place] = Some(is_numbered);
            let simple = List::simple(is_numbered);
            self.lists[index].levels[place] = simple.levels[place].clone();
        }
        index
    }

    fn table(&mut self, source: &excerpt::Table) -> Table {
        let (cells, rows, columns) = source.grid();
        let columns = columns.max(1);
        let edge = Edge {
            width: 4,
            ..Edge::default()
        };
        // Каждая ячейка занимает строки ниже продолжениями.
        let mut grid: Vec<Vec<(usize, Cell)>> = vec![Vec::new(); rows];
        for placed in cells {
            let span = placed.cell.columns.max(1) as usize;
            let height = (placed.cell.rows.max(1) as usize).min(rows - placed.row);
            for (step, line) in grid[placed.row..placed.row + height].iter_mut().enumerate() {
                let mut cell = Cell {
                    columns: span.min(columns - placed.column),
                    merge: match (height, step) {
                        (1, _) => Merge::None,
                        (_, 0) => Merge::Start,
                        _ => Merge::Below,
                    },
                    edges: [Some(edge); 4],
                    fill: placed.cell.fill,
                    ..Cell::default()
                };
                if step == 0 {
                    self.open = None;
                    let own = placed.cell.paragraphs.iter();
                    cell.blocks = own
                        .map(|one| Block::Paragraph(self.paragraph(one)))
                        .collect();
                }
                line.push((placed.column, cell));
            }
        }
        let is_heading = |index: usize| {
            let row = source.rows.get(index);
            row.is_some_and(|row| !row.is_empty() && row.iter().all(|cell| cell.is_heading))
        };
        let rows = grid.into_iter().enumerate().map(|(index, mut line)| {
            line.sort_by_key(|(column, _)| *column);
            let mut row = Row {
                // Повторяться на страницах могут только первые строки.
                is_heading: (0..=index).all(is_heading),
                ..Row::default()
            };
            let mut next = 0;
            for (column, cell) in line {
                gap(&mut row, column.saturating_sub(next));
                next = column + cell.columns;
                row.cells.push(cell);
            }
            gap(&mut row, columns.saturating_sub(next));
            row
        });
        Table {
            rows: rows.collect(),
            widths: vec![(TEXT_WIDTH / columns as i32).max(200); columns],
            ..Table::default()
        }
    }
}

/// Место, на котором в странице ячейки нет.
fn gap(row: &mut Row, columns: usize) {
    if columns > 0 {
        row.cells.push(Cell {
            columns,
            ..Cell::default()
        });
    }
}

fn text_look(look: &excerpt::Look) -> TextLook {
    let on = |is_on: bool| is_on.then_some(true);
    let is_link = look.link.is_some();
    TextLook {
        font: match look.code {
            true => Some("Courier New".to_owned()),
            false => look.font.clone(),
        },
        half_points: look
            .size
            .map(|size| (size * 2.0).round().clamp(2.0, 3276.0) as u16),
        bold: on(look.bold),
        italic: on(look.italic),
        underline: (look.underline || is_link).then_some(Underline::Single),
        strike: on(look.strike),
        script: look.script.map(|script| match script {
            excerpt::Script::Above => Script::Above,
            excerpt::Script::Below => Script::Below,
        }),
        color: look.color.or(is_link.then_some([0x05, 0x63, 0xC1])),
        background: look.background,
        ..TextLook::default()
    }
}

fn shot(picture: &excerpt::Picture) -> Option<Picture> {
    let extension = Picture::sniff(&picture.data)?;
    let size = picture
        .size
        .map(|(width, height)| (width * 20.0, height * 20.0));
    let natural = || {
        let (width, height) = raster::pixels(&picture.data)?;
        Some((width as f32 * 15.0, height as f32 * 15.0))
    };
    let (width, height) = size.or_else(natural).unwrap_or((1440.0, 1440.0));
    // Шире листа рисунок не бывает.
    let scale = (TEXT_WIDTH as f32 / width).min(1.0);
    let side = |value: f32| ((value * scale).round() as i32).clamp(1, 31_680);
    Some(Picture {
        data: picture.data.clone(),
        extension,
        width: side(width),
        height: side(height),
        crop: [0; 4],
        description: picture.description.clone(),
        place: Place::Inline,
    })
}
