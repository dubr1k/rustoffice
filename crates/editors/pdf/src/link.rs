//! Переходы: ссылки на странице и места, к которым ведут ссылки и закладки.

use std::sync::Arc;

use crate::{Document, Import, Page, PagePlace, PageSource, Point, Rect};

/// Место в документе. Страница узнаётся и после перестановки.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Destination {
    pub page: PagePlace,
    /// Точка в координатах страницы, какой она была при `page.turns`. Без неё
    /// переход ведёт к началу страницы.
    pub point: Option<Point>,
    /// В файле записан номер страницы, а не ссылка на неё. После изменения
    /// состава страниц такой номер указывал бы на другую.
    pub is_numbered: bool,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum LinkTarget {
    Place(Destination),
    /// Адрес из файла. Открывает его только окно после вопроса.
    Web(String),
    /// Запуск программы, сценарий, другой файл: такие действия не выполняются.
    Blocked,
}

/// Переход из области страницы.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Link {
    /// Индекс в исходном массиве Annots. Ссылок с одной рамкой может быть несколько.
    #[serde(default)]
    pub origin: Option<usize>,
    pub rect: Rect,
    /// `None` — ссылка ведёт в никуда.
    pub target: Option<LinkTarget>,
    /// Место задано именем из оглавления имён файла.
    pub is_named: bool,
}

impl Destination {
    /// Место на странице. Точка берётся в её нынешних координатах.
    pub fn new(page: &Page, point: Option<Point>) -> Self {
        Self {
            page: page.place(),
            point,
            is_numbered: false,
        }
    }
}

impl Document {
    /// Нынешние номер страницы и точка на ней. `None` — страницы больше нет.
    pub fn locate(&self, place: &Destination) -> Option<(usize, Option<Point>)> {
        let (index, quarters) = self.find(&place.page)?;
        let page = &self.pages[index];
        let (mut width, mut height) = match quarters % 2 {
            0 => (page.width, page.height),
            _ => (page.height, page.width),
        };
        let point = place.point.map(|mut point| {
            for _ in 0..quarters {
                point = Point {
                    x: height - point.y,
                    y: point.x,
                };
                (width, height) = (height, width);
            }
            Point {
                x: point.x.clamp(0.0, page.width.max(0.0)),
                y: point.y.clamp(0.0, page.height.max(0.0)),
            }
        });
        Some((index, point))
    }
}

impl Page {
    pub fn link_at(&self, point: Point) -> Option<&Link> {
        let mut links = self.links.iter().rev();
        links.find(|link| link.rect.contains(point))
    }

    /// Ссылки вставляемой страницы ведут на страницы своего же файла. Имена
    /// мест с ней не переносятся.
    pub(crate) fn adopt_links(&mut self, source: &Arc<Import>) {
        for link in &mut self.links {
            if link.is_named {
                link.target = None;
            }
            if let Some(LinkTarget::Place(place)) = &mut link.target
                && let PageSource::File(index) = place.page.source
            {
                place.page.source = PageSource::Import(Arc::clone(source), index);
            }
        }
    }
}
