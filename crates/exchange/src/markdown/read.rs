//! Разметка общим фрагментом.

use ro_excerpt::{Align, Block, Cell, Excerpt, Item, Kind, Look, Paragraph, Table};
use ro_markdown::{BlockKind, CellAlignment, Inline, preview};

pub(crate) fn copy(source: &str) -> Excerpt {
    let mut reader = Reader::default();
    reader.blocks(&preview(source), Place::default());
    reader.output
}

/// Окружение блока: цитата и уровень списка.
#[derive(Clone, Copy, Default)]
struct Place {
    is_quote: bool,
    item: Option<Item>,
}

#[derive(Default)]
struct Reader {
    output: Excerpt,
}

impl Reader {
    fn blocks(&mut self, blocks: &[ro_markdown::Block], place: Place) {
        for block in blocks {
            self.block(block, place);
        }
    }

    fn block(&mut self, block: &ro_markdown::Block, place: Place) {
        let own = match place.is_quote {
            true => Kind::Quote,
            false => Kind::Plain,
        };
        match &block.kind {
            BlockKind::Heading(level) => self.text(&block.inlines, Kind::Heading(*level), None),
            BlockKind::Quote => {
                let place = Place {
                    is_quote: true,
                    ..place
                };
                self.content(block, Kind::Quote, place);
            }
            BlockKind::List(first) => {
                let level = place.item.map_or(0, |item| item.level.saturating_add(1));
                let item = Some(Item {
                    level,
                    is_numbered: first.is_some(),
                });
                self.blocks(&block.children, Place { item, ..place });
            }
            BlockKind::Item(task) => self.item(block, task.as_ref().map(|task| task.0), place),
            BlockKind::Code(_) | BlockKind::Metadata | BlockKind::Html => {
                let mut paragraph = Paragraph {
                    kind: Kind::Code,
                    ..Paragraph::default()
                };
                paragraph.push(block.text().trim_end_matches('\n'), &Look::default());
                self.output.blocks.push(Block::Paragraph(paragraph));
            }
            BlockKind::Table(alignments) => self.table(block, alignments),
            BlockKind::Rule => {
                let mut paragraph = Paragraph {
                    align: Some(Align::Center),
                    ..Paragraph::default()
                };
                paragraph.push("* * *", &Look::default());
                self.output.blocks.push(Block::Paragraph(paragraph));
            }
            BlockKind::Paragraph
            | BlockKind::Row { .. }
            | BlockKind::Cell
            | BlockKind::Math
            | BlockKind::Footnote(_)
            | BlockKind::Definition { .. } => self.content(block, own, place),
        }
    }

    fn content(&mut self, block: &ro_markdown::Block, kind: Kind, place: Place) {
        if !block.inlines.is_empty() {
            self.text(&block.inlines, kind, None);
        }
        self.blocks(&block.children, place);
    }

    /// Маркер получает первый абзац пункта, остальные идут под ним.
    fn item(&mut self, block: &ro_markdown::Block, task: Option<bool>, place: Place) {
        let count = self.output.blocks.len();
        self.content(block, Kind::Plain, place);
        let Some(Block::Paragraph(first)) = self.output.blocks.get_mut(count) else {
            return;
        };
        // Пункт из одного вложенного списка своего маркера не имеет.
        if first.item.is_some() || first.kind != Kind::Plain {
            return;
        }
        first.item = place.item;
        if let Some(is_done) = task {
            let mark = if is_done { "☑ " } else { "☐ " };
            let mark = ro_excerpt::Piece::Text(mark.to_owned(), Look::default());
            first.pieces.insert(0, mark);
        }
    }

    fn text(&mut self, inlines: &[Inline], kind: Kind, align: Option<Align>) {
        let paragraph = Paragraph {
            kind,
            align,
            ..paragraph(inlines)
        };
        self.output.blocks.push(Block::Paragraph(paragraph));
    }

    fn table(&mut self, block: &ro_markdown::Block, alignments: &[CellAlignment]) {
        let rows = block.children.iter().map(|row| {
            let is_heading = matches!(row.kind, BlockKind::Row { header: true });
            let cells = row.children.iter().enumerate().map(|(column, cell)| {
                let align = match alignments.get(column) {
                    Some(CellAlignment::Center) => Some(Align::Center),
                    Some(CellAlignment::Right) => Some(Align::End),
                    Some(CellAlignment::Left) => Some(Align::Start),
                    _ => None,
                };
                Cell {
                    paragraphs: vec![Paragraph {
                        align,
                        ..paragraph(&cell.inlines)
                    }],
                    is_heading,
                    ..Cell::default()
                }
            });
            cells.collect()
        });
        let rows = rows.collect();
        self.output.blocks.push(Block::Table(Table { rows }));
    }
}

fn paragraph(inlines: &[Inline]) -> Paragraph {
    let mut output = Paragraph::default();
    for inline in inlines {
        let style = &inline.style;
        // Адрес рисунка — файл рядом с заметкой, наружу идёт его описание.
        let target = match inline.is_image {
            true => inline.link.as_ref(),
            false => inline.target.as_ref(),
        };
        let look = Look {
            bold: style.bold,
            italic: style.italic,
            strike: style.strike,
            code: style.code,
            link: target.filter(|target| is_address(target)).cloned(),
            ..Look::default()
        };
        output.push(&inline.text, &look);
    }
    output
}

fn is_address(target: &str) -> bool {
    let lower = target.to_ascii_lowercase();
    let known = ["https://", "http://", "mailto:"];
    known.iter().any(|scheme| lower.starts_with(scheme))
}
