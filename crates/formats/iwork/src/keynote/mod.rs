//! Презентация Keynote.

mod shapes;
mod store;
mod table;
mod transition;
mod words;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use ro_i18n::Phrase;
use ro_slides::shapes::{Backdrop, Fill};
use ro_slides::{HolderKey, Layout, LayoutId, Link, Presentation, ShapeId, Slide, SlideId};

use crate::IworkError;
use crate::draw::{self, Kind, Scene};
use crate::file::{File, Message};
use crate::ids;
use crate::lost::Loss;
use crate::paint::{self, Keeper, emu};
use crate::style::Style;
use crate::text::Texts;
use shapes::{Canvas, holder};
use store::Store;
pub use table::{MAX_COLUMNS, MAX_ROWS};

/// Номера слайдов в PPTX начинаются с 256.
const FIRST: u32 = 256;
const MAX_SLIDES: usize = 10_000;
/// Глубже слайды не вкладывают.
const MAX_DEPTH: usize = 64;
/// Свойства слайда в его стиле.
const PROPERTIES: u64 = 11;

struct Reader<'a, 't> {
    file: &'a File,
    texts: &'t mut Texts<'a>,
    store: Store<'a>,
    /// Макеты по номерам шаблонов.
    layouts: Vec<Layout>,
    known: HashMap<u64, LayoutId>,
    /// Номер следующего примечания.
    remarks: u32,
    places: Places,
}

/// Переход по ссылке. Чужие файлы и программы не переносятся.
fn link(own: &str, keeper: &mut dyn Keeper) -> Option<Link> {
    let target = words::target(own);
    if target.is_none() {
        keeper.lose(Loss::Links);
    }
    target
}

/// Узлы слайдов по порядку показа.
fn nodes(file: &File, tree: Message) -> Result<Vec<u64>, IworkError> {
    let mut output = Vec::new();
    let mut seen = HashSet::new();
    for id in tree.references(2) {
        if output.len() >= MAX_SLIDES || !seen.insert(id) {
            return Err(IworkError::Damaged);
        }
        output.push(id);
    }
    if output.is_empty()
        && let Some(root) = tree.reference(1)
    {
        descend(file, root, 0, &mut seen, &mut output)?;
    }
    Ok(output)
}

fn descend(
    file: &File,
    id: u64,
    depth: usize,
    seen: &mut HashSet<u64>,
    output: &mut Vec<u64>,
) -> Result<(), IworkError> {
    // Один узел нельзя править как два независимых слайда. Циклы из узлов
    // без слайдов тоже ограничиваем, даже когда список показа ещё пуст.
    if depth > MAX_DEPTH || seen.len() > MAX_SLIDES || !seen.insert(id) {
        return Err(IworkError::Damaged);
    }
    let own = file
        .get(Some(id), &[ids::SLIDE_NODE])
        .ok_or(IworkError::Damaged)?;
    if own.reference(2).is_some() {
        if output.len() >= MAX_SLIDES {
            return Err(IworkError::Damaged);
        }
        output.push(id);
    }
    for child in own.references(1) {
        descend(file, child, depth + 1, seen, output)?;
    }
    Ok(())
}

/// Что в файле стоит за фигурой.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Holder {
    Story { storage: u64, shape: u64 },
    Table(u64),
}

/// Где лежит содержимое слайдов. Слайды — по порядку с нуля.
#[derive(Debug, Default)]
pub struct Places {
    pub shapes: HashMap<(usize, ShapeId), Holder>,
    pub notes: Vec<Option<u64>>,
    /// Записи слайдов в порядке показа.
    pub nodes: Vec<u64>,
}

/// Презентация, замечания и места её текста в файле.
pub type Read = (Presentation, Vec<Phrase>, Places);

pub fn read(file: &File) -> Result<Read, IworkError> {
    let root = file.get(Some(1), &[ids::DOCUMENT]);
    let show = root.and_then(|own| file.get(own.reference(2), &[ids::SHOW]));
    let show = show.ok_or(IworkError::Damaged)?;
    let mut texts = Texts::new(file);
    let mut reader = Reader {
        file,
        texts: &mut texts,
        store: Store::new(file),
        layouts: Vec::new(),
        known: HashMap::new(),
        remarks: 1,
        places: Places::default(),
    };
    let mut deck = Presentation::default();
    if let Some((width, height)) = show.message(4).and_then(draw::point) {
        deck.width = emu(width).clamp(914_400, 51_206_400);
        deck.height = emu(height).clamp(914_400, 51_206_400);
    }
    deck.show_options.loops = show.flag(8).unwrap_or(false);
    for id in nodes(file, show.message(3).unwrap_or_default())? {
        let number = deck.slides.len() as u32;
        let node = file.get(Some(id), &[ids::SLIDE_NODE]).unwrap_or_default();
        reader.places.nodes.push(id);
        reader.places.notes.push(None);
        let slide = file.get(node.reference(2), &ids::SLIDES);
        let mut output = match slide {
            Some(own) => reader.slide(own, number + 1),
            None => {
                // Слайд остаётся пустым, чтобы номера не сбились.
                reader.store.lose(Loss::Damaged);
                Slide::default()
            }
        };
        output.id = SlideId(FIRST + number);
        output.hidden = node.flag(4).unwrap_or(false);
        deck.slides.push(output);
    }
    if deck.slides.is_empty() {
        return Err(IworkError::Damaged);
    }
    if file.has_damage {
        reader.store.lose(Loss::Damaged);
    }
    if !reader.layouts.is_empty() {
        deck.layouts = Arc::new(reader.layouts);
    }
    deck.media = reader.store.media;
    Ok((deck, reader.store.lost.phrases(), reader.places))
}

impl<'a> Reader<'a, '_> {
    fn slide(&mut self, own: Message<'a>, number: u32) -> Slide {
        let template = own.reference(17);
        let layout = template.map(|id| self.layout(id)).unwrap_or_default();
        let mut slide = self.page(own, number, true);
        slide.layout = layout;
        slide.shows_master = true;
        // Общий с шаблоном фон остаётся у шаблона.
        let below = self.layouts.get(layout.0 as usize);
        if below.is_some_and(|below| below.background == slide.background) {
            slide.background = None;
        }
        if own.references(2).next().is_some() {
            self.store.lose(Loss::Animation);
        }
        let change = own.path(&[4, 2]);
        slide.transition = change.and_then(|own| transition::read(own, &mut self.store));
        if let Some(note) = self.file.get(own.reference(27), &[ids::NOTE]) {
            slide.notes = words::notes(&self.texts.read(note.reference(1)));
            if let Some(own) = self.places.notes.last_mut() {
                *own = note.reference(1);
            }
        }
        slide
    }

    /// Макет из шаблона слайда. Каждый шаблон переводится один раз.
    fn layout(&mut self, id: u64) -> LayoutId {
        if let Some(own) = self.known.get(&id) {
            return *own;
        }
        let number = LayoutId(self.layouts.len() as u32);
        let Some(own) = self.file.get(Some(id), &ids::SLIDES) else {
            return LayoutId::default();
        };
        self.known.insert(id, number);
        let mut page = self.page(own, 1, false);
        page.id = SlideId::of_layout(number);
        page.layout = number;
        page.shows_master = true;
        let has = |family: &str| {
            let mut keys = page.shapes.iter().filter_map(|own| own.holder.as_ref());
            keys.any(|key: &HolderKey| key.family() == family)
        };
        let kind = match (has("title"), has("body")) {
            (true, true) => "obj",
            (true, false) => "titleOnly",
            _ => "blank",
        };
        let name = own.text(10).filter(|own| !own.trim().is_empty());
        let mut layout = Layout {
            name: name.unwrap_or_else(|| format!("Layout {}", number.0 + 1)),
            kind: kind.to_owned(),
            page,
            ..Layout::default()
        };
        layout.settle();
        self.layouts.push(layout);
        number
    }

    /// Фигуры, фон и примечания страницы.
    fn page(&mut self, own: Message<'a>, number: u32, is_slide: bool) -> Slide {
        let style = Style::read(self.file, own.reference(1), ids::SLIDE_STYLE, &[1]);
        let is_shown = |field: u64| {
            let own = style.find(PROPERTIES, |own| own.flag(field));
            own.unwrap_or(true)
        };
        // Заполнители: поле слайда и включатель в стиле.
        let holders = [(5, 4), (6, 5), (30, 7), (20, 6)];
        let hidden: Vec<u64> = holders
            .iter()
            .filter(|(_, shown)| !is_shown(*shown))
            .filter_map(|(field, _)| own.reference(*field))
            .collect();
        let mut order: Vec<u64> = own.references(42).collect();
        if order.is_empty() {
            let known = holders
                .iter()
                .filter_map(|(field, _)| own.reference(*field));
            order = known.collect();
            for id in own.references(7) {
                if !order.contains(&id) {
                    order.push(id);
                }
            }
        }
        let mut canvas = Canvas::new(number);
        canvas.is_slide = is_slide;
        let mut taken: Vec<HolderKey> = Vec::new();
        for id in order {
            if hidden.contains(&id) {
                continue;
            }
            let object = self.file.object(id);
            let place = object.filter(|own| matches!(own.kind, ids::PLACEHOLDER | 12));
            let role = place.map(|own| own.message.number(2).unwrap_or(0));
            let mut scene = Scene {
                file: self.file,
                texts: self.texts,
                keeper: &mut self.store,
            };
            let Some(item) = scene.item(id) else {
                continue;
            };
            let key = role.and_then(holder).filter(|key| !taken.contains(key));
            // Пустое место под объект в показе не видно.
            if role.is_some() && key.is_none() && self.is_blank(&item.kind) {
                continue;
            }
            taken.extend(key.clone());
            self.put(&mut canvas, &item, key);
        }
        let fill = style.find(PROPERTIES, |own| own.message(1));
        let fill = fill.map(|own| paint::fill(own, 1.0, &mut self.store));
        Slide {
            shapes: canvas.shapes,
            comments: canvas.comments,
            effects: canvas.effects,
            background: fill
                .filter(|own| *own != Fill::None)
                .map(|fill| Backdrop { fill }),
            ..Slide::default()
        }
    }

    fn is_blank(&mut self, kind: &Kind) -> bool {
        let Kind::Figure(own) = kind else {
            return false;
        };
        let lines = own
            .body
            .as_ref()
            .map(|own| self.texts.read(Some(own.storage)));
        lines.is_none_or(|own| own.iter().all(|own| own.runs.is_empty()))
    }
}
