//! Куда ведут ссылки и закладки: страница и место на ней, адрес в сети или
//! действие, которое не выполняется.

use std::cell::OnceCell;
use std::collections::HashMap;

use hayro_interpret::hayro_syntax::Pdf;
use hayro_interpret::hayro_syntax::object::{Array, Dict, MaybeRef, Name, Object, String as Text};
use hayro_interpret::kurbo::Point as FilePoint;
use ro_pdf::{Destination, LinkTarget, PagePlace, PageSource, Point};

use super::geometry::to_page;
use super::string::decode;
use crate::syntax::ObjectId;

/// Предел вложенности дерева имён и числа имён.
const MAX_LEVELS: usize = 32;
const MAX_NAMES: usize = 200_000;
/// Длиннее адрес не бывает у настоящих ссылок.
const MAX_ADDRESS: usize = 8192;

pub(super) struct Targets<'a> {
    pdf: &'a Pdf,
    root: Dict<'a>,
    pages: HashMap<ObjectId, usize>,
    /// Именованные места. Читаются при первой ссылке по имени.
    names: OnceCell<HashMap<Vec<u8>, Option<Destination>>>,
}

/// Место перехода и то, задано ли оно именем.
pub(super) struct Found {
    pub target: Option<LinkTarget>,
    pub is_named: bool,
}

impl<'a> Targets<'a> {
    pub fn new(pdf: &'a Pdf, root: Dict<'a>) -> Self {
        let mut pages = HashMap::new();
        for (index, page) in pdf.pages().iter().enumerate() {
            if let Some(id) = page.raw().obj_id() {
                pages.entry((id.obj_number, id.gen_number)).or_insert(index);
            }
        }
        Self {
            pdf,
            root,
            pages,
            names: OnceCell::new(),
        }
    }

    /// Переход из словаря ссылки или закладки.
    pub fn read(&self, dict: &Dict<'a>) -> Found {
        let place = |object: Object<'a>| Found {
            is_named: matches!(object, Object::Name(_) | Object::String(_)),
            target: self.place(object).map(LinkTarget::Place),
        };
        let other = |target: Option<LinkTarget>| Found {
            target,
            is_named: false,
        };
        if let Some(object) = dict.get::<Object<'a>>("Dest") {
            return place(object);
        }
        let Some(action) = dict.get::<Dict<'a>>("A") else {
            return other(None);
        };
        let kind = action.get::<Name<'_>>("S");
        match kind.as_ref().map_or("", Name::as_str) {
            "GoTo" => match action.get::<Object<'a>>("D") {
                Some(object) => place(object),
                None => other(None),
            },
            "URI" => {
                let address = action.get::<Text<'_>>("URI");
                let address = address.map(|text| decode(text.as_bytes()));
                let address = address.map(|text| text.trim().to_owned());
                let known = address.filter(|text| !text.is_empty() && text.len() <= MAX_ADDRESS);
                other(known.map(LinkTarget::Web))
            }
            _ => other(Some(LinkTarget::Blocked)),
        }
    }

    fn place(&self, object: Object<'a>) -> Option<Destination> {
        let named = |name: &[u8]| self.names().get(name).cloned().flatten();
        match object {
            Object::Name(name) => named(name.as_ref()),
            Object::String(text) => named(text.as_bytes()),
            other => self.explicit(other),
        }
    }

    /// Место, записанное массивом или словарём с ним.
    fn explicit(&self, object: Object<'a>) -> Option<Destination> {
        let list = match object {
            Object::Array(list) => list,
            Object::Dict(dict) => dict.get::<Array<'a>>("D")?,
            _ => return None,
        };
        let first = list.raw_iter().next()?;
        let (index, is_numbered) = match first {
            MaybeRef::Ref(id) => (*self.pages.get(&(id.obj_number, id.gen_number))?, false),
            MaybeRef::NotRef(number) => (usize::try_from(number.into_i32()?).ok()?, true),
        };
        let page = self.pdf.pages().get(index)?;
        let mut values = list.iter::<Object<'a>>().skip(1);
        let kind = values.next().and_then(Object::into_name);
        let numbers: Vec<Option<f32>> = values.take(4).map(Object::into_f32).collect();
        let number = |at: usize| numbers.get(at).copied().flatten().map(f64::from);
        let (left, top) = match kind.as_ref().map_or("", Name::as_str) {
            "XYZ" => (number(0), number(1)),
            "FitH" | "FitBH" => (None, number(0)),
            "FitV" | "FitBV" => (number(0), None),
            "FitR" => (number(0), number(3)),
            _ => (None, None),
        };
        let point = (left.is_some() || top.is_some()).then(|| {
            let transform = to_page(page);
            // Незаданная сторона остаётся у верхнего левого угла страницы.
            let corner = transform.inverse() * FilePoint::ZERO;
            let point = FilePoint::new(left.unwrap_or(corner.x), top.unwrap_or(corner.y));
            let point = transform * point;
            Point {
                x: point.x as f32,
                y: point.y as f32,
            }
        });
        Some(Destination {
            page: PagePlace {
                source: PageSource::File(index),
                turns: 0,
            },
            point: point.filter(|point| point.x.is_finite() && point.y.is_finite()),
            is_numbered,
        })
    }

    fn names(&self) -> &HashMap<Vec<u8>, Option<Destination>> {
        self.names.get_or_init(|| {
            let mut output = HashMap::new();
            // До PDF 1.2 имена хранились обычным словарём каталога.
            if let Some(dict) = self.root.get::<Dict<'a>>("Dests") {
                for name in dict.keys().take(MAX_NAMES) {
                    let value = dict.get::<Object<'a>>(&name);
                    let value = value.and_then(|value| self.explicit(value));
                    output.insert(name.as_ref().to_vec(), value);
                }
            }
            let names = self.root.get::<Dict<'a>>("Names");
            if let Some(tree) = names.and_then(|names| names.get::<Dict<'a>>("Dests")) {
                self.collect(&tree, 0, &mut output);
            }
            output
        })
    }

    fn collect(
        &self,
        node: &Dict<'a>,
        level: usize,
        output: &mut HashMap<Vec<u8>, Option<Destination>>,
    ) {
        if level > MAX_LEVELS || output.len() > MAX_NAMES {
            return;
        }
        if let Some(list) = node.get::<Array<'a>>("Names") {
            let values: Vec<Object<'a>> = list.iter::<Object<'a>>().collect();
            for pair in values.as_chunks::<2>().0 {
                let [name, value] = pair.clone();
                if let Some(name) = name.into_string() {
                    output.insert(name.as_bytes().to_vec(), self.explicit(value));
                }
            }
        }
        if let Some(kids) = node.get::<Array<'a>>("Kids") {
            for kid in kids.iter::<Dict<'a>>() {
                self.collect(&kid, level + 1, output);
            }
        }
    }
}
