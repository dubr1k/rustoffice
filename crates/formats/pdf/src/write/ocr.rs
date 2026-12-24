//! Невидимый текст поверх распознанной области.
//!
//! PDFKit не извлекает текст из использовавшихся здесь шрифтов Type 3.
//! Невидимость задаём режимом текста, а символы — картой ToUnicode.

mod encoding;
mod index;
mod resources;
pub(super) use resources::{clean, refresh};

use hayro_interpret::hayro_syntax::page::Page as Source;
pub(crate) use index::restore;

use std::collections::BTreeMap;

use hayro_interpret::hayro_syntax::object::Dict;
use hayro_interpret::kurbo::{Affine, Vec2};
use ro_pdf::{OcrLayer, OcrWord, Page};

use super::{list, set_list};
use crate::syntax::{Entries, Update, elements};

use encoding::{Alphabet, Code, Font};

/// Ширина знака Courier и доля высоты строки под базовой линией, в тысячных кегля.
const WIDTH: f64 = 600.0;
const DESCENT: f64 = 200.0;

/// Записывает содержимое и шрифты прямо в словарь страницы: дальше к ним
/// добавляется слой.
pub(super) fn unfold(raw: &Dict<'_>, entries: &mut Entries) -> Option<()> {
    let contents = list(raw, "Contents");
    if !contents.is_empty() {
        set_list(entries, "Contents", &contents);
    }
    let resources = resources(raw);
    let fonts = resources.get::<Dict<'_>>("Font").unwrap_or_default();
    let mut all = parse(resources.data())?;
    all.set("Font", parse(fonts.data())?.to_bytes());
    entries.set("Resources", all.to_bytes());
    Some(())
}

/// Ресурсы страницы. Они могли быть унаследованы от узла дерева страниц.
pub(super) fn resources<'a>(raw: &Dict<'a>) -> Dict<'a> {
    let own = raw.get::<Dict<'a>>("Resources");
    own.or_else(|| inherited(raw)).unwrap_or_default()
}

fn parse(data: &[u8]) -> Option<Entries> {
    match data {
        [] => Some(Entries::default()),
        data => Entries::parse(data),
    }
}

/// Добавляет слои к содержимому страницы. `None` означает, что структуру
/// страницы изменить нельзя. `to_page` переводит координаты файла в координаты
/// страницы, повёрнутой на указанное число четвертей.
pub(super) fn write(
    page: &Page,
    to_page: &dyn Fn(u8) -> Affine,
    entries: &mut Entries,
    update: &mut Update,
) -> Option<()> {
    let words = positioned(page, to_page);
    let alphabet = Alphabet::new(words.iter().flat_map(|(word, _)| symbols(word)));
    if alphabet.codes.is_empty() {
        return Some(());
    }
    let names = add_fonts(entries, &alphabet.fonts, update)?;

    let content = content(page, &words, &alphabet, &names)?;

    // Прежнее содержимое могло оставить изменённое состояние графики.
    let open = update.add_stream(Entries::default(), b"q\n");
    let mut info = Entries::default();
    info.set(index::VERSION, "1");
    let close = update.add_stream(info, content.as_bytes());
    let mut parts = vec![open.into_bytes()];
    if let Some(known) = entries.get("Contents") {
        parts.extend(elements(known).unwrap_or_else(|| vec![known.to_vec()]));
    }
    parts.push(close.into_bytes());
    set_list(entries, "Contents", &parts);
    Some(())
}

fn positioned(page: &Page, to_page: &dyn Fn(u8) -> Affine) -> Vec<(OcrWord, Affine)> {
    let mut words: Vec<(OcrWord, Affine)> = Vec::new();
    for layer in &page.ocr {
        // Строки выравниваются в том положении, в каком их распознали.
        let quarters = (layer.turns % 4 + 4 - page.turns % 4) % 4;
        let layer = layer.turned(quarters, (page.width, page.height));
        let back = to_page(layer.turns).inverse();
        words.extend(aligned(&layer).into_iter().map(|word| (word, back)));
    }
    words
}

fn content(
    page: &Page,
    words: &[(OcrWord, Affine)],
    alphabet: &Alphabet,
    names: &[String],
) -> Option<String> {
    let mut content = index::header(page, names)?;
    content.push_str("q BT 3 Tr 0 Tc 0 Tw 0 Ts\n");
    for (word, back) in words {
        content.push_str(&place(word, *back, &alphabet.codes, names));
    }
    content.push_str("ET Q\n");
    Some(content)
}

/// Убираем только проверенную пару потоков этой страницы. Общие объекты
/// остаются у других страниц, которые на них ссылаются.
pub(super) fn detach(source: &Source<'_>, entries: &mut Entries) -> Option<()> {
    let parts = list(source.raw(), "Contents");
    let [_, middle @ .., _] = parts.as_slice() else {
        return None;
    };
    set_list(entries, "Contents", middle);
    Some(())
}

/// Правка видимого содержимого объединяет потоки. Оставляем пару q/Q вокруг
/// исходной графики, убираем только прежний невидимый текст.
pub(super) fn detach_merged(source: &Source<'_>, bytes: &mut Vec<u8>) -> Option<()> {
    let tail = index::tail(source)?;
    let prefix = bytes.trim_ascii_end().strip_suffix(tail.trim_ascii_end())?;
    bytes.truncate(prefix.len());
    bytes.extend_from_slice(b"\nQ\n");
    Some(())
}

/// Слова слоя, готовые к записи. У слов одной строки общая высота, а между
/// ними стоят пробелы: иначе поиск фразы «Итого: 50» ничего не находит.
fn aligned(layer: &OcrLayer) -> Vec<OcrWord> {
    let mut output = Vec::new();
    for line in layer.words.chunk_by(|a, b| a.line == b.line) {
        let edge = |bottom: bool| {
            let sides = line.iter().map(|word| match bottom {
                true => word.rect.bottom(),
                false => -word.rect.y,
            });
            sides.fold(f32::MIN, f32::max)
        };
        let (top, height) = (-edge(false), edge(true) + edge(false));
        let tallest = line.iter().map(|word| word.rect.height);
        // У сильно наклонённой строки общая высота накрыла бы соседние.
        let is_level = height <= tallest.fold(0.0, f32::max) * 1.6;
        let mut words: Vec<OcrWord> = line.to_vec();
        for word in words.iter_mut().filter(|_| is_level) {
            (word.rect.y, word.rect.height) = (top, height);
        }
        for index in 0..words.len() {
            let next = words.get(index + 1).map(|next| next.rect.x);
            let word = &mut words[index];
            let Some(next) = next.filter(|next| *next > word.rect.x) else {
                output.push(word.clone());
                continue;
            };
            // Tesseract иногда захватывает начало следующего слова.
            let narrow = word.rect.height * 0.2;
            let end = word.rect.right().min(next - narrow);
            word.rect.width = (end - word.rect.x).max(narrow);
            output.push(word.clone());
            let mut space = word.clone();
            space.text = " ".to_owned();
            space.rect.x = word.rect.right();
            space.rect.width = (next - space.rect.x).max(narrow);
            output.push(space);
        }
    }
    output
}

fn symbols(word: &OcrWord) -> impl Iterator<Item = char> + '_ {
    word.text.chars().filter(|symbol| !symbol.is_control())
}

/// Операторы одного слова. Ширина подгоняется под область на изображении.
fn place(word: &OcrWord, back: Affine, codes: &BTreeMap<char, Code>, names: &[String]) -> String {
    let count = symbols(word).count();
    let rect = word.rect;
    if count == 0 || rect.width <= 0.0 || rect.height <= 0.0 {
        return String::new();
    }
    let size = f64::from(rect.height);
    let natural = count as f64 * size * WIDTH / 1000.0;
    let stretch = f64::from(rect.width) / natural * 100.0;
    let base = f64::from(rect.bottom()) - size * DESCENT / 1000.0;
    // Ось Y страницы направлена вниз, текста — вверх.
    let matrix = back
        * Affine::translate(Vec2::new(f64::from(rect.x), base))
        * Affine::scale_non_uniform(1.0, -1.0);
    // Одинаковое положение после поворота может дать 0.0 или -0.0.
    let [a, b, c, d, e, f] = matrix.as_coeffs().map(|x| if x == 0.0 { 0.0 } else { x });
    let mut output = format!("{stretch:.4} Tz {a:.6} {b:.6} {c:.6} {d:.6} {e:.3} {f:.3} Tm\n");
    let indices: Vec<Code> = symbols(word)
        .filter_map(|symbol| codes.get(&symbol).copied())
        .collect();
    for group in indices.chunk_by(|a, b| a.font == b.font) {
        let text: String = group
            .iter()
            .map(|code| format!("{:02X}", code.byte))
            .collect();
        let name = &names[group[0].font];
        output.push_str(&format!("/{name} {size:.3} Tf <{text}> Tj\n"));
    }
    output
}

/// Создаёт шрифты и вписывает их в ресурсы страницы под свободными именами.
fn add_fonts(entries: &mut Entries, alphabet: &[Font], update: &mut Update) -> Option<Vec<String>> {
    let mut all = parse(entries.get("Resources").unwrap_or_default())?;
    let mut known = parse(all.get("Font").unwrap_or_default())?;
    let mut names = Vec::new();
    let mut candidates = (1..).map(|at| format!("RoOcr{at}"));
    for font in alphabet {
        let name = candidates.find(|name| known.get(name).is_none())?;
        known.set(&name, font.write(&name, update));
        names.push(name);
    }
    all.set("Font", known.to_bytes());
    entries.set("Resources", all.to_bytes());
    Some(names)
}

fn inherited<'a>(page: &Dict<'a>) -> Option<Dict<'a>> {
    const MAX_LEVELS: usize = 64;
    let mut node = page.get::<Dict<'a>>("Parent");
    for _ in 0..MAX_LEVELS {
        let current = node?;
        if let Some(found) = current.get::<Dict<'a>>("Resources") {
            return Some(found);
        }
        node = current.get::<Dict<'a>>("Parent");
    }
    None
}
