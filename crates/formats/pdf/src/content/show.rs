//! Новая запись одного оператора показа. Строки внутри него переставляются
//! числами `TJ`, поэтому всё, что идёт дальше, остаётся на своих местах.

use std::collections::HashMap;
use std::fmt::Write as _;

use hayro_interpret::kurbo::{Point, Vec2};

use super::plan::Piece;
use super::state::State;
use super::trace::{Shown, Trace};
use super::{Obstacle, reason};
use crate::syntax::{elements, number, string_bytes};

/// Что происходит с буквами оператора. Ключ — номер кода внутри него.
#[derive(Default)]
pub(super) struct Work {
    pub gone: Vec<usize>,
    pub kept: HashMap<usize, Piece>,
    pub fresh: Vec<(usize, Piece)>,
}

enum Item {
    Code(Vec<u8>),
    /// Сдвиг из `TJ` в тысячных кегля.
    Gap(f64),
}

#[derive(Clone, PartialEq)]
struct Style {
    font: Vec<u8>,
    size: f64,
    rise: f64,
    color: Option<[u8; 3]>,
}

struct Pen<'s> {
    state: &'s State,
    output: Vec<u8>,
    /// Начатый массив `TJ`.
    list: Vec<u8>,
    style: Style,
    /// Где стоит перо от начала оператора, до растяжения по ширине.
    at: f64,
}

/// Число без лишних нулей.
pub(super) fn digits(value: f64) -> String {
    let text = format!("{value:.4}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" {
        "0".to_owned()
    } else {
        text.to_owned()
    }
}

pub(super) fn paint([red, green, blue]: [u8; 3], mode: i64) -> String {
    let share = |value: u8| digits(f64::from(value) / 255.0);
    let ink = format!("{} {} {}", share(red), share(green), share(blue));
    match has_outline(mode) {
        true => format!("{ink} rg {ink} RG "),
        false => format!("{ink} rg "),
    }
}

fn has_outline(mode: i64) -> bool {
    matches!(mode, 1 | 2 | 5 | 6)
}

fn foreign_color() -> Obstacle {
    reason(
        "цвет строки задан вне её содержимого",
        "the color of the line is set outside its content",
    )
}

impl Pen<'_> {
    fn flush(&mut self) {
        if !self.list.is_empty() {
            self.output.push(b'[');
            self.output.append(&mut self.list);
            self.output.extend_from_slice(b"] TJ ");
        }
    }

    fn change(&mut self, style: Style) -> Result<(), Obstacle> {
        if self.style == style {
            return Ok(());
        }
        self.flush();
        if (&self.style.font, self.style.size) != (&style.font, style.size) {
            self.output.extend_from_slice(&style.font);
            let size = format!(" {} Tf ", digits(style.size));
            self.output.extend_from_slice(size.as_bytes());
        }
        if self.style.rise != style.rise {
            let rise = format!("{} Ts ", digits(style.rise));
            self.output.extend_from_slice(rise.as_bytes());
        }
        if self.style.color != style.color {
            let (fill, stroke) = (&self.state.fill, &self.state.stroke);
            let (Some(fill), Some(stroke)) = (fill, stroke) else {
                return Err(foreign_color());
            };
            match style.color {
                Some(color) => {
                    let ink = paint(color, self.state.mode);
                    self.output.extend_from_slice(ink.as_bytes());
                }
                None => {
                    self.output.extend_from_slice(&fill.bytes("0 g "));
                    if has_outline(self.state.mode) {
                        self.output.extend_from_slice(&stroke.bytes("0 G "));
                    }
                }
            }
        }
        self.style = style;
        Ok(())
    }

    /// Переводит перо. Записанное число округлено, поэтому перо помнит его.
    fn go(&mut self, to: f64) {
        let gap = (self.at - to) * 1000.0 / self.style.size;
        let gap = (gap * 1000.0).round() / 1000.0;
        if gap.abs() < 0.01 {
            return;
        }
        let _ = write!(Text(&mut self.list), "{} ", digits(gap));
        self.at -= gap * self.style.size / 1000.0;
    }

    fn code(&mut self, code: &[u8], width: f64) {
        self.list.push(b'<');
        for byte in code {
            let _ = write!(Text(&mut self.list), "{byte:02X}");
        }
        self.list.push(b'>');
        let word = if code == b" " {
            self.state.word_space
        } else {
            0.0
        };
        self.at += width * self.style.size / 1000.0 + self.state.letter_space + word;
    }
}

/// Форматирование прямо в байты.
pub(super) struct Text<'t>(pub &'t mut Vec<u8>);

impl std::fmt::Write for Text<'_> {
    fn write_str(&mut self, text: &str) -> std::fmt::Result {
        self.0.extend_from_slice(text.as_bytes());
        Ok(())
    }
}

/// Коды и сдвиги оператора. Длина кода видна по числу букв.
fn items(operand: &[u8], count: usize) -> Option<Vec<Item>> {
    let parts = match operand.first()? {
        b'[' => elements(operand)?,
        _ => vec![operand.to_vec()],
    };
    let is_string = |part: &&Vec<u8>| matches!(part.first(), Some(b'(' | b'<'));
    let total: usize = parts
        .iter()
        .filter(is_string)
        .map(|part| string_bytes(part).len())
        .sum();
    let length = total.checked_div(count)?;
    if length == 0 || length * count != total {
        return None;
    }
    let mut output = Vec::new();
    for part in &parts {
        if is_string(&part) {
            let bytes = string_bytes(part);
            if !bytes.len().is_multiple_of(length) {
                return None;
            }
            let codes = bytes.chunks(length);
            output.extend(codes.map(|code| Item::Code(code.to_vec())));
        } else if let Some(gap) = number(part) {
            output.push(Item::Gap(gap));
        }
    }
    Some(output)
}

fn unclear() -> Obstacle {
    reason(
        "кодировка шрифта этой строки не разобрана",
        "the font encoding of this line is not understood",
    )
}

/// Код буквы страницы в том виде, в каком он записан.
pub(super) fn code(trace: &Trace<'_>, shown: &Shown) -> Result<Vec<u8>, Obstacle> {
    let own = &trace.layers[shown.layer];
    let operands = own.operators[shown.operator].operands(&own.data);
    let count = trace.letters_of(shown.layer, shown.operator).len();
    let items = operands.last().and_then(|operand| items(operand, count));
    let codes = items.into_iter().flatten().filter_map(|item| match item {
        Item::Code(code) => Some(code),
        Item::Gap(_) => None,
    });
    codes.into_iter().nth(shown.item).ok_or_else(unclear)
}

/// Раскладывает сдвиг страницы на оси текста: вдоль строки и вверх.
fn along(state: &State, shift: Vec2) -> (f64, f64) {
    let (x, y) = state.axes();
    let turn = x.cross(y);
    (shift.cross(y) / turn, x.cross(shift) / turn)
}

/// Новые операторы на месте прежнего.
pub(super) fn rewrite(
    trace: &Trace<'_>,
    (layer, operator): (usize, usize),
    work: &Work,
) -> Result<Vec<u8>, Obstacle> {
    let own = &trace.layers[layer];
    let place = own.operators[operator];
    let operands = place.operands(&own.data);
    let state = &own.states[&operator];
    let shown = trace.letters_of(layer, operator);
    let known = operands
        .last()
        .and_then(|operand| items(operand, shown.len()));
    let (Some(items), Some((font, size))) = (known, &state.font) else {
        return Err(unclear());
    };
    let base = Style {
        font: font.clone(),
        size: *size,
        rise: state.rise,
        color: None,
    };
    let mut pen = Pen {
        state,
        output: Vec::new(),
        list: Vec::new(),
        style: base.clone(),
        at: 0.0,
    };
    match place.name(&own.data) {
        b"'" => pen.output.extend_from_slice(b"T* "),
        b"\"" => {
            let (word, letter) = (digits(state.word_space), digits(state.letter_space));
            let spaces = format!("{word} Tw {letter} Tc T* ");
            pen.output.extend_from_slice(spaces.as_bytes());
        }
        _ => {}
    }
    // Куда попадает буква: место пера и вид.
    let target = |piece: &Piece, from: &Shown, start: f64| {
        let shift = piece.at - from.letter.place * Point::ZERO;
        let (x, y) = along(state, shift);
        let fresh = piece.fresh.as_ref();
        let style = Style {
            font: fresh.map_or_else(|| font.clone(), |fresh| fresh.font.clone()),
            size: size * piece.scale,
            rise: match y.abs() < 1e-4 {
                true => state.rise,
                false => state.rise + y,
            },
            color: piece.color,
        };
        (start + x / state.stretch, style)
    };
    let mut start = 0.0;
    let mut item = 0;
    for part in items {
        let code = match part {
            Item::Gap(gap) => {
                start -= gap * size / 1000.0;
                continue;
            }
            Item::Code(code) => code,
        };
        let from = shown[item];
        for is_before in [true, false] {
            let kept = work.kept.get(&item);
            if !is_before && (kept.is_some() || !work.gone.contains(&item)) {
                let (to, style) = match kept {
                    Some(piece) => target(piece, from, start),
                    None => (start, base.clone()),
                };
                pen.change(style)?;
                pen.go(to);
                pen.code(&code, from.letter.width);
            }
            let near = work.fresh.iter().filter(|(at, _)| *at == item);
            for (_, piece) in near {
                let Some(fresh) = piece
                    .fresh
                    .as_ref()
                    .filter(|one| one.is_before == is_before)
                else {
                    continue;
                };
                let (to, style) = target(piece, from, start);
                pen.change(style)?;
                pen.go(to);
                pen.code(&fresh.code, fresh.width);
            }
        }
        start += state.advance(from.letter.width, code == b" ");
        item += 1;
    }
    pen.change(base)?;
    pen.go(start);
    pen.flush();
    Ok(pen.output)
}
