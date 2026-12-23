//! Вставка фрагмента в документ.

use ro_documents::read_picture;
use ro_excerpt::{Align, Block, Excerpt, Kind, Look, Paragraph, Picture, Piece, Table};
use ro_writer::{
    Alignment, Document, EditError, Fragment, Link, OBJECT, Operation, ParagraphId, Position,
    Selection, TextFormat, WriterSession,
};

use super::lists::Lists;
use super::table;
use crate::steps::Steps;

/// Шрифт кода. Он есть вместе с Word на всех системах.
const MONO: &str = "Consolas";

pub(crate) fn paste(session: &mut WriterSession, excerpt: &Excerpt) -> Result<usize, EditError> {
    let mut paste = Paste {
        steps: Steps::new(session),
        pictures: Vec::new(),
        skipped: 0,
    };
    paste.excerpt(excerpt)?;
    paste.place_pictures()?;
    paste.steps.finish(session);
    Ok(paste.skipped)
}

pub(super) struct Paste {
    pub steps: Steps<Document>,
    /// Рисунки ставятся, когда текст готов: размер зависит от места.
    pictures: Vec<(Position, Picture)>,
    skipped: usize,
}

impl Paste {
    fn excerpt(&mut self, excerpt: &Excerpt) -> Result<(), EditError> {
        let selection = *self.steps.selection();
        if !selection.is_caret() {
            let edit = self.steps.model().delete_selection(&selection)?;
            self.steps.run(edit)?;
        }
        let mut blocks = excerpt.blocks.as_slice();
        let mut is_first = true;
        while let Some(block) = blocks.first() {
            if let Block::Table(table) = block {
                self.table(table)?;
                blocks = &blocks[1..];
            } else {
                let texts = blocks.iter().map_while(|block| match block {
                    Block::Paragraph(paragraph) => Some(paragraph),
                    Block::Table(_) => None,
                });
                let texts: Vec<&Paragraph> = texts.collect();
                blocks = &blocks[texts.len()..];
                self.paragraphs(&texts, !is_first)?;
            }
            is_first = false;
        }
        Ok(())
    }

    /// `is_apart` — перед абзацами вставлена таблица, с прежним текстом под
    /// ней они не сливаются.
    fn paragraphs(&mut self, texts: &[&Paragraph], is_apart: bool) -> Result<(), EditError> {
        let at = self.caret();
        let document = self.steps.model();
        let place = document.paragraph(at.paragraph)?;
        let was_empty = place.is_empty();
        let has_tail = at.offset < place.len();
        let was_heading = document.heading_level(place).is_some();
        let mut lines: Vec<String> = texts.iter().map(|text| line(text)).collect();
        let is_split = is_apart && has_tail;
        if is_split {
            lines.push(String::new());
        }
        let edit = document.insert_text(&Selection::caret(at), &lines.join("\n"))?;
        self.steps.run(edit)?;
        let document = self.steps.model();
        let first = document.index_of(at.paragraph)?;
        let ids = document.paragraphs()[first..].iter().map(|own| own.id);
        let ids: Vec<ParagraphId> = ids.take(texts.len()).collect();

        let last = texts.len() - 1;
        // Крайние абзацы, которые слились с прежним текстом, живут по его
        // правилам.
        let is_own = |index: usize| {
            let head = index > 0 || was_empty || (at.offset == 0 && last > 0);
            head && (index < last || !has_tail || is_split)
        };
        let mut operations = Vec::new();
        for (index, (text, id)) in texts.iter().zip(&ids).enumerate() {
            let offset = if index == 0 { at.offset } else { 0 };
            let kind = if is_own(index) {
                text.kind
            } else {
                Kind::Plain
            };
            if is_own(index) {
                self.shape(*id, text, was_heading, &mut operations);
            }
            self.dress(Position::new(*id, offset), text, kind, &mut operations)?;
        }
        self.steps.apply(operations)?;
        let own = texts.iter().zip(&ids).enumerate();
        let own = own.filter(|(index, _)| is_own(*index));
        self.lists(own.map(|(_, (text, id))| (*text, *id)))
    }

    pub fn lists<'a>(
        &mut self,
        texts: impl Iterator<Item = (&'a Paragraph, ParagraphId)>,
    ) -> Result<(), EditError> {
        let mut lists = Lists::default();
        for (text, id) in texts {
            match text.item {
                Some(item) => lists.item(&mut self.steps, id, item)?,
                None => lists.end(),
            }
        }
        lists.flush(&mut self.steps)
    }

    /// Стиль и выравнивание собственного абзаца фрагмента.
    pub fn shape(
        &self,
        paragraph: ParagraphId,
        text: &Paragraph,
        was_heading: bool,
        operations: &mut Vec<Operation>,
    ) {
        let document = self.steps.model();
        let named = |name: &str| {
            let mut styles = document.styles.iter();
            let known = styles.find(|style| style.name.eq_ignore_ascii_case(name));
            known.map(|style| style.id.clone())
        };
        let style = match text.kind {
            Kind::Heading(level) => document.heading_style(level).map(|style| style.id.clone()),
            Kind::Quote => named("quote"),
            Kind::Plain | Kind::Code => None,
        };
        // Обычный текст сохраняет стиль места, но заголовком не становится.
        if style.is_some() || was_heading {
            operations.push(Operation::SetStyle { paragraph, style });
        }
        if text.item.is_none() {
            operations.push(Operation::SetList {
                paragraph,
                list: None,
            });
        }
        if let Some(align) = text.align {
            operations.push(Operation::SetAlignment {
                paragraph,
                alignment: Some(match align {
                    Align::Start => Alignment::Start,
                    Align::Center => Alignment::Center,
                    Align::End => Alignment::End,
                    Align::Justify => Alignment::Justify,
                }),
            });
        }
    }

    /// Заменяет вставленный простой текст оформленным и запоминает рисунки.
    pub fn dress(
        &mut self,
        at: Position,
        text: &Paragraph,
        kind: Kind,
        operations: &mut Vec<Operation>,
    ) -> Result<(), EditError> {
        let document = self.steps.model();
        let base = document
            .paragraph(at.paragraph)?
            .content
            .format_after(at.offset);
        let mut with = Fragment::default();
        for piece in &text.pieces {
            match piece {
                Piece::Text(words, look) => {
                    with.push_text(
                        &clean(words),
                        format(document, &base, look, kind, text.kind),
                    );
                }
                Piece::Picture(picture) => {
                    let place = Position::new(at.paragraph, at.offset + with.len());
                    self.pictures.push((place, picture.clone()));
                }
            }
        }
        if !with.is_empty() {
            operations.push(Operation::Replace {
                paragraph: at.paragraph,
                range: at.offset..at.offset + with.len(),
                with,
            });
        }
        Ok(())
    }

    fn table(&mut self, table: &Table) -> Result<(), EditError> {
        let at = self.caret();
        // Таблица разрывает абзац: его продолжение уходит под неё.
        if at.offset < self.steps.model().paragraph(at.paragraph)?.len() {
            let edit = self
                .steps
                .model()
                .insert_text(&Selection::caret(at), "\n")?;
            self.steps.run(edit)?;
            self.steps.select(Selection::caret(at));
        }
        if table::insert(self, table)? {
            return Ok(());
        }
        // Таблица сюда не помещается: остаётся её текст.
        let rows = table.texts().into_iter().map(|row| {
            let cells = row.iter().map(|cell| cell.replace(['\n', '\t'], " "));
            let mut line = Paragraph::default();
            line.push(&cells.collect::<Vec<_>>().join("\t"), &Look::default());
            line
        });
        let rows: Vec<Paragraph> = rows.collect();
        self.paragraphs(&rows.iter().collect::<Vec<_>>(), true)
    }

    pub fn caret(&self) -> Position {
        self.steps.selection().head
    }

    fn place_pictures(&mut self) -> Result<(), EditError> {
        let mut caret = self.caret();
        let mut previous: Option<ParagraphId> = None;
        let mut shift = 0;
        for (place, source) in std::mem::take(&mut self.pictures) {
            if previous.replace(place.paragraph) != Some(place.paragraph) {
                shift = 0;
            }
            let Ok(picture) = read_picture(source.data.to_vec()) else {
                self.skipped += 1;
                continue;
            };
            let at = Position::new(place.paragraph, place.offset + shift);
            let label: String = source
                .description
                .chars()
                .filter(|c| !c.is_control())
                .collect();
            let model = self.steps.model();
            let edit = model.insert_picture(
                at,
                picture.data,
                (picture.width, picture.height),
                picture.orientation,
                &label,
            );
            if edit.and_then(|edit| self.steps.run(edit)).is_err() {
                self.skipped += 1;
                continue;
            }
            self.resize(at, source.size)?;
            shift += OBJECT.len_utf8();
            if caret.paragraph == place.paragraph && caret.offset >= at.offset {
                caret.offset += OBJECT.len_utf8();
            }
        }
        self.steps.select(Selection::caret(caret));
        Ok(())
    }

    /// Рисунок сохраняет показанный размер, если он не шире места.
    fn resize(&mut self, at: Position, size: Option<(f32, f32)>) -> Result<(), EditError> {
        let paragraph = self.steps.model().paragraph(at.paragraph)?;
        let number = paragraph.text()[..at.offset].matches(OBJECT).count();
        let own = paragraph.content.objects().get(number);
        let (Some((width, height)), Some(own)) = (size, own.and_then(|own| own.size)) else {
            return Ok(());
        };
        let is_usual = |side: f32| side.is_finite() && side >= 1.0;
        if !is_usual(width) || !is_usual(height) || width > own.0 || height > own.1 {
            return Ok(());
        }
        let change = Operation::ImageSize(at.paragraph, number, (width, height));
        // Неподходящий размер не повод отказаться от рисунка.
        drop(self.steps.apply(vec![change]));
        Ok(())
    }
}

/// Текст абзаца в том виде, в каком его примет документ. Перевод строки
/// внутри абзаца временно занимает пробел: длина та же.
pub(super) fn line(text: &Paragraph) -> String {
    clean(&text.text()).replace('\n', " ")
}

fn clean(text: &str) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let is_kept = |c: &char| *c != OBJECT && (!c.is_control() || matches!(c, '\t' | '\n'));
    text.chars().filter(is_kept).collect()
}

/// Начертание берётся у фрагмента, а незаданные кегль, шрифт и цвет — у места.
/// `kind` — вид абзаца, каким он встал, `source` — каким был.
fn format(
    document: &Document,
    base: &TextFormat,
    look: &Look,
    kind: Kind,
    source: Kind,
) -> TextFormat {
    let on = |value: bool| value.then_some(true);
    let mut format = TextFormat {
        revision: base.revision.clone(),
        comments: base.comments.clone(),
        ..TextFormat::default()
    };
    if !matches!(kind, Kind::Heading(_)) {
        format.half_points = base.half_points;
        format.color = base.color;
        format.font.clone_from(&base.font);
    }
    // Заголовок без своего стиля остаётся заметным.
    let has_style = match kind {
        Kind::Heading(level) => document.heading_style(level).is_some(),
        _ => false,
    };
    format.bold = on(look.bold || (matches!(source, Kind::Heading(_)) && !has_style));
    format.italic = on(look.italic);
    format.underline = on(look.underline);
    format.strike = on(look.strike);
    // Word хранит кегль от 1 до 1638 пунктов.
    let size = look.size.filter(|size| (1.0..=1638.0).contains(size));
    if let Some(size) = size {
        format.half_points = Some((size * 2.0).round() as u16);
    }
    format.color = look.color.or(format.color);
    if look.code || source == Kind::Code {
        format.font = Some(MONO.to_owned());
    } else if let Some(font) = look.font.as_ref().filter(|font| is_font(font)) {
        format.font = Some(font.clone());
    }
    let link = look.link.as_deref().and_then(|link| Link::new(link).ok());
    if let Some(link) = link {
        document.attach_link(&mut format, &link);
    }
    format
}

fn is_font(name: &str) -> bool {
    !name.trim().is_empty() && name.chars().count() <= 200 && !name.chars().any(char::is_control)
}
