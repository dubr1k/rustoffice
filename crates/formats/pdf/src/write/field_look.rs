//! Вид заполненного поля: фон, рамка и текст контурами букв. Стандартные
//! шрифты PDF не содержат кириллицы.

use std::fmt::Write as _;

use ro_pdf::{Frame, Rect};

use super::look::Paper;

/// Наименьший кегль, который подбирается сам, и обычный кегль абзацев.
const MIN_SIZE: f32 = 4.0;
const USUAL_SIZE: f32 = 12.0;
/// Поле от рамки до букв.
const PAD: f32 = 2.0;
/// Больше границ между клетками не рисуется.
const MAX_CELLS: usize = 1000;
/// Подложка выбранной строки списка.
const CHOSEN: [u8; 3] = [153, 193, 218];

pub(super) struct Border {
    pub color: [u8; 3],
    /// Толщина в пунктах страницы.
    pub width: f32,
    pub is_dashed: bool,
    /// Только черта снизу.
    pub is_under: bool,
}

pub(super) struct Style {
    pub color: [u8; 3],
    /// Без кегля текст подгоняется под поле.
    pub size: Option<f32>,
    /// 0 — слева, 1 — по центру, 2 — справа.
    pub align: i32,
    pub flags: i32,
    pub fill: Option<[u8; 3]>,
    pub border: Option<Border>,
}

pub(super) struct Row<'t> {
    pub text: &'t str,
    pub is_chosen: bool,
}

pub(super) enum Shown<'t> {
    Line(&'t str),
    Paragraph(&'t str),
    /// Каждый символ в своей клетке, всего клеток столько.
    Comb(&'t str, usize),
    /// Строки списка и номер первой видимой.
    List(Vec<Row<'t>>, usize),
}

impl Style {
    /// Расстояние от края поля до букв.
    fn inset(&self) -> f32 {
        let border = self.border.as_ref().map_or(0.0, |border| border.width);
        PAD.max(2.0 * border)
    }

    fn start(&self, room: f32, width: f32) -> f32 {
        match self.align {
            1 => (room - width) / 2.0,
            2 => room - width,
            _ => 0.0,
        }
    }
}

pub(super) fn draw(
    paper: &Paper,
    rect: &Rect,
    turns: u8,
    style: &Style,
    shown: &Shown<'_>,
) -> String {
    let frame = Frame::new(rect, turns);
    let mut output = String::new();
    if let Some(fill) = style.fill {
        let area = area(paper, &frame, 0.0);
        let _ = writeln!(output, "{} rg {area} f", paint(fill));
    }
    if let Some(border) = &style.border {
        let width = f64::from(border.width) * paper.unit();
        let dash = if border.is_dashed { " [3] 0 d" } else { "" };
        let half = border.width / 2.0;
        let line = match border.is_under {
            true => {
                let y = frame.height - half;
                let from = paper.pair(frame.point(0.0, y));
                let to = paper.pair(frame.point(frame.width, y));
                format!("{from} m {to} l")
            }
            false => area(paper, &frame, half),
        };
        let color = paint(border.color);
        let _ = writeln!(output, "q {color} RG {width:.3} w{dash} {line} S Q");
    }
    if let (Some(border), Shown::Comb(_, limit)) = (&style.border, shown) {
        let width = f64::from(border.width) * paper.unit();
        let _ = write!(output, "q {} RG {width:.3} w", paint(border.color));
        for at in 1..(*limit).min(MAX_CELLS) {
            let x = frame.width * at as f32 / *limit as f32;
            let from = paper.pair(frame.point(x, 0.0));
            let to = paper.pair(frame.point(x, frame.height));
            let _ = write!(output, " {from} m {to} l S");
        }
        output.push_str(" Q\n");
    }
    let border = style.border.as_ref().map_or(0.0, |border| border.width);
    // Программы заменяют только то, что стоит между этими метками.
    let clip = area(paper, &frame, border);
    let _ = write!(output, "/Tx BMC\nq {clip} W n {} rg", paint(style.color));
    letters(paper, &frame, style, shown, &mut output);
    output.push_str("\nQ\nEMC");
    output
}

fn letters(paper: &Paper, frame: &Frame, style: &Style, shown: &Shown<'_>, output: &mut String) {
    let inset = style.inset();
    let room = (frame.width - 2.0 * inset).max(1.0);
    let mut line = |x: f32, y: f32, text: &str, size: f32| {
        paper.letters(frame, (x, y), text, size, output);
    };
    match shown {
        Shown::Line(text) => {
            let size = style.size.unwrap_or_else(|| {
                let full = (frame.height - inset) / ro_lettering::line_height(1.0);
                let width = ro_lettering::width(text, full);
                let share = if width > room { room / width } else { 1.0 };
                (full * share).max(MIN_SIZE)
            });
            let x = inset + style.start(room, ro_lettering::width(text, size)).max(0.0);
            line(x, middle(frame.height, size), text, size);
        }
        Shown::Paragraph(text) => {
            let height = (frame.height - 2.0 * inset).max(1.0);
            let fits = |size: f32| {
                let count = ro_lettering::wrap(text, room, size).len();
                count as f32 * ro_lettering::line_height(size) <= height
            };
            let size = style.size.unwrap_or_else(|| {
                let mut size = USUAL_SIZE;
                while size > MIN_SIZE && !fits(size) {
                    size -= 0.5;
                }
                size
            });
            let step = ro_lettering::line_height(size);
            for (at, text) in ro_lettering::wrap(text, room, size).iter().enumerate() {
                let y = inset + at as f32 * step;
                if y > frame.height {
                    break;
                }
                let x = inset + style.start(room, ro_lettering::width(text.trim_end(), size));
                line(x, y + ro_lettering::baseline(size), text, size);
            }
        }
        Shown::Comb(text, limit) => {
            let cell = frame.width / *limit as f32;
            let usual = (frame.height - inset) / ro_lettering::line_height(1.0);
            let size = style.size.unwrap_or(usual.max(MIN_SIZE));
            let count = text.chars().count().min(*limit);
            let skipped = match style.align {
                1 => (limit - count) / 2,
                2 => limit - count,
                _ => 0,
            };
            let y = middle(frame.height, size);
            let mut buffer = [0; 4];
            for (at, symbol) in text.chars().take(count).enumerate() {
                let symbol = symbol.encode_utf8(&mut buffer);
                let width = ro_lettering::width(symbol, size);
                let x = (at + skipped) as f32 * cell + (cell - width) / 2.0;
                line(x, y, symbol, size);
            }
        }
        Shown::List(rows, top) => {
            let size = style.size.unwrap_or(USUAL_SIZE);
            let step = ro_lettering::line_height(size);
            let mut places = Vec::new();
            for (at, row) in rows.iter().skip(*top).enumerate() {
                let y = inset + at as f32 * step;
                if y > frame.height {
                    break;
                }
                places.push((y, row));
            }
            for (y, row) in &places {
                if row.is_chosen {
                    let band = band(paper, frame, *y, step);
                    let (back, color) = (paint(CHOSEN), paint(style.color));
                    let _ = write!(output, " {back} rg {band} f {color} rg");
                }
                let base = y + ro_lettering::baseline(size);
                paper.letters(frame, (inset, base), row.text, size, output);
            }
        }
    }
}

/// Базовая линия строки посередине поля.
fn middle(height: f32, size: f32) -> f32 {
    (height - ro_lettering::line_height(size)) / 2.0 + ro_lettering::baseline(size)
}

/// Первая видимая строка списка: прежняя, если выбранное при ней видно.
pub(super) fn first_row(
    rect: &Rect,
    turns: u8,
    style: &Style,
    rows: &[Row<'_>],
    top: usize,
) -> usize {
    let height = Frame::new(rect, turns).height - 2.0 * style.inset();
    let step = ro_lettering::line_height(style.size.unwrap_or(USUAL_SIZE));
    let seen = ((height / step).floor() as usize).max(1);
    let top = top.min(rows.len().saturating_sub(1));
    match rows.iter().position(|row| row.is_chosen) {
        Some(chosen) if chosen < top => chosen,
        Some(chosen) if chosen >= top + seen => chosen + 1 - seen,
        _ => top,
    }
}

fn paint(color: [u8; 3]) -> String {
    let [r, g, b] = color.map(|part| f32::from(part) / 255.0);
    format!("{r:.4} {g:.4} {b:.4}")
}

/// Прямоугольник поля с отступом внутрь.
fn area(paper: &Paper, frame: &Frame, inset: f32) -> String {
    let (right, bottom) = (frame.width - inset, frame.height - inset);
    polygon(
        paper,
        frame,
        [
            (inset, inset),
            (right, inset),
            (right, bottom),
            (inset, bottom),
        ],
    )
}

fn band(paper: &Paper, frame: &Frame, y: f32, height: f32) -> String {
    let (right, bottom) = (frame.width, y + height);
    polygon(
        paper,
        frame,
        [(0.0, y), (right, y), (right, bottom), (0.0, bottom)],
    )
}

fn polygon(paper: &Paper, frame: &Frame, corners: [(f32, f32); 4]) -> String {
    let [a, b, c, d] = corners.map(|(x, y)| paper.pair(frame.point(x, y)));
    format!("{a} m {b} l {c} l {d} l h")
}
