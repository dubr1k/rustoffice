//! Безвозвратное удаление всего, что лежит внутри областей страницы.

use std::collections::{BTreeMap, HashSet};

use hayro_interpret::hayro_syntax::object::Dict;
use hayro_interpret::hayro_syntax::page::Page as Source;
use hayro_interpret::kurbo::{Affine, Rect};

use super::buried::{inside_pattern, masks};
use super::loose::inverse;
use super::show::{self, Work, digits};
use super::trace::Trace;
use super::{Changed, Obstacle, Patches, cut, erase, finish, plan, reason, refused, shown_objects};
use crate::PdfError;
use crate::read::text::Letter;
use crate::syntax::{Entries, ObjectId, Update, elements, operators, string_bytes};

/// Область и цвет, которым она закрашивается.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Area {
    pub rect: Rect,
    pub color: [u8; 3],
}

/// Страница без содержимого областей.
pub(crate) struct Erased {
    pub changed: Changed,
    /// Изображения и рисунки, которые показывались раньше.
    pub before: HashSet<ObjectId>,
    /// Те, что показываются и теперь.
    pub after: HashSet<ObjectId>,
    /// Сколько каких букв остаётся.
    pub letters: BTreeMap<String, usize>,
    /// Однобайтовые коды, которые остались в невидимом тексте RustOffice.
    pub ocr: BTreeMap<String, BTreeMap<u8, char>>,
}

/// Задевает ли область букву. Край соседней строки не считается: рамка буквы
/// выше самой буквы.
fn hits(letter: &Letter, areas: &[Rect]) -> bool {
    let bounds = letter.bounds();
    let (dx, dy) = (bounds.width() * 0.15, bounds.height() * 0.25);
    let core = Rect::new(
        bounds.x0 + dx,
        bounds.y0 + dy,
        bounds.x1 - dx,
        bounds.y1 - dy,
    );
    areas.iter().any(|area| {
        core.x0 <= area.x1 && core.x1 >= area.x0 && core.y0 <= area.y1 && core.y1 >= area.y0
    })
}

pub(crate) fn redact(
    source: &Source<'_>,
    resources: Dict<'_>,
    areas: &[Area],
    page: usize,
    update: &mut Update,
) -> Result<Erased, PdfError> {
    let number = page + 1;
    let fail = |obstacle| refused(number.to_string(), obstacle);
    let trace = Trace::whole(source, resources);
    let rects: Vec<Rect> = areas.iter().map(|area| area.rect).collect();
    let mut patches = Patches::new();

    if trace.is_cut {
        return Err(fail(inside_pattern()));
    }
    if has_mute(&trace) {
        return Err(fail(reason(
            "на странице есть текст, который не удалось прочитать",
            "the page has text that could not be read",
        )));
    }
    let mut works: BTreeMap<(usize, usize), Work> = BTreeMap::new();
    let mut letters = BTreeMap::new();
    let mut ocr: BTreeMap<String, BTreeMap<u8, char>> = BTreeMap::new();
    for shown in &trace.letters {
        let keep = !hits(&shown.letter, &rects);
        let state = trace.state(shown);
        let font = state
            .font
            .as_ref()
            .map(|(name, _)| crate::syntax::plain_name(name));
        if let Some(name) = font.filter(|name| name.starts_with(b"RoOcr")) {
            let unclear = || {
                fail(reason(
                    "невозможно отделить шрифт распознавания от другого содержимого",
                    "cannot isolate the recognition font from other content",
                ))
            };
            if shown.layer != 0 || state.mode != 3 {
                return Err(unclear());
            }
            let name = String::from_utf8(name).map_err(|_| unclear())?;
            let codes = ocr.entry(name).or_default();
            if keep {
                let code = u8::try_from(shown.code).map_err(|_| unclear())?;
                let mut symbols = shown.letter.text.chars();
                let symbol = symbols.next().ok_or_else(unclear)?;
                if symbols.next().is_some()
                    || codes.insert(code, symbol).is_some_and(|s| s != symbol)
                {
                    return Err(unclear());
                }
            }
        }
        if keep {
            *letters.entry(shown.letter.text.clone()).or_insert(0) += 1;
            continue;
        }
        if !trace.is_text(shown.layer, shown.operator) {
            return Err(fail(inside_pattern()));
        }
        let work = works.entry((shown.layer, shown.operator)).or_default();
        work.gone.push(shown.item);
    }
    for ((layer, operator), work) in &works {
        let bytes = show::rewrite(&trace, (*layer, *operator), work).map_err(fail)?;
        let place = trace.layers[*layer].operators[*operator].range();
        let patch = patches.entry(*layer).or_default();
        patch.parts.push((place, bytes));
    }

    let mut taken = 0;
    for drawn in &trace.pictures {
        let bounds = drawn.place.transform_rect_bbox(drawn.shape);
        let hit = |area: &&Rect| {
            bounds.x0 < area.x1 && bounds.x1 > area.x0 && bounds.y0 < area.y1 && bounds.y1 > area.y0
        };
        let near: Vec<Rect> = rects.iter().filter(hit).copied().collect();
        if near.is_empty() {
            continue;
        }
        if !trace.is_picture(drawn.layer, drawn.operator) {
            return Err(fail(inside_pattern()));
        }
        let place = trace.layers[drawn.layer].operators[drawn.operator].range();
        let patch = patches.entry(drawn.layer).or_default();
        if near.iter().any(|area| plan::contains(area, &bounds)) {
            patch.parts.push((place, Vec::new()));
            continue;
        }
        let link = erase::image(&trace, drawn, &near, update)?.map_err(fail)?;
        let name = trace.free_name("RoIm", &mut taken);
        patch
            .parts
            .push((place, format!("/{name} Do").into_bytes()));
        patch.added.objects.push((name, link));
    }
    for (number, layer) in trace.layers.iter().enumerate() {
        masks(layer, &rects).map_err(fail)?;
        let parts = cut::paths(layer, &rects).map_err(fail)?;
        let patch = patches.entry(number).or_default();
        patch.parts.extend(parts);
        // Описания картинок и замены букв повторяют удалённое.
        for (at, operator) in layer.operators.iter().enumerate() {
            match operator.name(&layer.data) {
                b"BDC" => super::silence(layer, at, patch),
                b"DP" => patch.parts.push((operator.range(), Vec::new())),
                _ => {}
            }
        }
    }

    let mut before = HashSet::new();
    for layer in &trace.layers {
        let names = shown_objects(&layer.data, &layer.operators);
        before.extend(names.iter().filter_map(|name| layer.object(name)));
    }
    let mut own = |raw: &[u8], _: &mut Update| Ok(raw.to_vec());
    let is_whole = true;
    let (mut changed, after) = finish(&trace, patches, &mut taken, &mut own, update, is_whole)?;
    changed.content = covered(&trace, &changed.content, areas).map_err(fail)?;
    Ok(Erased {
        changed,
        before,
        after,
        letters,
        ocr,
    })
}

/// Буквы страницы, если ни одна из них не лежит в областях.
pub(crate) fn left(
    source: &Source<'_>,
    resources: Dict<'_>,
    areas: &[Area],
) -> Option<BTreeMap<String, usize>> {
    let trace = Trace::whole(source, resources);
    // Числа в файле округлены: буква на самом краю не должна спорить.
    let rects = areas.iter().map(|area| area.rect.inset(-0.05));
    let rects: Vec<Rect> = rects.filter(|rect| rect.area() > 0.0).collect();
    let mut letters = BTreeMap::new();
    for shown in &trace.letters {
        if hits(&shown.letter, &rects) {
            return None;
        }
        *letters.entry(shown.letter.text.clone()).or_insert(0) += 1;
    }
    Some(letters)
}

/// Есть ли на странице строка, буквы которой разборщик не сообщил. Где она
/// стоит и что в ней написано, неизвестно, поэтому удаление не гарантировано.
fn has_mute(trace: &Trace<'_>) -> bool {
    let known: HashSet<(usize, usize)> = trace
        .letters
        .iter()
        .map(|shown| (shown.layer, shown.operator))
        .collect();
    let has_text = |operand: &[u8]| match operand.first() {
        Some(b'[') => {
            let parts = elements(operand).unwrap_or_default();
            parts.iter().any(|part| !string_bytes(part).is_empty())
        }
        _ => !string_bytes(operand).is_empty(),
    };
    trace.layers.iter().enumerate().any(|(number, layer)| {
        let mut shown = layer.operators.iter().enumerate();
        shown.any(|(at, operator)| {
            let operands = operator.operands(&layer.data);
            trace.is_text(number, at)
                && !known.contains(&(number, at))
                && operands.last().is_some_and(|operand| has_text(operand))
        })
    })
}

/// Прежнее содержимое в скобках `q Q`. Лишние `Q` в нём сняли бы их раньше
/// времени, а программы такие `Q` пропускают.
fn enclosed(content: &[u8]) -> Vec<u8> {
    let mut output = b"q ".to_vec();
    let (mut depth, mut copied, mut is_text) = (0_usize, 0, false);
    for operator in operators(content) {
        match operator.name(content) {
            b"q" => depth += 1,
            b"Q" if depth == 0 => {
                output.extend_from_slice(&content[copied..operator.start]);
                copied = operator.end;
            }
            b"Q" => depth -= 1,
            b"BT" => is_text = true,
            b"ET" => is_text = false,
            _ => {}
        }
    }
    output.extend_from_slice(&content[copied..]);
    output.push(b'\n');
    if is_text {
        output.extend_from_slice(b"ET ");
    }
    output.extend(b"Q ".repeat(depth + 1));
    output
}

/// Закрашивает области поверх страницы.
fn covered(trace: &Trace<'_>, content: &[u8], areas: &[Area]) -> Result<Vec<u8>, Obstacle> {
    let mut output = enclosed(content);
    let back: Affine = inverse(trace.layers[0].start.place)?;
    for area in areas {
        let rect = back.transform_rect_bbox(area.rect);
        let [red, green, blue] = area.color.map(|part| digits(f64::from(part) / 255.0));
        let sides = [rect.x0, rect.y0, rect.width(), rect.height()].map(digits);
        let fill = format!("q {red} {green} {blue} rg {} re f Q\n", sides.join(" "));
        output.extend_from_slice(fill.as_bytes());
    }
    Ok(output)
}

/// Списки свойств меток без пояснений: в них бывает текст страницы.
pub(crate) fn plain_properties(resources: &Dict<'_>) -> Option<Entries> {
    let known = resources.get::<Dict<'_>>("Properties")?;
    let mut output = Entries::default();
    for name in known.keys() {
        let key = String::from_utf8_lossy(name.as_ref()).into_owned();
        let inner = known.get::<Dict<'_>>(name.as_ref());
        let is_layer = inner.is_some_and(|inner| inner.contains_key("OCGs"))
            || known
                .get::<Dict<'_>>(name.as_ref())
                .and_then(|inner| super::raw(&inner, "Type"))
                .is_some_and(|kind| kind.starts_with(b"/OC"));
        if let Some(value) = super::raw(&known, &key).filter(|_| is_layer) {
            output.set(&key, value);
        }
    }
    Some(output)
}
