//! Выделение документа общим фрагментом.

use ro_excerpt::{Align, Block, Cell, Excerpt, Item, Kind, Look, Paragraph, Picture, Table};
use ro_writer::{
    Alignment, Document, InlineObject, NumberStyle, OBJECT, ObjectKind, Place, RevisionKind,
    TextFormat, WriterSession,
};

type File<'a> = dyn Fn(&str) -> Option<Vec<u8>> + 'a;
/// Ячейка внешней таблицы: номер таблицы, строка и столбец.
type Spot = (usize, u32, u32);

pub(crate) fn copy(session: &WriterSession, file: &File<'_>) -> Excerpt {
    let (document, selection) = (session.model(), session.selection());
    let (start, end) = document.ordered(selection);
    let (Ok(first), Ok(last)) = (
        document.index_of(start.paragraph),
        document.index_of(end.paragraph),
    ) else {
        return Excerpt::default();
    };
    let source = Source::new(document, file);
    let all = &document.paragraphs()[first..=last];
    // Выделение внутри одной ячейки — это её текст, а не таблица.
    let is_inside = all.iter().all(|paragraph| paragraph.place == all[0].place);
    let mut output = Excerpt::default();
    let mut open: Option<(usize, Vec<(Spot, Paragraph)>)> = None;
    for (index, paragraph) in all.iter().enumerate() {
        let from = if index == 0 { start.offset } else { 0 };
        let to = match first + index == last {
            true => end.offset,
            false => paragraph.len(),
        };
        let taken = source.paragraph(paragraph, from..to);
        let spot = outer(document, paragraph.place).filter(|_| !is_inside);
        if let Some((number, cells)) = open.take_if(|(known, _)| Some(*known) != spot.map(|s| s.0))
        {
            output
                .blocks
                .push(Block::Table(assemble(document, number, cells)));
        }
        match spot {
            Some(spot) => {
                let (_, cells) = open.get_or_insert_with(|| (spot.0, Vec::new()));
                cells.push((spot, taken));
            }
            None => output.blocks.push(Block::Paragraph(taken)),
        }
    }
    if let Some((number, cells)) = open {
        output
            .blocks
            .push(Block::Table(assemble(document, number, cells)));
    }
    output
}

/// Место во внешней таблице. Вложенная становится текстом своей ячейки.
fn outer(document: &Document, mut place: Place) -> Option<Spot> {
    let mut found = None;
    while let Place::Cell { table, row, column } = place {
        let number = table as usize;
        // Внешняя таблица стоит раньше вложенной: иначе запись повреждена.
        if found.is_some_and(|(known, _, _)| number >= known) {
            break;
        }
        found = Some((number, row, column));
        place = document.tables.get(number)?.place;
    }
    found
}

/// Строки, которых коснулось выделение. Внутри одной строки остаются только
/// выделенные столбцы.
fn assemble(document: &Document, number: usize, cells: Vec<(Spot, Paragraph)>) -> Table {
    let Some(table) = document.tables.get(number) else {
        return Table::default();
    };
    let rows = cells.iter().map(|((_, row, _), _)| *row);
    let (top, bottom) = (rows.clone().min(), rows.max());
    let (Some(top), Some(bottom)) = (top, bottom) else {
        return Table::default();
    };
    let columns = cells.iter().map(|((_, _, column), _)| *column);
    let (left, right) = match top == bottom {
        true => (columns.clone().min(), columns.max()),
        false => (Some(0), table.columns.checked_sub(1)),
    };
    let (left, right) = (left.unwrap_or(0), right.unwrap_or(0));
    let headings = table.heading_rows();
    let mut texts: std::collections::HashMap<(u32, u32), Vec<Paragraph>> = Default::default();
    for ((_, row, column), paragraph) in cells {
        texts.entry((row, column)).or_default().push(paragraph);
    }
    let rows = (top..=bottom).map(|row| {
        let line = (left..=right).filter_map(|column| {
            let area = table.area_at(row, column);
            // Объединение может начинаться выше или левее выделенного.
            let is_start = area.row.max(top) == row && area.column.max(left) == column;
            is_start.then(|| Cell {
                paragraphs: texts.remove(&(area.row, area.column)).unwrap_or_default(),
                columns: (area.column + area.columns).min(right + 1) - column,
                rows: (area.row + area.rows).min(bottom + 1) - row,
                fill: None,
                is_heading: row < headings,
            })
        });
        line.collect()
    });
    Table {
        rows: rows.collect(),
    }
}

struct Source<'a> {
    document: &'a Document,
    file: &'a File<'a>,
    /// Вид обычного текста: совпадающее с ним не уточняется.
    plain: TextFormat,
}

impl<'a> Source<'a> {
    fn new(document: &'a Document, file: &'a File<'a>) -> Self {
        let blank = ro_writer::Paragraph::new(ro_writer::ParagraphId::default(), "");
        let plain = document.text_format(&blank, &TextFormat::default());
        Self {
            document,
            file,
            plain,
        }
    }

    fn paragraph(&self, source: &ro_writer::Paragraph, range: std::ops::Range<usize>) -> Paragraph {
        let document = self.document;
        let heading = document.heading_level(source);
        let is_quote = document
            .style_of(source)
            .is_some_and(|style| style.name.eq_ignore_ascii_case("quote"));
        let item = source.list.as_ref().filter(|_| heading.is_none());
        let mut output = Paragraph {
            kind: match heading {
                Some(level) => Kind::Heading(level),
                None if is_quote => Kind::Quote,
                None => Kind::Plain,
            },
            item: item.map(|mark| {
                let level = document.numbering.level(&mark.list, mark.level);
                Item {
                    level: mark.level,
                    is_numbered: level.is_some_and(|level| {
                        !matches!(level.style, NumberStyle::Bullet | NumberStyle::None)
                    }),
                }
            }),
            align: match document.paragraph_format(source).alignment {
                None | Some(Alignment::Start) => None,
                Some(Alignment::Center) => Some(Align::Center),
                Some(Alignment::End) => Some(Align::End),
                Some(Alignment::Justify) => Some(Align::Justify),
            },
            pieces: Vec::new(),
        };
        let Ok(content) = source.content.slice(range) else {
            return output;
        };
        let mut objects = content.objects().iter();
        let mut at = 0;
        for run in content.runs() {
            let text = &content.text()[at..at + run.len];
            at += run.len;
            let is_deleted = run
                .format
                .revision
                .as_ref()
                .is_some_and(|mark| mark.kind == RevisionKind::Deleted);
            let format = document.text_format(source, &run.format);
            let look = self.look(&format, output.kind);
            for part in text.split_inclusive(OBJECT) {
                let words = part.trim_end_matches(OBJECT);
                if !is_deleted {
                    output.push(words, &look);
                }
                if words.len() == part.len() {
                    continue;
                }
                match objects.next() {
                    Some(object) if !is_deleted => self.object(object, &look, &mut output),
                    _ => {}
                }
            }
        }
        output
    }

    fn object(&self, object: &InlineObject, look: &Look, output: &mut Paragraph) {
        match object.kind {
            ObjectKind::Image => {
                let data = object.image_data.clone().or_else(|| {
                    let name = object.resource.as_deref()?;
                    (self.file)(name).map(Into::into)
                });
                // Прочие рисунки другие программы из буфера не покажут.
                let known = data.filter(|data| {
                    data.starts_with(b"\x89PNG") || data.starts_with(&[0xFF, 0xD8, 0xFF])
                });
                if let Some(data) = known {
                    output.pieces.push(ro_excerpt::Piece::Picture(Picture {
                        data,
                        description: object.label.clone(),
                        size: object.size,
                    }));
                }
            }
            // Диаграмма вне документа не живёт, от неё остаётся описание.
            // От фигуры остаётся её текст.
            ObjectKind::Shape => {
                let shape = object.shape.as_ref();
                output.push(&shape.map_or_else(String::new, |own| own.art.text()), look);
            }
            ObjectKind::Chart | ObjectKind::Math | ObjectKind::Field => {
                output.push(&object.label, look)
            }
            ObjectKind::Footnote
            | ObjectKind::Endnote
            | ObjectKind::PageBreak
            | ObjectKind::Opaque => {}
        }
    }

    fn look(&self, format: &TextFormat, kind: Kind) -> Look {
        // Вид заголовка задаёт его уровень.
        let is_heading = matches!(kind, Kind::Heading(_));
        let plain = &self.plain;
        let size = format.half_points.filter(|_| !is_heading);
        let size = size.filter(|size| Some(*size) != plain.half_points);
        let font = format.font.as_ref().filter(|_| !is_heading);
        let link = format.link.as_ref().map(|link| link.target.clone());
        // Закладка в другом документе никуда не ведёт.
        let link = link.filter(|target| !target.starts_with('#'));
        Look {
            bold: format.bold == Some(true) && !is_heading,
            italic: format.italic == Some(true),
            underline: format.underline == Some(true) && link.is_none(),
            strike: format.strike == Some(true),
            size: size.map(|size| f32::from(size) / 2.0),
            color: format
                .color
                .filter(|color| !is_heading && link.is_none() && Some(*color) != plain.color),
            font: font
                .filter(|font| Some(*font) != plain.font.as_ref())
                .cloned(),
            link,
            ..Look::default()
        }
    }
}
