//! Шрифты листа и текст фигур.

use ro_figures as figures;
use ro_ledger::{Font, Run, Script, Underline};

use crate::draw::{Anchor, Body};
use crate::file::File;
use crate::paint::emu;
use crate::text::{self, Align, Label, Letters, Line, Paragraph, Piece, Texts};

/// Шрифт новых таблиц Numbers.
const FONT: &str = "Helvetica Neue";
const SIZE: f64 = 10.0;

pub fn font(own: &Letters) -> Font {
    Font {
        name: own.font.clone().unwrap_or_else(|| FONT.to_owned()),
        size: own.size.unwrap_or(SIZE).clamp(1.0, 409.0),
        bold: own.bold.unwrap_or(false),
        italic: own.italic.unwrap_or(false),
        underline: match own.underline {
            None | Some(text::Underline::None) => Underline::None,
            Some(text::Underline::Double) => Underline::Double,
            Some(_) => Underline::Single,
        },
        strike: own.strike.unwrap_or(false),
        script: match own.script {
            Some(text::Script::Above) => Script::Above,
            Some(text::Script::Below) => Script::Below,
            _ => Script::Normal,
        },
        // Чёрный цвет у Excel свой, автоматический.
        color: own.color.map(|ink| ink.flat()).filter(|ink| *ink != [0; 3]),
    }
}

/// Куски текста ячейки и первая ссылка в нём.
pub fn runs(lines: &[Line], base: &Letters) -> (Vec<Run>, Option<String>) {
    let mut output: Vec<Run> = Vec::new();
    let mut link = None;
    let usual = font(base);
    let mut put = |text: &str, font: Option<Font>| match output.last_mut() {
        Some(last) if last.font == font => last.text.push_str(text),
        _ if text.is_empty() => {}
        _ => output.push(Run {
            text: text.to_owned(),
            font,
        }),
    };
    for (index, line) in lines.iter().enumerate() {
        if index > 0 {
            put("\n", None);
        }
        let own = Letters::of(&line.style).over(base.clone());
        for run in &line.runs {
            let own = font(&run.letters.clone().over(own.clone()));
            let own = (own != usual).then_some(own);
            match &run.piece {
                Piece::Text(text) => put(text, own),
                Piece::Line => put("\n", own),
                _ => {}
            }
            link = link.or_else(|| run.link.clone());
        }
    }
    // Один обычный кусок ничем не отличается от простого текста.
    if output.iter().all(|own| own.font.is_none()) {
        output.clear();
    }
    (output, link)
}

/// Отметки списков текстом: у фигур листа своих списков нет.
#[derive(Default)]
struct Marks(Vec<u32>);

impl Marks {
    fn next(&mut self, file: &File, line: &Line) -> String {
        let Some((id, level)) = line.list else {
            self.0.clear();
            return String::new();
        };
        self.0.resize(level + 1, 0);
        self.0[level] += 1;
        let levels = text::levels(file, id);
        match levels.get(level).map(|own| &own.label) {
            Some(Label::Text(own)) => format!("{own} "),
            Some(Label::Number(_, before, after)) => {
                format!("{before}{}{after} ", self.0[level])
            }
            _ => String::new(),
        }
    }
}

fn style(own: &Letters) -> figures::Style {
    let font = font(own);
    figures::Style {
        size: (font.size * 100.0).round() as u32,
        bold: font.bold,
        italic: font.italic,
        underline: font.underline != Underline::None,
        strike: font.strike,
        color: own.color.map(|ink| ink.color(1.0)),
        font: Some(font.name),
    }
}

/// Текст внутри фигуры.
pub fn body(file: &File, texts: &mut Texts, own: &Body) -> figures::Body {
    let mut marks = Marks::default();
    let lines = texts.read(Some(own.storage));
    let paragraphs = lines.iter().map(|line| {
        let base = Letters::of(&line.style);
        let mark = marks.next(file, line);
        let side = match Paragraph::of(&line.style).align {
            Some(Align::Center) => figures::Side::Center,
            Some(Align::Right) => figures::Side::End,
            Some(Align::Justify) => figures::Side::Justify,
            _ => figures::Side::Start,
        };
        let mut runs = Vec::new();
        if !mark.is_empty() {
            runs.push(figures::Run {
                text: mark,
                style: style(&base),
            });
        }
        for run in &line.runs {
            let text = match &run.piece {
                Piece::Text(text) => text.clone(),
                Piece::Line => figures::BREAK.to_string(),
                _ => continue,
            };
            runs.push(figures::Run {
                text,
                style: style(&run.letters.clone().over(base.clone())),
            });
        }
        figures::Paragraph::new(side, runs, style(&base))
    });
    figures::Body {
        paragraphs: paragraphs.collect(),
        anchor: match own.anchor {
            Anchor::Top => figures::Anchor::Top,
            Anchor::Middle => figures::Anchor::Middle,
            Anchor::Bottom => figures::Anchor::Bottom,
        },
        insets: own.insets.map(emu),
        wraps: !own.grows.0,
        flow: match own.is_vertical {
            true => figures::Flow::Down,
            false => figures::Flow::Horizontal,
        },
    }
}
