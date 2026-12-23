//! Образцы: каждый становится макетом вместе со своими цветами.
//!
//! Слайд с собственной схемой цветов получает отдельный макет: иначе
//! заполнители показали бы цвета образца.

use std::cell::Cell;
use std::collections::HashMap;
use std::sync::Arc;

use ro_odraw::{Properties, Record, shapes};
use ro_shapes::Backdrop;
use ro_slides::{HolderKey, Layout, LayoutId, Shape, Slide, SlideId};

use super::footers::Footer;
use super::levels::{self, Scheme, Step, Styles};
use super::outline::Entry;
use super::passage::OTHER;
use super::shapes::Canvas;
use super::{Reader, holders, named, paint};
use crate::ids;
use crate::lost::Loss;

/// Имя шаблона и имя слайда.
const TEMPLATE_NAME: u16 = 2;
const SLIDE_NAME: u16 = 3;

/// Макет и всё, что по нему наследуют слайды.
pub(super) struct Sheet<'a> {
    pub master: u32,
    pub scheme: Scheme,
    /// Оформление текста по видам.
    styles: HashMap<u16, Vec<Step>>,
    /// Свойства фигур образца по номерам.
    pub properties: HashMap<u32, Properties<'a>>,
    /// Те же свойства по заполнителям.
    pub holders: Vec<(HolderKey, Properties<'a>)>,
    pub layout: Layout,
}

impl Sheet<'_> {
    /// Уровни текста этого вида.
    pub fn steps(&self, kind: u16) -> &[Step] {
        let own = self.styles.get(&kind).or_else(|| self.styles.get(&OTHER));
        own.map(Vec::as_slice).unwrap_or_default()
    }
}

/// Вид, который дополняет частичный: половина содержимого — содержимое.
fn base(kind: u16) -> Option<u16> {
    match kind {
        5 | 7 | 8 => Some(1),
        6 => Some(0),
        _ => None,
    }
}

impl<'a> Reader<'a> {
    pub(super) fn read_masters(&mut self) {
        for entry in self.masters.clone() {
            self.sheet(entry.id, None);
        }
    }

    fn master(&self, id: u32) -> Option<(Entry<'a>, Record<'a>)> {
        let entry = self.masters.iter().find(|entry| entry.id == id)?;
        Some((entry.clone(), self.file.object(entry.object)?))
    }

    /// Макет образца. `scheme` — цвета слайда, если они свои.
    pub(super) fn sheet(&mut self, master: u32, scheme: Option<Scheme>) -> Option<LayoutId> {
        // Слайд без образца пользуется первым.
        let known = self.master(master);
        let (entry, page) = known.or_else(|| self.master(self.masters.first()?.id))?;
        let mut parent = None;
        let mut flags = 0;
        if let Some(atom) = page.child(ids::SLIDE_ATOM) {
            let mut input = atom.input();
            input.skip(12);
            let master = input.u32().unwrap_or_default();
            input.skip(4);
            flags = input.u16().unwrap_or_default();
            // Титульный образец сам опирается на основной.
            if page.kind == ids::SLIDE && master != entry.id {
                parent = self.master(master);
            }
        }
        let own = paint::scheme(&page);
        let from = parent.as_ref().and_then(|(_, page)| paint::scheme(page));
        let usual = match flags & 2 != 0 {
            true => from.or(own),
            false => own.or(from),
        };
        let scheme = scheme.or(usual).unwrap_or(paint::USUAL);
        let is_same = |sheet: &Arc<Sheet>| sheet.master == entry.id && sheet.scheme == scheme;
        if let Some(place) = self.sheets.iter().position(is_same) {
            return Some(LayoutId(place as u32));
        }

        let number = self.sheets.len() as u32;
        let main = parent.as_ref().map_or(&page, |(_, page)| page);
        let mut sheet = Sheet {
            master: entry.id,
            scheme,
            styles: self.styles(main, &scheme),
            properties: HashMap::new(),
            holders: Vec::new(),
            layout: Layout::default(),
        };
        let drawing = page.child(ids::DRAWING);
        for shape in drawing.iter().flat_map(|own| shapes(own.data)) {
            if let Some(key) = holders::kind(&shape).and_then(holders::key) {
                sheet.holders.push((key, shape.properties.clone()));
            }
            sheet.properties.insert(shape.id, shape.properties);
        }
        let footer = Footer::default();
        let mut canvas = Canvas::new(&sheet, &footer);
        canvas.is_layout = true;
        canvas.outline = &entry.texts;
        let mut background = None;
        let mut below = Vec::new();
        if let Some((from, page)) = &parent {
            // Обычные фигуры основного образца видны и на титульном.
            if flags & 1 != 0 {
                canvas.outline = &from.texts;
                let (shapes, _) = self.shapes(page, &mut canvas);
                below = shapes;
                below.retain(|shape| shape.holder.is_none());
                canvas.taken.clear();
                canvas.outline = &entry.texts;
            }
            if flags & 4 != 0 {
                background = self.background(page, &scheme);
            }
        }
        let (shapes, own) = self.shapes(&page, &mut canvas);
        below.extend(shapes);
        let name = named(&page, TEMPLATE_NAME).or_else(|| named(&page, SLIDE_NAME));
        sheet.layout = layout(number, name, below, background.or(own));
        self.sheets.push(Arc::new(sheet));
        Some(LayoutId(number))
    }

    /// Уровни всех видов текста: образец, документ и умолчания.
    fn styles(&mut self, master: &Record, scheme: &Scheme) -> HashMap<u16, Vec<Step>> {
        let styles = Styles {
            scheme,
            fonts: &self.fonts,
            has_relief: Cell::default(),
        };
        let read = |page: &Record| -> HashMap<u16, Vec<Step>> {
            let own = page.children().filter(|own| own.kind == ids::MASTER_STYLE);
            own.map(|own| (own.instance, styles.master(&own))).collect()
        };
        let own = read(master);
        let common = self.environment.as_ref().map(read).unwrap_or_default();
        let plain = vec![styles.plain(); levels::LEVELS];
        let find = |list: &HashMap<u16, Vec<Step>>, kind: u16| -> Vec<Step> {
            list.get(&kind).cloned().unwrap_or_default()
        };
        let output = (0..=8)
            .map(|kind| {
                let mut full = find(&own, kind);
                if let Some(base) = base(kind) {
                    full = levels::over(&full, &find(&own, base));
                }
                full = levels::over(&full, &find(&common, kind));
                full = levels::over(&full, &find(&common, OTHER));
                (kind, levels::over(&full, &plain))
            })
            .collect();
        if styles.has_relief.get() {
            self.lost.add(Loss::Relief);
        }
        output
    }
}

fn layout(
    number: u32,
    name: Option<String>,
    shapes: Vec<Shape>,
    background: Option<Backdrop>,
) -> Layout {
    let has = |family: &str| {
        let mut keys = shapes.iter().filter_map(|shape| shape.holder.as_ref());
        keys.any(|key| key.family() == family)
    };
    let kind = match (has("title"), has("body")) {
        (true, true) => "obj",
        (true, false) => "titleOnly",
        _ => "blank",
    };
    let mut layout = Layout {
        name: name.unwrap_or_else(|| format!("Master {}", number + 1)),
        kind: kind.to_owned(),
        page: Slide {
            id: SlideId::of_layout(LayoutId(number)),
            layout: LayoutId(number),
            shapes,
            background,
            ..Slide::default()
        },
        ..Layout::default()
    };
    layout.settle();
    layout
}
