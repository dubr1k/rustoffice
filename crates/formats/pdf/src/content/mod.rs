//! Правка текста и изображений в самом содержимом страницы.
//!
//! Меняются только те операторы, которые нарисовали правленую строку или
//! изображение. Остальные байты потока переносятся без изменений.

mod alphabet;
mod buried;
mod cut;
mod erase;
mod loose;
mod picture;
mod plan;
mod redact;
mod show;
mod spare;
mod state;
mod trace;

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::ops::Range;

use hayro_interpret::hayro_syntax::object::Dict;
use hayro_interpret::hayro_syntax::page::Page as Source;
use ro_i18n::{Language, Localize, Phrase, tr};
use ro_pdf::Page;

use crate::PdfError;
use crate::syntax::{Entries, ObjectId, Operator, Update, name, operators, plain_name};

use alphabet::Alphabets;
pub(crate) use redact::{Area, left, plain_properties, redact};
use show::Work;
pub(crate) use spare::Spare;
use state::State;
use trace::{Shown, Trace};

/// Почему содержимое страницы не меняется.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Obstacle {
    Reason(Phrase),
    /// Такой буквы нет ни в шрифтах страницы, ни во встроенном.
    Symbol(char),
}

impl Localize for Obstacle {
    fn localize(&self, language: Language) -> String {
        match self {
            Self::Reason(reason) => reason.localize(language),
            Self::Symbol(symbol) => tr!(
                language,
                "нет шрифта с символом «{symbol}»",
                "there is no font with the “{symbol}” character"
            ),
        }
    }
}

fn reason(russian: &'static str, english: &'static str) -> Obstacle {
    Obstacle::Reason(Phrase::new(russian, english))
}

/// Новое содержимое страницы и то, что нужно добавить в её ресурсы.
pub(crate) struct Changed {
    pub content: Vec<u8>,
    pub added: Added,
}

/// Имена без косой черты и ссылки на объекты.
#[derive(Default, Clone)]
pub(crate) struct Added {
    fonts: Vec<(String, String)>,
    objects: Vec<(String, String)>,
    /// Рисунки, которые поток больше не показывает.
    dropped: Vec<String>,
}

impl Added {
    /// Вписывает новые имена в словарь ресурсов. Шрифты и рисунки в нём уже
    /// записаны на месте, без ссылок.
    pub fn write(&self, resources: &mut Entries) -> Option<()> {
        if let Some(known) = resources
            .get("XObject")
            .filter(|_| !self.dropped.is_empty())
        {
            let mut known = Entries::parse(known)?;
            self.dropped.iter().for_each(|name| known.remove(name));
            resources.set("XObject", known.to_bytes());
        }
        for (key, list) in [("Font", &self.fonts), ("XObject", &self.objects)] {
            if list.is_empty() {
                continue;
            }
            let mut known = match resources.get(key) {
                Some(known) => Entries::parse(known)?,
                None => Entries::default(),
            };
            for (name, link) in list {
                known.set(name, link.as_str());
            }
            resources.set(key, known.to_bytes());
        }
        Some(())
    }
}

/// Словарь ресурсов, в котором шрифты и рисунки записаны на месте.
pub(crate) fn unfolded(resources: &Dict<'_>) -> Option<Entries> {
    let parse = |dict: &Dict<'_>| match dict.data() {
        [] => Some(Entries::default()),
        data => Entries::parse(data),
    };
    let mut output = parse(resources)?;
    for key in ["Font", "XObject"] {
        if let Some(inner) = resources.get::<Dict<'_>>(key) {
            output.set(key, parse(&inner)?.to_bytes());
        }
    }
    Some(output)
}

/// Место в потоке и новая запись.
type Part = (Range<usize>, Vec<u8>);
/// Правки по номеру потока.
type Patches = BTreeMap<usize, Patch>;

/// Значение ключа так, как оно записано в файле.
pub(crate) fn raw(dict: &Dict<'_>, key: &str) -> Option<Vec<u8>> {
    Entries::parse(dict.data())?.get(key).map(<[u8]>::to_vec)
}

/// Правка одного потока.
#[derive(Default)]
struct Patch {
    parts: Vec<Part>,
    added: Added,
}

impl Patch {
    fn apply(mut self, data: &[u8]) -> Vec<u8> {
        // Вставка в начале оператора идёт раньше его замены.
        self.parts
            .sort_by_key(|(range, _)| (range.start, range.end));
        let mut output = Vec::with_capacity(data.len() + 256);
        let mut at = 0;
        for (range, bytes) in &self.parts {
            output.extend_from_slice(&data[at..range.start.max(at)]);
            output.push(b' ');
            output.extend_from_slice(bytes);
            output.push(b' ');
            at = range.end.max(at);
        }
        output.extend_from_slice(&data[at..]);
        output
    }
}

impl<'a> Trace<'a> {
    fn state(&self, shown: &Shown) -> &State {
        &self.layers[shown.layer].states[&shown.operator]
    }

    /// Коды, которыми страница уже пользуется в этом шрифте.
    fn codes(&self, layer: usize, font: &[u8]) -> std::collections::HashSet<u32> {
        let letters = self.letters.iter().filter(|shown| shown.layer == layer);
        let own = letters.filter(|shown| {
            let known = self.state(shown).font.as_ref();
            known.is_some_and(|known| known.0 == font)
        });
        own.map(|shown| shown.code).collect()
    }

    /// Рисунки потока, которых нет в его новом содержимом. Иначе удалённое
    /// изображение осталось бы в файле.
    /// `is_whole` убирает и то, что поток не показывал никогда.
    fn dropped(&self, layer: usize, content: &[u8], is_whole: bool) -> Vec<String> {
        let own = &self.layers[layer];
        let others = self.layers.iter().enumerate().filter(|(number, other)| {
            // Рисунок без своих ресурсов пользуется ресурсами страницы.
            let form = other.form.as_ref();
            *number != layer && form.is_some_and(|form| !form.0.dict().contains_key("Resources"))
        });
        let mut used = shown_objects(content, &operators(content));
        used.extend(others.flat_map(|(_, other)| shown_objects(&other.data, &other.operators)));
        let before = match is_whole {
            true => {
                let names = own.resources.x_objects.keys();
                names.map(|name| name.as_ref().to_vec()).collect()
            }
            false => shown_objects(&own.data, &own.operators),
        };
        let gone = before.into_iter().filter(|name| !used.contains(name));
        gone.filter_map(|name| String::from_utf8(name).ok())
            .collect()
    }

    /// Имя, которого нет в ресурсах ни одного потока страницы.
    fn free_name(&self, prefix: &str, taken: &mut usize) -> String {
        loop {
            *taken += 1;
            let name = format!("{prefix}{taken}");
            let is_known = self.layers.iter().any(|layer| {
                let own = &layer.resources;
                own.fonts.contains_key(&name) || own.x_objects.contains_key(&name)
            });
            if !is_known {
                return name;
            }
        }
    }
}

/// Переводит значение исходного файла в записываемый.
pub(crate) type Adopt<'f> = dyn FnMut(&[u8], &mut Update) -> Result<Vec<u8>, PdfError> + 'f;

/// Имена, которые показывает оператор `Do`.
fn shown_objects(data: &[u8], operators: &[Operator]) -> BTreeSet<Vec<u8>> {
    let shown = operators.iter().filter(|one| one.name(data) == b"Do");
    let names = shown.filter_map(|one| Some(plain_name(one.operands(data).first()?)));
    names.collect()
}

fn refused(what: String, obstacle: Obstacle) -> PdfError {
    PdfError::Content { what, obstacle }
}

/// Тот же прямоугольник с точностью до округления.
fn is_near(a: &ro_pdf::Rect, b: &ro_pdf::Rect) -> bool {
    let sides = |rect: &ro_pdf::Rect| [rect.x, rect.y, rect.width, rect.height];
    let pairs = sides(a).into_iter().zip(sides(b));
    pairs.into_iter().all(|(a, b)| (a - b).abs() < 0.05)
}

/// Начало строки: по нему понятно, о какой речь.
fn title(text: &str) -> String {
    const LENGTH: usize = 40;
    let mut output: String = text.chars().take(LENGTH).collect();
    if text.chars().nth(LENGTH).is_some() {
        output.push('…');
    }
    output
}

/// Записывает правки страницы в её содержимое.
pub(crate) fn rewrite(
    source: &Source<'_>,
    resources: Dict<'_>,
    page: &Page,
    adopt: &mut Adopt<'_>,
    update: &mut Update,
) -> Result<Changed, PdfError> {
    let trace = Trace::new(source, resources);
    let mut taken = 0;
    let mut spare = Spare::new(&trace.free_name("RoF", &mut taken));
    let mut alphabets = Alphabets::default();
    let mut works: BTreeMap<(usize, usize), Work> = BTreeMap::new();
    let mut patches = Patches::new();
    let mut with_spare: BTreeSet<usize> = BTreeSet::new();

    for (index, edit) in &page.line_edits {
        let fail = |obstacle| refused(title(&edit.origin.text), obstacle);
        let is_same = trace.lines.len() == trace.parts.len()
            && trace.lines.get(*index).is_some_and(|line| {
                line.text == edit.origin.text && is_near(&line.rect, &edit.origin.rect)
            });
        if !is_same {
            return Err(fail(reason(
                "место строки в файле не определяется",
                "the place of the line in the file is not determined",
            )));
        }
        let plan = plan::plan(&trace, &mut alphabets, &mut spare, *index, edit).map_err(fail)?;
        for letter in &plan.letters {
            let shown = &trace.letters[*letter];
            let work = works.entry((shown.layer, shown.operator)).or_default();
            work.gone.push(shown.item);
        }
        let mut loose: BTreeMap<usize, Vec<plan::Piece>> = BTreeMap::new();
        for piece in plan.pieces {
            let shown = &trace.letters[piece.host];
            let fresh = piece.fresh.as_ref();
            if fresh.is_some_and(|fresh| fresh.font == spare.font()) {
                with_spare.insert(shown.layer);
            }
            if plan.is_loose {
                loose.entry(shown.layer).or_default().push(piece);
                continue;
            }
            let work = works.entry((shown.layer, shown.operator)).or_default();
            match piece.fresh {
                Some(_) => work.fresh.push((shown.item, piece)),
                None => drop(work.kept.insert(shown.item, piece)),
            }
        }
        for (layer, pieces) in loose {
            let part = loose::line(&trace, layer, &pieces).map_err(fail)?;
            patches.entry(layer).or_default().parts.push(part);
        }
    }
    for ((layer, operator), work) in &works {
        let at = (*layer, *operator);
        let bytes = show::rewrite(&trace, at, work).map_err(|obstacle| {
            let letters = trace.letters_of(*layer, *operator);
            let text: String = letters.iter().map(|one| one.letter.text.as_str()).collect();
            refused(title(text.trim()), obstacle)
        })?;
        let own = &trace.layers[*layer];
        let patch = patches.entry(*layer).or_default();
        patch.parts.push((own.operators[*operator].range(), bytes));
        hush(own, *operator, patch);
    }
    for (index, edit) in &page.image_edits {
        picture::change(&trace, *index, edit, &mut taken, &mut patches, update)?;
    }
    if spare.is_used() && !with_spare.is_empty() {
        let link = spare.write(update)?;
        let name = String::from_utf8_lossy(&spare.font()[1..]).into_owned();
        for layer in with_spare {
            let patch = patches.entry(layer).or_default();
            patch.added.fonts.push((name.clone(), link.clone()));
        }
    }

    let (changed, _) = finish(&trace, patches, &mut taken, adopt, update, false)?;
    Ok(changed)
}

/// Записывает изменённые рисунки и собирает содержимое страницы. Вместе с ним
/// возвращает объекты, которые страница показывает после правки.
fn finish(
    trace: &Trace<'_>,
    mut patches: Patches,
    taken: &mut usize,
    adopt: &mut Adopt<'_>,
    update: &mut Update,
    is_whole: bool,
) -> Result<(Changed, HashSet<ObjectId>), PdfError> {
    patches.retain(|_, patch| !patch.parts.is_empty() || !patch.added.fonts.is_empty());
    let mut after = HashSet::new();
    let mut keep = |layer: &trace::Layer<'_>, content: &[u8]| {
        let names = shown_objects(content, &operators(content));
        after.extend(names.iter().filter_map(|name| layer.object(name)));
    };
    // Вложенный рисунок может стоять и на других страницах, поэтому правка
    // достаётся его копии, а страница показывает уже её.
    for number in (1..trace.layers.len()).rev() {
        let layer = &trace.layers[number];
        let Some(patch) = patches.remove(&number) else {
            keep(layer, &layer.data);
            continue;
        };
        let Some((stream, parent, operator)) = &layer.form else {
            continue;
        };
        let damaged = || PdfError::malformed("form content");
        let mut entries = Entries::parse(stream.dict().data()).ok_or_else(damaged)?;
        for key in ["Filter", "DecodeParms", "Length", "Resources"] {
            entries.remove(key);
        }
        if is_whole {
            // Данные других программ хранят прежний вид рисунка.
            for key in ["PieceInfo", "Metadata", "StructParent", "StructParents"] {
                entries.remove(key);
            }
        }
        let own = unfolded(&layer.known).ok_or_else(damaged)?;
        let mut own = parsed(&adopt(&own.to_bytes(), update)?)?;
        let mut entries = parsed(&adopt(&entries.to_bytes(), update)?)?;
        let mut added = patch.added.clone();
        let content = patch.apply(&layer.data);
        added.dropped = trace.dropped(number, &content, is_whole);
        keep(layer, &content);
        added.write(&mut own).ok_or_else(damaged)?;
        if is_whole && let Some(plain) = plain_properties(&layer.known) {
            own.set("Properties", plain.to_bytes());
        }
        entries.set("Resources", own.to_bytes());
        let link = update.add_stream(entries, &content);
        let title = trace.free_name("RoFm", taken);
        let show = format!("{} Do", name(title.as_bytes()));
        let outer = patches.entry(*parent).or_default();
        let place = trace.layers[*parent].operators[*operator];
        outer.parts.push((place.range(), show.into_bytes()));
        outer.added.objects.push((title, link));
    }
    let patch = patches.remove(&0).unwrap_or_default();
    let mut added = patch.added.clone();
    let content = patch.apply(&trace.layers[0].data);
    added.dropped = trace.dropped(0, &content, is_whole);
    keep(&trace.layers[0], &content);
    Ok((Changed { content, added }, after))
}

fn parsed(data: &[u8]) -> Result<Entries, PdfError> {
    Entries::parse(data).ok_or_else(|| PdfError::malformed("resources"))
}

/// Убирает из меток вокруг оператора прежний текст: программы чтения вслух
/// произнесли бы его вместо нового.
fn hush(layer: &trace::Layer<'_>, operator: usize, patch: &mut Patch) {
    for mark in layer.marks.get(&operator).into_iter().flatten() {
        silence(layer, *mark, patch);
    }
}

fn silence(layer: &trace::Layer<'_>, mark: usize, patch: &mut Patch) {
    const TEXTS: [&str; 3] = ["ActualText", "Alt", "E"];
    let place = layer.operators[mark];
    let operands = place.operands(&layer.data);
    let [tag, list] = operands[..] else { return };
    let Some(mut entries) = Entries::parse(list) else {
        return;
    };
    let is_known = patch.parts.iter().any(|(range, _)| *range == place.range());
    let has_text = TEXTS.iter().any(|key| entries.get(key).is_some());
    if is_known || !has_text {
        return;
    }
    TEXTS.iter().for_each(|key| entries.remove(key));
    let bytes = [tag, b" ", entries.to_bytes().as_slice(), b" BDC"].concat();
    patch.parts.push((place.range(), bytes));
}
