//! Абзацы и участки текста фигуры.

use std::cell::Cell;
use std::collections::BTreeSet;

use ro_codecs::bytes::Bytes;
use ro_odraw::Record;
use ro_slides::{Link, Marker, TextParagraph, TextRun, TextStyle};

use super::levels::{LEVELS, Step, Styles};
use super::passage::{self, Field, Passage};
use super::shapes::Canvas;
use super::{Reader, numbering};
use crate::lost::Loss;

const PARAGRAPH: u16 = 0x0D;

/// Оформление текста участками.
struct Dress {
    paragraphs: Vec<(usize, (usize, Step))>,
    texts: Vec<(usize, (TextStyle, u8))>,
}

impl Dress {
    fn read(styles: &Styles, data: &[u8], count: usize) -> Self {
        let mut input = Bytes::new(data);
        let paragraphs = passage::runs(&mut input, count, |input| {
            let level = usize::from(input.u16()?).min(LEVELS - 1);
            Some((level, styles.paragraph(input)?))
        });
        let texts = passage::runs(&mut input, count, |input| styles.text(input));
        Self { paragraphs, texts }
    }
}

impl<'a> Reader<'a> {
    /// Абзацы с прямым оформлением. `steps` — уровни, которые абзац и так
    /// наследует, `data` — данные фигуры, где лежит нумерация.
    pub(super) fn paragraphs(
        &mut self,
        passage: &Passage<'a>,
        steps: &[Step],
        canvas: &Canvas<'a, '_>,
        data: Option<&Record<'a>>,
    ) -> Vec<TextParagraph> {
        let count = passage.units.len();
        let dress = {
            let styles = Styles {
                scheme: canvas.scheme,
                fonts: &self.fonts,
                has_relief: Cell::default(),
            };
            let dress = Dress::read(&styles, passage.style, count);
            if styles.has_relief.get() {
                self.lost.add(Loss::Relief);
            }
            dress
        };
        let marks: Vec<(usize, u8)> = dress
            .texts
            .iter()
            .map(|(end, (_, mark))| (*end, *mark))
            .collect();
        let mut numbers = data
            .map(|own| numbering::read(own, &marks))
            .unwrap_or_default();
        if let Some(own) = passage.numbering.as_ref().filter(|_| numbers.is_empty()) {
            numbers = numbering::spans(own, &marks);
        }
        let links: Vec<(usize, usize, Link)> = passage
            .actions
            .iter()
            .filter_map(|(start, end, own)| Some((*start, *end, self.link(own)?)))
            .collect();
        let mut cuts: BTreeSet<usize> = dress.texts.iter().map(|(end, _)| *end).collect();
        cuts.extend(links.iter().flat_map(|(start, end, _)| [*start, *end]));
        cuts.extend(passage.fields.iter().flat_map(|(at, _)| [*at, at + 1]));

        let mut output = Vec::new();
        let mut start = 0;
        loop {
            let rest = passage.units[start..].iter();
            let size = rest.take_while(|unit| **unit != PARAGRAPH).count();
            let end = start + size;
            let (level, own) = passage::at(&dress.paragraphs, start)
                .cloned()
                .unwrap_or_default();
            let mut paragraph = line(level, &own, steps);
            if let Some(number) = numbering::at(&numbers, start).filter(|_| {
                let step = own.over(steps.get(level).unwrap_or(&Step::default()));
                step.dots.is_shown()
            }) {
                paragraph.bullet = Some(Some(number));
            }
            let inner = cuts.range(start + 1..end.max(start + 1)).copied();
            let ends: Vec<usize> = inner.chain([end]).collect();
            let mut from = start;
            for to in ends {
                let style = passage::at(&dress.texts, from).map(|(style, _)| style.clone());
                let link = links
                    .iter()
                    .find(|(start, end, _)| (*start..*end).contains(&from));
                let run = TextRun {
                    text: String::from_utf16_lossy(&passage.units[from..to]),
                    style: style.unwrap_or_default(),
                    link: link.map(|(_, _, link)| link.clone()),
                    ..TextRun::default()
                };
                let field = passage
                    .fields
                    .iter()
                    .find(|(at, _)| *at == from && to > from);
                let run = match field {
                    Some((_, field)) => self.field(*field, run, canvas),
                    None => run,
                };
                // У пустого абзаца остаётся один участок с оформлением.
                if !run.text.is_empty() || start == end {
                    paragraph.runs.push(run);
                }
                from = to;
            }
            output.push(paragraph);
            if end >= count {
                break;
            }
            start = end + 1;
        }
        output
    }

    /// Кэш поля для показа до обновления в PowerPoint. Форматы с
    /// произвольной строкой RTF сводятся к короткой дате с предупреждением.
    pub(super) fn date_run(&mut self, index: u8, run: TextRun) -> TextRun {
        let index = if index <= 12 {
            index
        } else {
            self.lost.add(Loss::Date);
            0
        };
        let stamp = &self.stamp;
        let text = match index {
            7 | 8 => stamp
                .get(..if index == 7 { 16 } else { 19 })
                .map(|s| s.replace('T', " ")),
            9..=12 => stamp
                .get(11..if index % 2 == 1 { 16 } else { 19 })
                .map(str::to_owned),
            _ => stamp.get(..10).map(str::to_owned),
        }
        .unwrap_or_else(|| "—".into());
        TextRun {
            text,
            locked: true,
            date_format: Some(index),
            is_number: false,
            ..run
        }
    }

    /// Поле на месте одного знака.
    fn field(&mut self, field: Field, run: TextRun, canvas: &Canvas) -> TextRun {
        let text = match field {
            Field::Number => canvas.number.to_string(),
            Field::Footer => canvas.footer.text.clone().unwrap_or_default(),
            Field::Header => String::new(),
            Field::Date(index) => return self.date_run(index, run),
            Field::FooterDate => {
                if let Some(index) = canvas.footer.automatic {
                    return self.date_run(index, run);
                }
                canvas.footer.date.clone().unwrap_or_default()
            }
        };
        let is_number = field == Field::Number;
        TextRun {
            text,
            locked: is_number,
            is_number,
            ..run
        }
    }
}

/// Абзац без текста. Записывается только то, что задано у него самого.
fn line(level: usize, own: &Step, steps: &[Step]) -> TextParagraph {
    let has_dots = own.dots.is_set();
    let base = steps.get(level).cloned().unwrap_or_default();
    let full = own.over(&base);
    TextParagraph {
        level: level as u8,
        align: own.align,
        bullet: has_dots.then(|| full.dots.bullet()),
        marker: match has_dots {
            true => full.dots.marker(),
            false => Marker::default(),
        },
        line: own.line,
        before: own.before,
        after: own.after,
        tabs: own.tabs.clone(),
        ..TextParagraph::default()
    }
}
