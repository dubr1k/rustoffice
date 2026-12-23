//! Страницы образцов и макетов.
//!
//! Образец и макет хранят тот же состав, что и слайд, поэтому фигуры на них
//! правят обычные операции. Номер страницы выводится из места образца или
//! макета в презентации. Всё, что из страницы берут слайды, пересчитывается
//! после каждой операции.

use std::sync::Arc;

use ro_shapes::Look;

use crate::inherit::{by_layout, by_master};
use crate::{
    EditError, Holder, HolderKey, Inherited, Layout, LayoutId, Master, Presentation, Shape, Slide,
    SlideId, inherited,
};

/// Номера слайдов в файле меньше 2³¹, страницы занимают остальные.
const MASTERS: u32 = 0x8000_0000;
const LAYOUTS: u32 = 0x9000_0000;

/// Что стоит за номером слайда.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageKind {
    Slide,
    Layout(LayoutId),
    Master(usize),
}

impl SlideId {
    /// Первый номер, который слайду не достаётся.
    pub const LIMIT: u32 = MASTERS;

    pub fn of_layout(layout: LayoutId) -> Self {
        Self(LAYOUTS.saturating_add(layout.0))
    }

    pub fn of_master(master: usize) -> Self {
        let last = LAYOUTS - MASTERS - 1;
        let master = u32::try_from(master).unwrap_or(last).min(last);
        Self(MASTERS + master)
    }

    pub fn kind(self) -> PageKind {
        match self.0 {
            LAYOUTS.. => PageKind::Layout(LayoutId(self.0 - LAYOUTS)),
            MASTERS.. => PageKind::Master((self.0 - MASTERS) as usize),
            _ => PageKind::Slide,
        }
    }

    /// Образец это или макет, а не слайд показа.
    pub fn is_page(self) -> bool {
        self.kind() != PageKind::Slide
    }
}

impl Holder {
    /// Заполнитель, который видят слайды, по фигуре страницы.
    fn of(shape: &Shape) -> Option<Self> {
        let key = shape.holder.clone()?;
        let text = shape.text.iter().flatten().map(|line| line.text());
        Some(Self {
            key,
            name: shape.name.clone(),
            prompt: text.collect::<Vec<_>>().join("\n"),
            inherited: Inherited {
                frame: shape.own.frame.then_some(shape.frame),
                levels: shape.body.levels.clone(),
                anchor: shape.body.anchor,
                insets: shape.body.insets,
                flow: shape.body.flow,
                wraps: shape.body.wraps,
                shrinks: shape.body.shrinks,
                fill: shape.own.fill.then(|| shape.look.fill.clone()),
                line: shape.own.line.then(|| shape.look.line.clone()),
                effects: shape.own.effects.then(|| shape.look.effects.clone()),
                solid: match shape.own.solid {
                    true => shape.look.solid.clone(),
                    false => None,
                },
            },
        })
    }
}

/// Заполнители страницы и её остальные фигуры.
fn sort(page: &Slide) -> (Vec<Holder>, Vec<Shape>) {
    let holders = page.shapes.iter().filter_map(Holder::of).collect();
    let rest = page.shapes.iter().filter(|shape| shape.holder.is_none());
    (holders, rest.cloned().collect())
}

impl Master {
    /// Пересчитывает то, что из страницы берут макеты и слайды.
    pub fn settle(&mut self) {
        (self.holders, self.shapes) = sort(&self.page);
        self.background.clone_from(&self.page.background);
    }
}

impl Layout {
    /// Пересчитывает то, что из страницы берут слайды.
    pub fn settle(&mut self) {
        (self.holders, self.shapes) = sort(&self.page);
        self.background.clone_from(&self.page.background);
        self.shows_master = self.page.shows_master;
        self.map = self.page.map;
    }
}

impl Shape {
    /// Заново берёт свойства у изменившегося заполнителя.
    fn follow(&mut self, from: &Inherited) {
        let plain = Look::default();
        if !self.own.fill && from.fill.is_none() {
            self.look.fill = plain.fill;
        }
        if !self.own.line && from.line.is_none() {
            self.look.line = plain.line;
        }
        if !self.own.effects && from.effects.is_none() {
            self.look.effects = plain.effects;
        }
        if !self.own.solid && from.solid.is_none() {
            self.look.solid = plain.solid;
        }
        self.inherit(from);
    }
}

fn follow(page: &mut Slide, from: impl Fn(&HolderKey) -> Inherited) {
    for shape in &mut page.shapes {
        if let Some(key) = &shape.holder {
            let from = from(key);
            shape.follow(&from);
        }
    }
}

impl Presentation {
    /// Страница образца или макета. У файла без образца её нет: записать
    /// правку было бы некуда.
    pub(crate) fn page(&self, id: SlideId) -> Result<&Slide, EditError> {
        let is_real = |master: usize| {
            let master = self.masters.get(master);
            master.is_some_and(|master| !master.part.is_empty())
        };
        let page = match id.kind() {
            PageKind::Slide => None,
            PageKind::Master(at) => {
                let master = self.masters.get(at).filter(|_| is_real(at));
                master.map(|master| &master.page)
            }
            PageKind::Layout(at) => {
                let layout = self.layouts.get(at.0 as usize);
                let layout = layout.filter(|layout| is_real(layout.master));
                layout.map(|layout| &layout.page)
            }
        };
        page.ok_or(EditError::UnknownSlide(id))
    }

    /// Слайд или страница для правки. После правки страницы нужен
    /// [`Self::refresh`].
    pub(crate) fn slide_mut(&mut self, id: SlideId) -> Result<&mut Slide, EditError> {
        self.slide(id)?;
        let page = match id.kind() {
            PageKind::Slide => {
                let index = self.index_of(id)?;
                self.slides.get_mut(index)
            }
            PageKind::Master(at) => {
                let master = self.masters.get_mut(at);
                master.map(|master| &mut Arc::make_mut(master).page)
            }
            PageKind::Layout(at) => {
                let layouts = Arc::make_mut(&mut self.layouts);
                let layout = layouts.get_mut(at.0 as usize);
                layout.map(|layout| &mut layout.page)
            }
        };
        page.ok_or(EditError::UnknownSlide(id))
    }

    /// Все образцы, за каждым — его макеты.
    pub fn pages(&self) -> Vec<SlideId> {
        let mut output = Vec::with_capacity(self.masters.len() + self.layouts.len());
        for master in 0..self.masters.len() {
            let id = SlideId::of_master(master);
            if self.page(id).is_ok() {
                output.push(id);
                output.extend(self.followers(id).0);
            }
        }
        output
    }

    /// Страница макета для слайда, а для страницы — слайд, на котором она
    /// видна. Так переходят к образцу и обратно.
    pub fn counterpart(&self, id: SlideId) -> Option<SlideId> {
        if id.is_page() {
            let near = self.followers(id).1.into_iter().next();
            return near.or_else(|| self.slides.first().map(|slide| slide.id));
        }
        let own = self.slide(id).ok();
        let own = own.map(|slide| SlideId::of_layout(slide.layout));
        let own = own.filter(|page| self.page(*page).is_ok());
        own.or_else(|| self.pages().into_iter().next())
    }

    /// Свойства заполнителя для фигуры слайда или страницы.
    pub fn inherited_on(&self, page: &Slide, key: Option<&HolderKey>) -> Inherited {
        let found = match page.id.kind() {
            PageKind::Slide => return self.inherited(page.layout, key),
            PageKind::Master(at) => self.masters.get(at).map(|master| by_master(master, key)),
            PageKind::Layout(_) => self.master(page).map(|master| by_layout(master, key)),
        };
        found.unwrap_or_default()
    }

    /// Страницы и слайды, которые берут свойства у этой страницы: сначала
    /// макеты.
    pub(crate) fn followers(&self, id: SlideId) -> (Vec<SlideId>, Vec<SlideId>) {
        let layouts: Vec<LayoutId> = match id.kind() {
            PageKind::Slide => Vec::new(),
            PageKind::Layout(at) => vec![at],
            PageKind::Master(at) => {
                let known = (0u32..).zip(self.layouts.iter());
                let own = known.filter(|(_, layout)| layout.master == at);
                own.map(|(index, _)| LayoutId(index)).collect()
            }
        };
        let slides = self.slides.iter();
        let slides = slides.filter(|slide| layouts.contains(&slide.layout));
        let slides = slides.map(|slide| slide.id).collect();
        let pages = match id.kind() {
            PageKind::Master(_) => layouts.into_iter().map(SlideId::of_layout).collect(),
            _ => Vec::new(),
        };
        (pages, slides)
    }

    /// Разносит правку страницы по всему, что от неё зависит.
    pub(crate) fn refresh(&mut self, id: SlideId) {
        match id.kind() {
            PageKind::Slide => return,
            PageKind::Master(at) => {
                let Some(slot) = self.masters.get_mut(at) else {
                    return;
                };
                let master = Arc::make_mut(slot);
                master.settle();
                let layouts = Arc::make_mut(&mut self.layouts).iter_mut();
                for layout in layouts.filter(|layout| layout.master == at) {
                    follow(&mut layout.page, |key| by_layout(master, Some(key)));
                    layout.settle();
                }
            }
            PageKind::Layout(at) => {
                let layouts = Arc::make_mut(&mut self.layouts);
                if let Some(layout) = layouts.get_mut(at.0 as usize) {
                    layout.settle();
                }
            }
        }
        for slide in &mut self.slides {
            let Some(layout) = self.layouts.get(slide.layout.0 as usize) else {
                continue;
            };
            let is_near = match id.kind() {
                PageKind::Master(at) => layout.master == at,
                kind => kind == PageKind::Layout(slide.layout),
            };
            if let Some(master) = self.masters.get(layout.master).filter(|_| is_near) {
                follow(slide, |key| inherited(master, layout, Some(key)));
            }
        }
    }

    /// Вставляет макет. Номера следующих макетов сдвигаются.
    pub(crate) fn insert_layout(&mut self, at: usize, layout: &Layout) -> Result<(), EditError> {
        if at > self.layouts.len() || layout.master >= self.masters.len() {
            return Err(EditError::UnknownPlace(at));
        }
        Arc::make_mut(&mut self.layouts).insert(at, layout.clone());
        for slide in &mut self.slides {
            if slide.layout.0 as usize >= at {
                slide.layout.0 += 1;
            }
        }
        self.number_layouts();
        Ok(())
    }

    /// Убирает макет, которым не пользуется ни один слайд.
    pub(crate) fn remove_layout_at(&mut self, at: usize) -> Result<Layout, EditError> {
        let known = self.layouts.get(at).ok_or(EditError::UnknownPlace(at))?;
        if self.is_layout_used(LayoutId(at as u32)) {
            return Err(EditError::LayoutInUse(known.name.clone()));
        }
        let layout = Arc::make_mut(&mut self.layouts).remove(at);
        for slide in &mut self.slides {
            if slide.layout.0 as usize > at {
                slide.layout.0 -= 1;
            }
        }
        self.number_layouts();
        Ok(layout)
    }

    pub fn is_layout_used(&self, layout: LayoutId) -> bool {
        self.slides.iter().any(|slide| slide.layout == layout)
    }

    fn number_layouts(&mut self) {
        let layouts = Arc::make_mut(&mut self.layouts).iter_mut();
        for (at, layout) in (0u32..).zip(layouts) {
            layout.page.layout = LayoutId(at);
            layout.page.id = SlideId::of_layout(LayoutId(at));
        }
    }
}
