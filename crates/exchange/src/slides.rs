//! Текст и таблицы слайда.

use ro_documents::read_picture;
use ro_excerpt::{
    Align, Block, Cell, Excerpt, Item, Kind, Look, Paragraph, Picture, Piece, Placed, Script, Table,
};
use ro_i18n::{Language, Localize, tr};
use ro_slides::shapes::{Color, Fill, Theme};
use ro_slides::{
    Bullet, EMU_PER_POINT, EditError, Link, Media, Placeholder, Presentation, Shape, ShapeId,
    ShapeKind, Slide, SlidesSession, TextParagraph, TextPlace, TextSpan, TextStyle,
};

use crate::steps::Steps;

/// Столько строк и столбцов вмещает таблица PowerPoint.
const LIMIT: usize = 75;
/// Сдвиг надстрочного текста, как в PowerPoint, в стотысячных долях кегля.
const RAISED: i32 = 30_000;
const LOWERED: i32 = -25_000;
const MONO: &str = "Consolas";
const DEEPEST: u8 = 8;

/// `file` читает часть файла презентации по имени.
pub(crate) fn copy(
    session: &SlidesSession,
    file: &dyn Fn(&str) -> Option<Vec<u8>>,
) -> Option<Excerpt> {
    let (deck, selection) = (session.model(), session.selection());
    let slide = deck.slide(selection.slide).ok()?;
    let place = selection.place()?;
    let shape = deck.shape(selection.slide, selection.shape?).ok()?;
    if shape.kind == ShapeKind::Picture && selection.text.is_none() {
        let mut paragraph = Paragraph::default();
        paragraph
            .pieces
            .push(Piece::Picture(picture(deck, shape, file)?));
        return Some(Excerpt {
            blocks: vec![Block::Paragraph(paragraph)],
        });
    }
    let theme = deck.theme(slide);
    let source = Source {
        theme: &theme,
        // Маркеры заполнителя заданы образцом, а не самим абзацем.
        is_list: selection.cell.is_none() && shape.placeholder() == Some(Placeholder::Body),
        is_title: selection.text.is_none()
            && matches!(shape.placeholder(), Some(Placeholder::Title)),
    };
    let blocks = match (selection.text, &shape.table) {
        (Some(span), _) if span.is_caret() => return None,
        (Some(span), _) => {
            let all = deck.paragraphs(place).ok()?.iter().enumerate();
            let taken = all.filter_map(|(index, paragraph)| {
                let range = span.part(index, paragraph.len())?;
                Some(Block::Paragraph(source.paragraph(paragraph, range)))
            });
            taken.collect()
        }
        (None, Some(table)) => {
            let rows = table.rows.iter().map(|row| {
                let cells = row.cells.iter().filter(|cell| !cell.is_covered);
                cells.map(|cell| source.cell(cell)).collect()
            });
            vec![Block::Table(Table {
                rows: rows.collect(),
            })]
        }
        (None, None) => {
            let all = shape.text.as_ref()?.iter();
            all.map(|own| Block::Paragraph(source.paragraph(own, 0..own.len())))
                .collect()
        }
    };
    Some(Excerpt { blocks })
}

/// Рисунок слайда, если другая программа его покажет.
fn picture(
    deck: &Presentation,
    shape: &Shape,
    file: &dyn Fn(&str) -> Option<Vec<u8>>,
) -> Option<Picture> {
    let name = shape.resource.as_deref()?;
    let data = match deck.media.get(name) {
        Some(media) => media.bytes.clone(),
        None => file(name)?.into(),
    };
    let is_known = data.starts_with(b"\x89PNG") || data.starts_with(&[0xFF, 0xD8, 0xFF]);
    let points = |side: i64| side as f32 / EMU_PER_POINT as f32;
    is_known.then(|| Picture {
        data,
        description: shape.description.clone(),
        size: Some((points(shape.frame.width), points(shape.frame.height))),
    })
}

struct Source<'a> {
    theme: &'a Theme,
    is_list: bool,
    is_title: bool,
}

impl Source<'_> {
    fn cell(&self, cell: &ro_slides::Cell) -> Cell {
        let all = cell.text.iter();
        let fill = cell.fill.as_ref().and_then(Fill::color);
        Cell {
            paragraphs: all.map(|own| self.paragraph(own, 0..own.len())).collect(),
            columns: cell.span.0.max(1),
            rows: cell.span.1.max(1),
            fill: fill.map(|color| color.opaque(self.theme)),
            is_heading: false,
        }
    }

    fn paragraph(&self, source: &TextParagraph, range: std::ops::Range<usize>) -> Paragraph {
        let is_numbered = match &source.bullet {
            Some(Some(Bullet::Number(_))) => Some(true),
            Some(Some(Bullet::Text(_))) => Some(false),
            Some(None) => None,
            None => self.is_list.then_some(false),
        };
        let mut output = Paragraph {
            kind: match self.is_title {
                true => Kind::Heading(1),
                false => Kind::Plain,
            },
            item: is_numbered.map(|is_numbered| Item {
                level: source.level,
                is_numbered,
            }),
            align: source.align.map(|align| match align {
                ro_slides::Align::Start => Align::Start,
                ro_slides::Align::Center => Align::Center,
                ro_slides::Align::End => Align::End,
                ro_slides::Align::Justify => Align::Justify,
            }),
            pieces: Vec::new(),
        };
        let mut start = 0;
        for run in &source.runs {
            let end = start + run.text.len();
            let (from, to) = (range.start.max(start), range.end.min(end));
            if from < to
                && let Some(text) = run.text.get(from - start..to - start)
            {
                let text = text.replace(ro_slides::LINE_BREAK, "\n");
                output.push(&text, &self.look(&run.style, run.link.as_ref()));
            }
            start = end;
        }
        output
    }

    fn look(&self, style: &TextStyle, link: Option<&Link>) -> Look {
        let color = style.color.as_ref();
        Look {
            bold: style.bold == Some(true) && !self.is_title,
            italic: style.italic == Some(true),
            underline: style.underline == Some(true),
            strike: style.strike == Some(true),
            script: match style.baseline {
                Some(shift) if shift > 0 => Some(Script::Above),
                Some(shift) if shift < 0 => Some(Script::Below),
                _ => None,
            },
            size: style
                .centipoints
                .filter(|_| !self.is_title)
                .map(|size| size as f32 / 100.0),
            color: color.map(|color| color.opaque(self.theme)),
            // Шрифт темы у другого документа свой.
            font: style.font.clone().filter(|font| !font.starts_with('+')),
            link: match link {
                Some(Link::Address(address)) => Some(address.clone()),
                _ => None,
            },
            ..Look::default()
        }
    }
}

pub(crate) fn paste(
    session: &mut SlidesSession,
    excerpt: &Excerpt,
    language: Language,
) -> Result<usize, String> {
    let selection = session.selection().clone();
    let mut paste = Paste {
        steps: Steps::new(session),
        skipped: 0,
        language,
    };
    match (selection.place(), selection.text) {
        (Some(place), Some(span)) => {
            let texts = flat(excerpt);
            let result = paste.text(place, &span, &texts.iter().collect::<Vec<_>>());
            result.map_err(|error| error.localize(language))?;
            paste.skipped = texts.iter().flat_map(pictures).count();
        }
        // Вне текста содержимое становится новыми фигурами.
        _ => paste.shapes(selection.slide, excerpt)?,
    }
    paste.steps.finish(session);
    Ok(paste.skipped)
}

/// Абзацы фрагмента. Строка таблицы становится абзацем с табуляциями.
fn flat(excerpt: &Excerpt) -> Vec<Paragraph> {
    let mut output = Vec::new();
    for block in &excerpt.blocks {
        match block {
            Block::Paragraph(paragraph) => output.push(paragraph.clone()),
            Block::Table(table) => {
                let rows = table.texts().into_iter().map(|row| {
                    let cells = row.iter().map(|cell| cell.replace(['\n', '\t'], " "));
                    let mut line = Paragraph::default();
                    line.push(&cells.collect::<Vec<_>>().join("\t"), &Look::default());
                    line
                });
                output.extend(rows);
            }
        }
    }
    output
}

fn pictures(paragraph: &Paragraph) -> impl Iterator<Item = &ro_excerpt::Picture> {
    paragraph.pieces.iter().filter_map(|piece| match piece {
        Piece::Picture(picture) => Some(picture),
        Piece::Text(..) => None,
    })
}

/// Текст в том виде, в каком его примет презентация.
fn clean(text: &str) -> String {
    let text = text.replace("\r\n", "\n").replace(['\r', '\n'], "\u{B}");
    let is_kept = |c: &char| match *c {
        '\t' | ro_slides::LINE_BREAK => true,
        '\u{FFFE}' | '\u{FFFF}' => false,
        c => !c.is_control(),
    };
    text.chars().filter(is_kept).collect()
}

struct Paste {
    steps: Steps<Presentation>,
    skipped: usize,
    language: Language,
}

impl Paste {
    fn text(
        &mut self,
        place: TextPlace,
        span: &TextSpan,
        texts: &[&Paragraph],
    ) -> Result<(), EditError> {
        let start = span.start();
        let deck = self.steps.model();
        let is_blank = |index: usize| {
            let own = deck.paragraphs(place).ok()?.get(index)?;
            Some(own.is_empty() || (start.offset == 0 && span.end().offset == own.len()))
        };
        let was_empty = is_blank(start.paragraph).unwrap_or(false);
        let has_items = texts.iter().any(|text| text.item.is_some());
        let lines: Vec<String> = texts.iter().map(|text| clean(&text.text())).collect();
        self.steps
            .run(deck.replace_span(place, span, &lines.join("\n"))?)?;
        let caret = self.steps.selection().clone();
        for (index, text) in texts.iter().enumerate() {
            let number = start.paragraph + index;
            let mut at = if index == 0 { start.offset } else { 0 };
            for piece in &text.pieces {
                let Piece::Text(words, look) = piece else {
                    continue;
                };
                let end = at + clean(words).len();
                if at < end {
                    let span = TextSpan::within(number, at..end);
                    let is_heading = matches!(text.kind, Kind::Heading(_));
                    let is_code = look.code || text.kind == Kind::Code;
                    let deck = self.steps.model();
                    let edit = deck.restyle(place, &span, |style| {
                        dress(style, look, is_heading, is_code);
                    })?;
                    self.steps.run(edit)?;
                    let link = look.link.as_deref().filter(|link| is_address(link));
                    if let Some(link) = link {
                        let link = Link::Address(link.to_owned());
                        let deck = self.steps.model();
                        self.steps.run(deck.set_text_link(place, &span, &link)?)?;
                    }
                }
                at = end;
            }
            let is_own = index > 0 || was_empty;
            if is_own && (has_items || text.align.is_some()) {
                let deck = self.steps.model();
                let span = TextSpan::within(number, 0..0);
                let edit = deck.reshape(place, &span, |own| shape(own, text, has_items))?;
                self.steps.run(edit)?;
            }
        }
        self.steps.select(caret);
        Ok(())
    }

    fn shapes(&mut self, slide: ro_slides::SlideId, excerpt: &Excerpt) -> Result<(), String> {
        let language = self.language;
        let fail = |error: EditError| error.localize(language);
        let mut blocks = excerpt.blocks.as_slice();
        while let Some(block) = blocks.first() {
            if let Block::Table(table) = block {
                self.table(slide, table)?;
                blocks = &blocks[1..];
                continue;
            }
            let texts = blocks.iter().map_while(|block| match block {
                Block::Paragraph(paragraph) => Some(paragraph),
                Block::Table(_) => None,
            });
            let texts: Vec<&Paragraph> = texts.collect();
            blocks = &blocks[texts.len()..];
            if texts.iter().any(|text| !text.text().trim().is_empty()) {
                self.text_box(slide, &texts).map_err(fail)?;
            }
            for picture in texts.iter().flat_map(|text| pictures(text)) {
                self.picture(slide, picture).map_err(fail)?;
            }
        }
        Ok(())
    }

    fn text_box(
        &mut self,
        slide: ro_slides::SlideId,
        texts: &[&Paragraph],
    ) -> Result<(), EditError> {
        let deck = self.steps.model();
        let known = deck.slide(slide)?;
        let lines = texts.len().clamp(1, 20) as i64;
        let size = (360 * EMU_PER_POINT, lines * 24 * EMU_PER_POINT);
        let frame = free_place(known, deck.middle(size.0, size.1));
        let name = title(known, self.language.pick("Надпись", "TextBox"));
        let shape = self.add(slide, Shape::text_box(&name, frame, ""))?;
        let place = TextPlace::new(slide, shape);
        self.text(place, &TextSpan::default(), texts)?;
        // Выделена фигура целиком, а не место в её тексте.
        self.steps.select(place.selection(None));
        Ok(())
    }

    fn add(&mut self, slide: ro_slides::SlideId, shape: Shape) -> Result<ShapeId, EditError> {
        let edit = self.steps.model().add_shape(slide, shape)?;
        self.steps.run(edit)?;
        let shape = self.steps.selection().shape;
        shape.ok_or_else(|| EditError::NoText(String::new()))
    }

    fn picture(
        &mut self,
        slide: ro_slides::SlideId,
        source: &ro_excerpt::Picture,
    ) -> Result<(), EditError> {
        let Ok(picture) = read_picture(source.data.to_vec()) else {
            self.skipped += 1;
            return Ok(());
        };
        let deck = self.steps.model();
        let known = deck.slide(slide)?;
        let size = (picture.width, picture.height);
        let frame = free_place(known, deck.picture_frame(size, picture.orientation, None));
        let name = title(known, self.language.pick("Рисунок", "Picture"));
        let media = Media {
            extension: match picture.data.starts_with(b"\x89PNG") {
                true => "png",
                false => "jpeg",
            },
            bytes: picture.data,
        };
        let edit = deck.add_picture(slide, &name, frame, media, &source.description)?;
        self.steps.run(edit)
    }

    fn table(&mut self, slide: ro_slides::SlideId, table: &Table) -> Result<(), String> {
        let language = self.language;
        let fail = |error: EditError| error.localize(language);
        let (cells, rows, columns) = table.grid();
        if cells.is_empty() {
            return Ok(());
        }
        if rows > LIMIT || columns > LIMIT {
            return Err(tr!(
                language,
                "в таблице слайда до {LIMIT} строк и столбцов, а здесь {rows}×{columns}: выделите меньше или вставьте без оформления",
                "a slide table holds up to {LIMIT} rows and columns, this one is {rows}×{columns}: copy less or paste without formatting"
            ));
        }
        let deck = self.steps.model();
        let known = deck.slide(slide).map_err(fail)?;
        let place = deck.middle(deck.width * 8 / 10, rows as i64 * 370_840);
        let name = title(known, language.pick("Таблица", "Table"));
        let place = free_place(known, place);
        let mut shape = Shape::new_table(&name, rows, columns, place, &deck.table_style);
        if let Some(own) = &mut shape.table {
            // Шапка стиля нужна, только если она была у источника.
            own.parts.first_row = table.rows[0].iter().any(|cell| cell.is_heading);
            for placed in &cells {
                fill(&mut own.rows[placed.row].cells[placed.column], placed);
            }
        }
        let id = self.add(slide, shape).map_err(fail)?;
        for placed in cells {
            let (height, width) = (placed.cell.rows.max(1), placed.cell.columns.max(1));
            let from = (placed.row, placed.column);
            let to = (
                (from.0 + height as usize - 1).min(rows - 1),
                (from.1 + width as usize - 1).min(columns - 1),
            );
            if from != to {
                let edit = self.steps.model().merge_cells(slide, id, from, to);
                self.steps.run(edit.map_err(fail)?).map_err(fail)?;
            }
        }
        self.steps.select(TextPlace::new(slide, id).selection(None));
        Ok(())
    }
}

fn fill(target: &mut ro_slides::Cell, placed: &Placed<'_>) {
    let texts = placed.cell.paragraphs.iter().map(|text| {
        let mut output = TextParagraph::default();
        for piece in &text.pieces {
            if let Piece::Text(words, look) = piece {
                let mut style = TextStyle::default();
                let is_heading = matches!(text.kind, Kind::Heading(_));
                dress(&mut style, look, is_heading, look.code);
                let link = look.link.as_deref().filter(|link| is_address(link));
                output.runs.push(ro_slides::TextRun {
                    text: clean(words),
                    style,
                    link: link.map(|link| Link::Address(link.to_owned())),
                    ..ro_slides::TextRun::default()
                });
            }
        }
        shape(&mut output, text, false);
        output
    });
    let texts: Vec<TextParagraph> = texts.collect();
    if !texts.is_empty() {
        target.text = texts;
    }
    target.fill = placed.cell.fill.map(|color| Fill::Solid(Color::rgb(color)));
}

/// Начертание берётся у фрагмента, а незаданные кегль, шрифт и цвет — у места.
fn dress(style: &mut TextStyle, look: &Look, is_heading: bool, is_code: bool) {
    let on = |value: bool| value.then_some(true);
    style.bold = on(look.bold || is_heading);
    style.italic = on(look.italic);
    style.underline = on(look.underline);
    style.strike = on(look.strike);
    style.baseline = look.script.map(|script| match script {
        Script::Above => RAISED,
        Script::Below => LOWERED,
    });
    // PowerPoint хранит кегль от 1 до 4000 пунктов.
    let size = look.size.filter(|size| (1.0..=4000.0).contains(size));
    if let Some(size) = size {
        style.centipoints = Some((size * 100.0).round() as u32);
    }
    if let Some(color) = look.color {
        style.color = Some(Color::rgb(color));
    }
    if is_code {
        style.font = Some(MONO.to_owned());
    } else if let Some(font) = look.font.as_ref().filter(|font| is_font(font)) {
        style.font = Some(font.clone());
    }
}

fn is_font(name: &str) -> bool {
    let is_plain = !name.trim().is_empty() && !name.starts_with('+');
    is_plain && name.chars().count() <= 200 && !name.chars().any(char::is_control)
}

fn is_address(link: &str) -> bool {
    let lower = link.to_ascii_lowercase();
    let known = ["https://", "http://", "mailto:"];
    known.iter().any(|scheme| lower.starts_with(scheme))
}

fn shape(own: &mut TextParagraph, text: &Paragraph, has_items: bool) {
    match text.item {
        Some(item) => {
            own.level = item.level.min(DEEPEST);
            own.set_bullet(Some(match item.is_numbered {
                true => Bullet::Number("%.".into()),
                false => Bullet::Text("•".into()),
            }));
        }
        None if has_items => own.set_bullet(None),
        None => {}
    }
    if let Some(align) = text.align {
        own.align = Some(match align {
            Align::Start => ro_slides::Align::Start,
            Align::Center => ro_slides::Align::Center,
            Align::End => ro_slides::Align::End,
            Align::Justify => ro_slides::Align::Justify,
        });
    }
}

fn title(slide: &Slide, kind: &str) -> String {
    format!("{kind} {}", slide.free_id(ro_session::Lane::HOST).0 - 1)
}

/// Новая фигура не ложится точно на прежнюю.
fn free_place(slide: &Slide, mut frame: ro_slides::Frame) -> ro_slides::Frame {
    let step = 12 * EMU_PER_POINT;
    let is_taken = |frame: &ro_slides::Frame| {
        let mut shapes = slide.shapes.iter();
        shapes.any(|known| (known.frame.x, known.frame.y) == (frame.x, frame.y))
    };
    while is_taken(&frame) {
        frame = frame.offset(step, step);
    }
    frame
}
