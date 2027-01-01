//! Новая строка по буквам: что остаётся на месте, что сдвигается и какими
//! кодами записываются новые буквы.

use std::collections::HashSet;

use hayro_interpret::kurbo::{Affine, Point, Rect, Vec2};
use ro_pdf::{LineEdit, ParagraphFont};

use super::alphabet::Alphabets;
use super::spare::Spare;
use super::state::State;
use super::trace::{Shown, Trace};
use super::{Obstacle, reason};
use crate::read::text::Part;

/// Ширина пробела, которого в шрифте нет, в тысячных кегля.
const GAP: f64 = 300.0;
/// Допуск у края страницы и вырезки, пункты.
const SLACK: f64 = 1.0;

/// Буква новой строки.
#[derive(Clone)]
pub(super) struct Piece {
    /// Буква страницы: сама эта или та, рядом с которой стоит новая.
    pub host: usize,
    pub fresh: Option<Fresh>,
    /// Начало буквы на базовой линии страницы.
    pub at: Point,
    pub scale: f64,
    pub color: Option<[u8; 3]>,
}

/// Новая буква.
#[derive(Clone)]
pub(super) struct Fresh {
    /// Имя шрифта с косой чертой.
    pub font: Vec<u8>,
    pub code: Vec<u8>,
    pub width: f64,
    /// Записать до буквы страницы, а не после.
    pub is_before: bool,
}

pub(super) struct Plan {
    /// Все буквы прежней строки.
    pub letters: Vec<usize>,
    pub pieces: Vec<Piece>,
    /// Строка не помещается в прежнюю вырезку и записывается отдельно.
    pub is_loose: bool,
}

/// Одинаковые начало и конец строк: байты, до которых тексты совпадают, и
/// места, с которых они совпадают снова.
fn difference(old: &str, new: &str, parts: &[Part]) -> (usize, usize, usize) {
    let pairs = old.char_indices().zip(new.chars());
    let same = pairs.take_while(|((_, a), b)| a == b);
    let mut start: usize = same.map(|((_, symbol), _)| symbol.len_utf8()).sum();
    // Лигатура меняется целиком.
    for (_, range) in parts {
        if range.start < start && start < range.end {
            start = range.start;
        }
    }
    let ends = old[start..].chars().rev().zip(new[start..].chars().rev());
    let same = ends.take_while(|(a, b)| a == b);
    let tail: usize = same.map(|(symbol, _)| symbol.len_utf8()).sum();
    let mut old_end = old.len() - tail;
    for (_, range) in parts {
        if range.start < old_end && old_end < range.end {
            old_end = range.end;
        }
    }
    (start, old_end, new.len() - (old.len() - old_end))
}

/// Те же границы, расширенные до целых слов.
fn words(
    old: &str,
    new: &str,
    (start, old_end, _): (usize, usize, usize),
) -> (usize, usize, usize) {
    let start = old[..start].rfind(char::is_whitespace).map_or(0, |at| {
        at + old[at..].chars().next().map_or(1, char::len_utf8)
    });
    let rest = old[old_end..].find(char::is_whitespace);
    let old_end = rest.map_or(old.len(), |at| old_end + at);
    (start, old_end, new.len() - (old.len() - old_end))
}

/// Коды и ширины новых букв. У пробела без кода только ширина.
type Codes = Vec<(char, Option<Vec<u8>>, f64)>;
type Run = (Vec<u8>, Codes);

struct Line<'t, 'a> {
    trace: &'t Trace<'a>,
    parts: &'t [Part],
}

impl<'t> Line<'t, '_> {
    fn shown(&self, letter: usize) -> &'t Shown {
        &self.trace.letters[letter]
    }

    fn state(&self, letter: usize) -> &'t State {
        self.trace.state(self.shown(letter))
    }

    fn origin(&self, letter: usize) -> Point {
        self.shown(letter).letter.place * Point::ZERO
    }

    /// Где кончается буква вместе с промежутком после неё.
    fn end(&self, letter: usize) -> Point {
        let (shown, state) = (self.shown(letter), self.state(letter));
        let advance = state.advance(shown.letter.width, shown.code == 32);
        self.origin(letter) + state.axes().0 * (state.stretch * advance)
    }

    fn font(&self, letter: usize) -> Result<&'t [u8], Obstacle> {
        let font = self.state(letter).font.as_ref();
        font.map(|font| font.0.as_slice()).ok_or_else(foreign_font)
    }

    /// Коды в одном из шрифтов рядом: в шрифте соседней буквы, других букв
    /// строки или в другой части того же шрифта.
    fn own_codes<'s>(
        &self,
        alphabets: &mut Alphabets,
        host: usize,
        text: &'s str,
    ) -> Result<Vec<(&'s str, Option<Run>)>, Obstacle> {
        let layer = self.shown(host).layer;
        let own = self.font(host)?;
        let mut fonts = vec![own.to_vec()];
        let near = self.parts.iter().map(|(letter, _)| *letter);
        for letter in near.filter(|letter| self.shown(*letter).layer == layer) {
            let font = self.font(letter)?;
            if !fonts.iter().any(|known| known == font) {
                fonts.push(font.to_vec());
            }
        }
        fonts.extend(Alphabets::relatives(self.trace, layer, own));
        let mut words: Vec<_> = text
            .split_inclusive(char::is_whitespace)
            // Для неразрывного пробела может понадобиться другой шрифт.
            // Не меняем из-за этого шрифт соседнего слова или числа.
            .flat_map(|word| {
                let left = word.strip_suffix(nonbreaking).unwrap_or(word);
                [left, &word[left.len()..]]
            })
            .filter(|word| !word.is_empty())
            .map(|word| (word, None))
            .collect();
        for font in fonts {
            let Some(alphabet) = alphabets.get(self.trace, layer, &font) else {
                continue;
            };
            let used: HashSet<u32> = self.trace.codes(layer, &font);
            for (word, encoded) in &mut words {
                if encoded.is_some() {
                    continue;
                }
                let codes = word.chars().map(|symbol| {
                    let symbol = plain_space(symbol);
                    match alphabet.code(symbol, &used) {
                        Some((code, width)) => {
                            let bytes = code.to_be_bytes()[4 - alphabet.bytes..].to_vec();
                            Some((symbol, Some(bytes), width))
                        }
                        None => (symbol == ' ').then_some((symbol, None, GAP)),
                    }
                });
                if let Some(codes) = codes.collect() {
                    *encoded = Some((font.clone(), codes));
                }
            }
            if words.iter().all(|(_, codes)| codes.is_some()) {
                break;
            }
        }
        Ok(words)
    }
}

fn nonbreaking(symbol: char) -> bool {
    matches!(symbol, '\u{a0}' | '\u{202f}')
}

fn plain_space(symbol: char) -> char {
    if symbol.is_whitespace() && !nonbreaking(symbol) {
        ' '
    } else {
        symbol
    }
}

fn foreign_font() -> Obstacle {
    reason(
        "шрифт строки задан вне её содержимого",
        "the font of the line is set outside its content",
    )
}

/// Собирает новую строку.
pub(super) fn plan(
    trace: &Trace<'_>,
    alphabets: &mut Alphabets,
    spare: &mut Spare,
    index: usize,
    edit: &LineEdit,
) -> Result<Plan, Obstacle> {
    let parts = trace.parts[index].as_slice();
    let line = Line { trace, parts };
    let letters: Vec<usize> = parts.iter().map(|(letter, _)| *letter).collect();
    let Some(first) = letters.first().copied() else {
        return Err(reason("в строке нет букв", "the line has no letters"));
    };
    for letter in &letters {
        let (shown, state) = (line.shown(*letter), line.state(*letter));
        if shown.is_vertical {
            return Err(reason(
                "текст записан сверху вниз",
                "the text is written vertically",
            ));
        }
        let (along, up) = state.axes();
        let size = state.font.as_ref().ok_or_else(foreign_font)?.1;
        if edit.paragraph_width.is_some() && (along.x <= 0.0 || along.y.abs() > along.x * 0.02) {
            return Err(reason(
                "абзац должен состоять из горизонтальных строк",
                "a paragraph requires horizontal lines",
            ));
        }
        let turn = along.cross(up) * size * state.stretch;
        if !turn.is_finite() || turn.abs() < 1e-9 {
            return Err(reason("буквы вырождены", "the letters are degenerate"));
        }
    }
    // Режим 3 — буквы без заливки и обводки: так записан распознанный слой.
    if letters.iter().all(|letter| line.state(*letter).mode == 3) {
        return Err(reason(
            "это невидимый слой поверх снимка, правка не изменит то, что видно на странице",
            "this is an invisible layer over a picture, so the edit would not change what the page shows",
        ));
    }
    let new = edit.text.trim();
    if new.is_empty() {
        return Ok(Plan {
            letters,
            pieces: Vec::new(),
            is_loose: false,
        });
    }
    let old = edit.origin.text.as_str();
    let mut bounds = match edit.font {
        ParagraphFont::Original => difference(old, new, parts),
        // При явной смене шрифта переписываются даже совпавшие символы.
        ParagraphFont::UbuntuLight => (0, old.len(), new.len()),
    };
    let host = |(start, old_end, _): (usize, usize, usize)| {
        let mut inside = parts.iter();
        let removed = inside.find(|(_, range)| range.start >= start && range.end <= old_end);
        let before = || parts.iter().rfind(|(_, range)| range.end <= start);
        match (removed, before()) {
            (Some((letter, _)), _) => (*letter, true),
            (None, Some((letter, _))) => (*letter, false),
            (None, None) => (first, true),
        }
    };
    let mut fresh = Vec::new();
    if bounds.0 < bounds.2 {
        let text = &new[bounds.0..bounds.2];
        let runs = if edit.font == ParagraphFont::Original {
            let runs = line.own_codes(alphabets, host(bounds).0, text)?;
            // Если шрифт пришлось сменить, сохраняем цельность граничных слов.
            // Остальные слова строки остаются набраны исходным шрифтом.
            let full = words(old, new, bounds);
            if full != bounds && runs.iter().any(|(_, codes)| codes.is_none()) {
                bounds = full;
                line.own_codes(alphabets, host(bounds).0, &new[bounds.0..bounds.2])?
            } else {
                runs
            }
        } else {
            vec![(text, None)]
        };
        for (word, run) in runs {
            if let Some(run) = run {
                fresh.push(run);
                continue;
            }
            let codes = word.chars().map(|symbol| {
                let symbol = plain_space(symbol);
                let (code, width) = spare.code(symbol).ok_or(Obstacle::Symbol(symbol))?;
                Ok((symbol, Some(code.to_be_bytes().to_vec()), width))
            });
            let codes: Result<Codes, Obstacle> = codes.collect();
            fresh.push((spare.font().to_vec(), codes?));
        }
    }
    let (start, old_end, _) = bounds;
    let (host, is_before) = host(bounds);
    let state = line.state(host);
    let along = state.axes().0 * state.stretch;

    let next = parts.iter().find(|(_, range)| range.start >= old_end);
    let last = parts.iter().rfind(|(_, range)| range.end <= old_end);
    // Пробел без своего кода — это просто расстояние между буквами.
    let edge = last.map_or(0, |(_, range)| range.end);
    let is_joined = next.is_some_and(|(_, range)| range.start == edge || edge < old_end);
    let has_removed = parts
        .iter()
        .any(|(_, range)| range.start >= start && range.end <= old_end);
    let mut pen = match next {
        _ if has_removed => line.origin(host),
        Some((letter, range)) if start == old_end && range.start == start => line.origin(*letter),
        _ => {
            let before = parts.iter().rfind(|(_, range)| range.end <= start);
            let is_apart = before.is_some_and(|(_, range)| range.end < start);
            let skipped = if is_apart { GAP } else { 0.0 };
            let size = state.font.as_ref().map_or(0.0, |font| font.1);
            line.end(host) + along * (skipped * size / 1000.0)
        }
    };
    let finish = match (next, last) {
        (Some((letter, _)), _) if is_joined => line.origin(*letter),
        (_, Some((letter, _))) => line.end(*letter),
        _ => pen,
    };

    let shift = Vec2::new(f64::from(edit.shift.x), f64::from(edit.shift.y));
    let scale = f64::from(edit.scale);
    let anchor = line.origin(first);
    let placed = |point: Point| anchor + (point - anchor) * scale + shift;
    let mut pieces = Vec::new();
    let piece = |host: usize, fresh: Option<Fresh>, at: Point| Piece {
        host,
        fresh,
        at: placed(at),
        scale,
        color: edit.color,
    };
    let kept = parts.iter().filter(|(_, range)| range.end <= start);
    pieces.extend(kept.map(|(letter, _)| piece(*letter, None, line.origin(*letter))));
    for (font, codes) in fresh {
        for (symbol, code, width) in codes {
            let is_short = code.as_ref().is_some_and(|code| code.len() == 1);
            let own = pen;
            pen += along * state.advance(width, symbol == ' ' && is_short);
            let Some(code) = code else { continue };
            let fresh = Fresh {
                font: font.clone(),
                code,
                width,
                is_before,
            };
            pieces.push(piece(host, Some(fresh), own));
        }
    }
    let moved = pen - finish;
    let kept = parts.iter().filter(|(_, range)| range.start >= old_end);
    pieces.extend(kept.map(|(letter, _)| piece(*letter, None, line.origin(*letter) + moved)));

    if let Some(width) = edit.paragraph_width {
        let area = reach(trace, &pieces);
        let left = f64::from(edit.origin.rect.x + edit.shift.x);
        if !width.is_finite() || area.x0 < left - 0.5 || area.x1 > left + f64::from(width) + 0.5 {
            return Err(reason(
                "с точной шириной букв строка выходит за границы абзаца. Увеличьте ширину, перенесите слово или выберите Ubuntu Light",
                "the actual glyphs exceed the paragraph bounds. Increase the width, move a word to the next line or select Ubuntu Light",
            ));
        }
    }
    let is_loose = !fits(&line, &pieces)?;
    Ok(Plan {
        letters,
        pieces,
        is_loose,
    })
}

/// Помещаются ли сдвинутые буквы в прежнюю вырезку. За край страницы строка
/// не выходит.
fn fits(line: &Line<'_, '_>, pieces: &[Piece]) -> Result<bool, Obstacle> {
    let page = line.trace.area.inflate(SLACK, SLACK);
    let mut is_inside = true;
    for piece in pieces {
        let shown = line.shown(piece.host);
        let is_still = (piece.at - line.origin(piece.host)).hypot() < 0.01;
        let is_blank = shown.letter.text.trim().is_empty() && piece.fresh.is_none();
        if (is_still && piece.fresh.is_none() && piece.scale == 1.0) || is_blank {
            continue;
        }
        let state = line.state(piece.host);
        let area = middle(state, piece, shown.letter.width);
        if !contains(&page, &area) {
            return Err(reason(
                "строка не помещается на странице",
                "the line does not fit on the page",
            ));
        }
        is_inside &= contains(&state.clip.inflate(SLACK, SLACK), &area);
    }
    Ok(is_inside)
}

/// Черта посередине буквы: высота строки известна лишь приблизительно.
fn middle(state: &State, piece: &Piece, width: f64) -> Rect {
    let size = state.font.as_ref().map_or(0.0, |font| font.1) * piece.scale;
    let width = piece.fresh.as_ref().map_or(width, |fresh| fresh.width);
    let (along, up) = state.axes();
    let from = piece.at + up * (size * 0.25);
    Rect::from_points(from, from + along * (state.stretch * size * width / 1000.0))
}

pub(super) fn contains(outer: &Rect, inner: &Rect) -> bool {
    outer.x0 <= inner.x0 && outer.y0 <= inner.y0 && outer.x1 >= inner.x1 && outer.y1 >= inner.y1
}

/// Область, в которую попадает вся новая строка.
pub(super) fn reach(trace: &Trace<'_>, pieces: &[Piece]) -> Rect {
    let areas = pieces.iter().map(|piece| {
        let shown = &trace.letters[piece.host];
        middle(trace.state(shown), piece, shown.letter.width)
    });
    areas
        .reduce(|all, area| all.union(area))
        .unwrap_or(Rect::ZERO)
}

/// Матрица текста, в которой начало координат — начало буквы.
pub(super) fn text_place(state: &State, at: Point) -> Affine {
    let (along, up) = state.axes();
    Affine::new([along.x, along.y, up.x, up.y, at.x, at.y])
}
