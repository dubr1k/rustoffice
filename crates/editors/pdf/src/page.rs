//! Происхождение страницы и её поворот.

use std::fmt;
use std::ops::Range;
use std::sync::Arc;

use crate::{Document, OcrLayer, Page, Rect, Selection};

/// Другой файл, из которого взяли страницы.
#[derive(PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Import {
    pub bytes: Arc<[u8]>,
    /// Страницы в том виде, в каком они прочитаны из файла.
    pub pages: Vec<Page>,
}

impl fmt::Debug for Import {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Import({} pages)", self.pages.len())
    }
}

/// Откуда взято содержимое страницы. Номера считаются с нуля.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub enum PageSource {
    /// Страница открытого файла.
    File(usize),
    /// Страница другого файла.
    Import(Arc<Import>, usize),
    #[default]
    Blank,
}

impl PartialEq for PageSource {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::File(one), Self::File(other)) => one == other,
            (Self::Import(one, page), Self::Import(other, at)) => {
                Arc::ptr_eq(one, other) && page == at
            }
            (Self::Blank, Self::Blank) => true,
            _ => false,
        }
    }
}

/// Страница, которую можно узнать и после перестановки.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PagePlace {
    pub source: PageSource,
    pub turns: u8,
}

impl Document {
    /// Где теперь стоит страница и на сколько четвертей её с тех пор повернули.
    pub fn find(&self, place: &PagePlace) -> Option<(usize, u8)> {
        let mut pages = self.pages.iter();
        let index = pages.position(|page| page.source == place.source)?;
        let quarters = (self.pages[index].turns + 4 - place.turns % 4) % 4;
        Some((index, quarters))
    }
}

impl Document {
    /// Распознанный текст на нынешнем месте его страницы. `None` — страницы
    /// больше нет.
    pub fn find_layer(&self, place: &PagePlace, layer: &OcrLayer) -> Option<(usize, OcrLayer)> {
        let (index, quarters) = self.find(place)?;
        let page = &self.pages[index];
        let size = match quarters % 2 {
            0 => (page.width, page.height),
            _ => (page.height, page.width),
        };
        Some((index, layer.turned(quarters, size)))
    }
}

impl Page {
    pub fn place(&self) -> PagePlace {
        PagePlace {
            source: self.source.clone(),
            turns: self.turns,
        }
    }

    /// Пустая страница.
    pub fn blank(width: f32, height: f32) -> Self {
        Self {
            width,
            height,
            ..Self::default()
        }
    }

    /// Поворачивает страницу по часовой стрелке вместе со всем, что на ней.
    pub(crate) fn turn(&mut self, quarters: u8) {
        for _ in 0..quarters % 4 {
            let height = self.height;
            let turn = |rect: &mut Rect| *rect = rect.turned(height);
            self.text.iter_mut().for_each(|part| turn(&mut part.rect));
            self.images.iter_mut().for_each(turn);
            self.links.iter_mut().for_each(|link| turn(&mut link.rect));
            for widget in &mut self.widgets {
                turn(&mut widget.rect);
                widget.turns = (widget.turns + 1) % 4;
            }
            for annotation in &mut self.annotations {
                turn(&mut annotation.rect);
                annotation.body.turn(height);
            }
            self.ocr.iter_mut().for_each(|layer| layer.quarter(height));
            (self.width, self.height) = (self.height, self.width);
            self.rotation = (self.rotation + 90) % 360;
            self.turns = (self.turns + 1) % 4;
        }
    }
}

impl OcrLayer {
    fn quarter(&mut self, height: f32) {
        self.region = self.region.turned(height);
        for word in &mut self.words {
            word.rect = word.rect.turned(height);
        }
    }

    /// Слой в координатах страницы, повёрнутой ещё на `quarters` четвертей по
    /// часовой стрелке. `size` — её стороны до этого.
    pub fn turned(&self, quarters: u8, size: (f32, f32)) -> Self {
        let mut output = self.clone();
        let (mut width, mut height) = size;
        for _ in 0..quarters % 4 {
            output.quarter(height);
            (width, height) = (height, width);
        }
        output
    }
}

impl Rect {
    /// Та же область после поворота страницы на четверть по часовой стрелке.
    /// `height` — высота страницы до поворота.
    pub fn turned(&self, height: f32) -> Self {
        Self::new(height - self.bottom(), self.x, self.height, self.width)
    }

    /// То же после `quarters` четвертей. `size` — стороны страницы до поворота.
    pub fn turned_by(&self, quarters: u8, size: (f32, f32)) -> Self {
        let (mut width, mut height) = size;
        let mut output = *self;
        for _ in 0..quarters % 4 {
            output = output.turned(height);
            (width, height) = (height, width);
        }
        output
    }
}

impl Selection {
    /// Выделенные страницы подряд.
    pub fn pages(&self) -> Range<usize> {
        self.page..self.page.saturating_add(self.extent).saturating_add(1)
    }

    pub fn of_pages(pages: Range<usize>) -> Self {
        Self {
            page: pages.start,
            extent: pages.len().saturating_sub(1),
            ..Self::default()
        }
    }
}
