//! Указатель слов в последнем потоке страницы. Храним только геометрию,
//! длины и признаки. Сами слова читаем из невидимых глифов, без запасной
//! копии, которая могла бы пережить вымарывание.

use std::fmt::Write;

use hayro_interpret::hayro_syntax::object::{Array, Dict, Name, Stream};
use hayro_interpret::hayro_syntax::page::Page as Source;
use ro_pdf::{OcrLayer, OcrWord, Page, Rect};

use super::{Alphabet, content, positioned};
use crate::read::geometry::{to_page, turned};

pub(super) const VERSION: &str = "RoOcrVersion";
const MAX_WORDS: usize = 50_000;
const MAX_STREAM: usize = 16 * 1024 * 1024;
const MAX_FONTS: usize = 512;

fn rect(area: Rect) -> String {
    format!("{} {} {} {}", area.x, area.y, area.width, area.height)
}

pub(super) fn header(page: &Page, fonts: &[String]) -> Option<String> {
    if fonts.len() > MAX_FONTS || page.ocr.len() > MAX_WORDS {
        return None;
    }
    let mut output = format!("\nQ\n%Fonts {}\n", fonts.join(" "));
    let mut count = 0;
    for layer in &page.ocr {
        count += layer.words.len();
        if count > MAX_WORDS || layer.language.len() > 256 {
            return None;
        }
        let language: String = layer.language.bytes().map(|b| format!("{b:02x}")).collect();
        let turns = (layer.turns % 4 + 4 - page.turns % 4) % 4;
        writeln!(output, "%Layer {} {turns} x{language}", rect(layer.region)).ok()?;
        let upright = layer.turned(turns, (page.width, page.height));
        for (index, word) in layer.words.iter().enumerate() {
            let at = &upright.words[index];
            let space = upright
                .words
                .get(index + 1)
                .is_some_and(|next| next.line == at.line && next.rect.x > at.rect.x);
            writeln!(
                output,
                "%Word {} {} {} {} {} {space}",
                rect(word.rect),
                word.line,
                word.confidence,
                word.corrected,
                word.text.len()
            )
            .ok()?;
        }
    }
    Some(output)
}

/// Состав потоков должен остаться таким, каким его записал RustOffice.
pub(super) fn tail(source: &Source<'_>) -> Option<Vec<u8>> {
    let parts = source.raw().get::<Array<'_>>("Contents")?;
    let mut streams = parts.iter::<Stream<'_>>();
    let first = streams.next()?;
    let (index, last) = streams.enumerate().last()?;
    if last.dict().get::<i32>(VERSION) != Some(1)
        || parts.raw_iter().count() != index + 2
        || first.decoded_data().ok()?.as_ref() != b"q\n"
    {
        return None;
    }
    let data = last.decoded_data().ok()?;
    (data.len() <= MAX_STREAM).then(|| data.into_owned())
}

fn area(tokens: &mut std::str::SplitAsciiWhitespace<'_>, bounds: Rect) -> Option<Rect> {
    let mut number = || tokens.next()?.parse::<f32>().ok();
    let area = Rect::new(number()?, number()?, number()?, number()?);
    (area.is_finite() && area.width > 0. && area.height > 0. && area.intersects(&bounds))
        .then_some(area)
}

fn language(value: &str) -> Option<String> {
    let hex = value.strip_prefix('x')?;
    if !hex.is_ascii() || hex.len() > 512 || !hex.len().is_multiple_of(2) {
        return None;
    }
    let bytes = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).ok());
    String::from_utf8(bytes.collect::<Option<Vec<_>>>()?).ok()
}

/// Совпадения ключа недостаточно. Воспроизводим все операторы, включая
/// положение каждого слова, и требуем совпадения потока байт в байт.
pub(crate) fn restore(source: &Source<'_>, mut hidden: &str) -> Option<Vec<OcrLayer>> {
    let tail = tail(source)?;
    let raw = std::str::from_utf8(&tail).ok()?;
    let mut lines = raw.strip_prefix("\nQ\n")?.lines();
    let fonts = lines.next()?.strip_prefix("%Fonts ")?;
    let fonts: Vec<_> = fonts
        .split_ascii_whitespace()
        .take(MAX_FONTS + 1)
        .map(str::to_owned)
        .collect();
    if fonts.len() > MAX_FONTS
        || !fonts.iter().all(|font| {
            font.len() <= 15
                && font
                    .strip_prefix("RoOcr")
                    .is_some_and(|number| number.parse::<u32>().is_ok())
        })
    {
        return None;
    }
    let size = source.render_dimensions();
    let mut page = Page::blank(size.0, size.1);
    let bounds = page.bounds();
    let mut count = 0;
    for line in lines.take_while(|line| line.starts_with('%')) {
        let mut tokens = line.split_ascii_whitespace();
        match tokens.next()? {
            "%Layer" if page.ocr.len() < MAX_WORDS => {
                let region = area(&mut tokens, bounds)?;
                let turns = tokens.next()?.parse::<u8>().ok()?;
                if turns > 3 {
                    return None;
                }
                page.ocr.push(OcrLayer {
                    region,
                    turns,
                    language: language(tokens.next()?)?,
                    words: Vec::new(),
                });
            }
            "%Word" if count < MAX_WORDS => {
                count += 1;
                let layer = page.ocr.last_mut()?;
                let rect = area(&mut tokens, bounds)?;
                let line = tokens.next()?.parse().ok()?;
                let confidence = tokens.next()?.parse::<f32>().ok()?;
                let corrected = tokens.next()?.parse().ok()?;
                let length = tokens.next()?.parse().ok()?;
                let space = tokens.next()?.parse::<bool>().ok()?;
                let (text, rest) = hidden.split_at_checked(length)?;
                if !(0.0..=100.0).contains(&confidence) || text.trim().is_empty() {
                    return None;
                }
                hidden = if space { rest.strip_prefix(' ')? } else { rest };
                layer.words.push(OcrWord {
                    rect,
                    text: text.into(),
                    line,
                    confidence,
                    corrected,
                });
            }
            _ => return None,
        }
    }
    if count == 0 || !hidden.is_empty() {
        return None;
    }
    let words = positioned(&page, &|turns| turned(to_page(source), size, turns));
    let alphabet = Alphabet::new(words.iter().flat_map(|(word, _)| super::symbols(word)));
    if alphabet.fonts.len() != fonts.len() {
        return None;
    }
    for (name, font) in fonts.iter().zip(&alphabet.fonts) {
        let known = source.resources().fonts.get::<Dict<'_>>(name.as_str())?;
        for (key, value) in [
            ("Type", "Font"),
            ("Subtype", "Type1"),
            ("BaseFont", "Courier"),
            ("Encoding", "WinAnsiEncoding"),
        ] {
            if known.get::<Name<'_>>(key)?.as_str() != value {
                return None;
            }
        }
        let map = known.get::<Stream<'_>>("ToUnicode")?;
        if map.decoded_data().ok()?.as_ref() != font.mapping(name).as_bytes() {
            return None;
        }
    }
    let expected = content(&page, &words, &alphabet, &fonts)?;
    (raw == expected).then_some(page.ocr)
}
