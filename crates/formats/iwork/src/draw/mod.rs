//! Фигуры, рисунки, группы, таблицы и диаграммы поверх страницы.

mod outline;

use ro_shapes::{Crop, Geometry, Look};

use crate::file::{File, Message};
use crate::ids;
use crate::lost::Loss;
use crate::paint::{self, Keeper};
use crate::style::Style;
use crate::text::{Align, Paragraph, Texts};

pub use outline::point;

/// Вложенность групп глубже бывает только у повреждённого файла.
const MAX_DEPTH: usize = 16;
/// Оформление фигуры лежит в стиле рисования внутри стиля текста.
const SHAPE_STYLE: u32 = 2025;
const MEDIA_STYLE: u32 = 3016;

/// Место в пунктах. Поворот — в градусах по часовой стрелке вокруг середины.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Place {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub turn: f64,
    pub flips: (bool, bool),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Anchor {
    #[default]
    Top,
    Middle,
    Bottom,
}

/// Текст внутри фигуры.
#[derive(Debug, Clone, PartialEq)]
pub struct Body {
    pub storage: u64,
    pub anchor: Anchor,
    /// Поля: слева, сверху, справа, снизу.
    pub insets: [f64; 4],
    pub shrinks: bool,
    pub is_vertical: bool,
    /// Ширина и высота подобраны по тексту.
    pub grows: (bool, bool),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Figure {
    pub geometry: Geometry,
    pub look: Look,
    pub is_line: bool,
    pub is_text_box: bool,
    pub body: Option<Body>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    /// Номер приложенного файла.
    pub data: u64,
    pub crop: Crop,
    pub geometry: Geometry,
    pub look: Look,
    pub opacity: f64,
}

impl Default for Picture {
    fn default() -> Self {
        Self {
            data: 0,
            crop: Crop::default(),
            geometry: Geometry::preset("rect"),
            look: Look::default(),
            opacity: 1.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Movie {
    pub poster: Option<u64>,
    pub data: Option<u64>,
    pub is_sound: bool,
    pub loops: bool,
    pub volume: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Figure(Figure),
    Picture(Picture),
    Movie(Movie),
    Group(Vec<Item>),
    /// Номер описания таблицы.
    Table(u64),
    /// Номер описания диаграммы.
    Chart(u64),
    /// Примечание, которое стоит на странице само по себе.
    Remark(u64),
}

/// Объект страницы.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub id: u64,
    pub place: Place,
    pub description: String,
    pub link: Option<String>,
    pub comment: Option<u64>,
    pub kind: Kind,
}

/// Чтение объектов. Заливки-картинки и потери уходят в `keeper`.
pub struct Scene<'a, 'k> {
    pub file: &'a File,
    pub texts: &'k mut Texts<'a>,
    pub keeper: &'k mut dyn Keeper,
}

impl<'a> Scene<'a, '_> {
    pub fn item(&mut self, id: u64) -> Option<Item> {
        self.nested(id, 0)
    }

    fn nested(&mut self, id: u64, depth: usize) -> Option<Item> {
        let object = self.file.object(id)?;
        let own = object.message;
        let item = match object.kind {
            ids::TEXT_SHAPE => self.figure(id, own.message(1)?, Some(own)),
            // Заполнитель слайда — фигура с текстом и своим назначением.
            ids::PLACEHOLDER | 12 => {
                let inner = own.message(1)?;
                self.figure(id, inner.message(1)?, Some(inner))
            }
            ids::SHAPE => self.figure(id, own, None),
            ids::CONNECTION => self.figure(id, own.message(1)?, None),
            ids::IMAGE => self.picture(id, own),
            ids::MOVIE => self.movie(id, own),
            ids::GROUP if depth < MAX_DEPTH => {
                let children = own.references(2);
                let children = children.filter_map(|id| self.nested(id, depth + 1));
                let children: Vec<Item> = children.collect();
                plain(id, own.message(1)?, Kind::Group(children))
            }
            ids::TABLE_INFO => plain(id, own.message(1)?, Kind::Table(id)),
            ids::PAGES_TABLE => plain(id, own.path(&[1, 1])?, Kind::Table(id)),
            ids::REMARK => plain(id, own.path(&[1, 1, 1])?, Kind::Remark(own.reference(2)?)),
            ids::CHART => plain(id, own.message(1)?, Kind::Chart(id)),
            _ => {
                self.keeper.lose(Loss::Objects);
                return None;
            }
        };
        Some(item)
    }

    fn figure(&mut self, id: u64, shape: Message<'a>, text: Option<Message<'a>>) -> Item {
        let drawable = shape.message(1).unwrap_or_default();
        let (mut place, fixed) = place(drawable);
        let path = shape.message(3).unwrap_or_default();
        let outline = outline::read(path, (place.width, place.height));
        if let Some((width, height)) = outline.size {
            // Размер, подобранный по тексту, в описании места бывает нулевым.
            if place.width <= 0.0 && place.height <= 0.0 {
                (place.width, place.height) = (width, height);
            } else if place.width <= 0.0 && !outline.is_line {
                place.width = width;
            } else if place.height <= 0.0 && !outline.is_line {
                place.height = height;
            }
        }
        place.flips.0 ^= outline.flips.0;
        place.flips.1 ^= outline.flips.1;
        let style = shape.reference(2);
        let drawing = Style::read(self.file, style, SHAPE_STYLE, &[1, 1]);
        let mut look = Look::default();
        if !drawing.is_empty() {
            look = shape_look(&drawing, self.keeper);
        }
        look.line.head = shape.message(4).and_then(paint::arrow);
        look.line.tail = shape.message(5).and_then(paint::arrow);
        let storage = text.and_then(|own| own.reference(4).or_else(|| own.reference(2)));
        let is_text_box = text.and_then(|own| own.flag(6)).unwrap_or(false);
        let body = storage.filter(|_| !outline.is_line);
        let body = body.map(|storage| self.body(storage, &drawing, fixed));
        if let Some(body) = &body {
            self.settle(&mut place, body);
        }
        plain(
            id,
            drawable,
            Kind::Figure(Figure {
                geometry: outline.geometry,
                look,
                is_line: outline.is_line,
                is_text_box,
                body,
            }),
        )
        .at(place)
    }

    fn body(&self, storage: u64, style: &Style, fixed: (bool, bool)) -> Body {
        const TEXT: u64 = 11;
        let inset = |field: u64| {
            let own = style.find(TEXT, |own| own.message(6)?.float(field));
            own.unwrap_or(0.0).clamp(0.0, 1000.0)
        };
        Body {
            storage,
            anchor: match style.find(TEXT, |own| own.number(2)) {
                Some(1) => Anchor::Middle,
                Some(2) => Anchor::Bottom,
                _ => Anchor::Top,
            },
            insets: [1, 2, 3, 4].map(inset),
            shrinks: style.find(TEXT, |own| own.flag(1)).unwrap_or(false),
            is_vertical: style.find(TEXT, |own| own.flag(8)).unwrap_or(false),
            grows: (!fixed.0, !fixed.1),
        }
    }

    /// У растущей надписи записан не угол, а точка, от которой она растёт.
    fn settle(&mut self, place: &mut Place, body: &Body) {
        if body.grows.0 && place.width > 0.0 {
            let own = self.file.get(Some(body.storage), &ids::STORAGES);
            let first = own.and_then(|own| own.message(5)?.message(1)?.reference(2));
            let style = self.texts.paragraph(first);
            match Paragraph::of(&style).align {
                Some(Align::Right) => place.x -= place.width,
                Some(Align::Center) => place.x -= place.width / 2.0,
                _ => {}
            }
        }
        if body.grows.1 && place.height > 0.0 {
            match body.anchor {
                Anchor::Top => {}
                Anchor::Middle => place.y -= place.height / 2.0,
                Anchor::Bottom => place.y -= place.height,
            }
        }
    }

    /// Рисунок, который программа умеет показать: сам, без обработки или
    /// уменьшенный.
    fn shown(&mut self, candidates: impl IntoIterator<Item = Option<u64>>) -> Option<u64> {
        let mut known = candidates.into_iter().flatten();
        let found = known.find(|id| {
            let data = self.file.data(*id);
            data.is_some_and(|data| ro_codecs::raster::sniff(data).is_some())
        });
        if found.is_none() {
            self.keeper.lose(Loss::Picture);
        }
        found
    }

    fn media(&mut self, id: Option<u64>) -> (Look, f64) {
        const PROPERTIES: u64 = 11;
        let style = Style::read(self.file, id, MEDIA_STYLE, &[1]);
        let opacity = style.find(PROPERTIES, |own| own.float(2)).unwrap_or(1.0);
        let opacity = opacity.clamp(0.0, 1.0);
        let mut look = Look::default();
        if let Some(own) = style.find(PROPERTIES, |own| own.message(1)) {
            look.line = paint::line(own, opacity, self.keeper);
        }
        let shadow = style.find(PROPERTIES, |own| own.message(3));
        look.effects.shadow = shadow.and_then(|own| paint::shadow(own, opacity));
        if style.find(PROPERTIES, |own| own.message(4)).is_some() {
            self.keeper.lose(Loss::Effect);
        }
        (look, opacity)
    }

    fn picture(&mut self, id: u64, own: Message<'a>) -> Item {
        let drawable = own.message(1).unwrap_or_default();
        let (mut place, _) = place(drawable);
        let fields = [15, 17, 11, 13, 16, 12];
        let data = self.shown(fields.map(|field| own.reference(field)));
        let (look, opacity) = self.media(own.reference(3));
        let mut picture = Picture {
            data: data.unwrap_or(0),
            look,
            opacity,
            ..Picture::default()
        };
        if let Some(mask) = self.file.get(own.reference(5), &[ids::MASK]) {
            let (window, _) = self::place(mask.message(1).unwrap_or_default());
            picture.crop = crop(&mut place, window);
            let path = mask.message(2).unwrap_or_default();
            picture.geometry = outline::read(path, (window.width, window.height)).geometry;
        }
        plain(id, drawable, Kind::Picture(picture)).at(place)
    }

    fn movie(&mut self, id: u64, own: Message<'a>) -> Item {
        let drawable = own.message(1).unwrap_or_default();
        let is_sound = own.flag(9).unwrap_or(false);
        let posters = [15, 16].map(|field| own.reference(field));
        let mut posters = posters.into_iter().flatten();
        let poster = posters.find(|id| {
            let data = self.file.data(*id);
            data.is_some_and(|data| ro_codecs::raster::sniff(data).is_some())
        });
        let data = own.reference(14).filter(|id| self.file.data(*id).is_some());
        let movie = Movie {
            poster,
            data,
            is_sound,
            loops: own.number(24).unwrap_or(0) != 0,
            volume: own.float(7).unwrap_or(1.0).clamp(0.0, 1.0),
        };
        plain(id, drawable, Kind::Movie(movie))
    }
}

/// Свойства рисования вложены в стиль текста фигуры ещё на уровень.
fn shape_look(style: &Style, keeper: &mut dyn Keeper) -> Look {
    let find = |field: u64| {
        let steps = style.steps().iter();
        let mut own = steps.filter_map(|own| own.message.path(&[1, 11])?.message(field));
        own.next()
    };
    let opacity = style.steps().iter();
    let mut opacity = opacity.filter_map(|own| own.message.path(&[1, 11])?.float(3));
    let opacity = opacity.next().unwrap_or(1.0).clamp(0.0, 1.0);
    if find(5).is_some() {
        keeper.lose(Loss::Effect);
    }
    let mut look = Look::default();
    if let Some(own) = find(1) {
        look.fill = paint::fill(own, opacity, keeper);
    }
    if let Some(own) = find(2) {
        look.line = paint::line(own, opacity, keeper);
    }
    look.effects.shadow = find(4).and_then(|own| paint::shadow(own, opacity));
    look
}

/// Место объекта и то, закреплены ли его ширина и высота.
fn place(drawable: Message) -> (Place, (bool, bool)) {
    let own = drawable.message(1).unwrap_or_default();
    let (x, y) = own.message(1).and_then(point).unwrap_or_default();
    let (width, height) = own.message(2).and_then(point).unwrap_or_default();
    let flags = own.number(3).unwrap_or(3);
    let has = |bit: u32| flags >> bit & 1 != 0;
    let place = Place {
        x,
        y,
        width: width.max(0.0),
        height: height.max(0.0),
        // В файле угол отсчитан против часовой стрелки.
        turn: (-own.float(4).unwrap_or(0.0)).rem_euclid(360.0),
        flips: (has(2), has(3)),
    };
    (place, (has(0), has(1)))
}

fn plain(id: u64, drawable: Message, kind: Kind) -> Item {
    let text = |field: u64| drawable.text(field).filter(|own| !own.trim().is_empty());
    Item {
        id,
        place: place(drawable).0,
        description: text(8).unwrap_or_default(),
        link: text(4),
        comment: drawable.reference(6),
        kind,
    }
}

impl Item {
    fn at(self, place: Place) -> Self {
        Self { place, ..self }
    }
}

/// Оставляет от рисунка видимую часть. Окно стоит в координатах рисунка.
fn crop(place: &mut Place, window: Place) -> Crop {
    let whole = *place;
    if window.width <= 0.0 || window.height <= 0.0 || whole.width <= 0.0 || whole.height <= 0.0 {
        return Crop::default();
    }
    let share = |own: f64, whole: f64| (own / whole * 100_000.0).clamp(-1e7, 99_000.0) as i32;
    let right = whole.width - window.x - window.width;
    let bottom = whole.height - window.y - window.height;
    // Рисунок повёрнут вокруг своей середины, а окно стоит в стороне от неё.
    let (dx, dy) = (
        window.x + (window.width - whole.width) / 2.0,
        window.y + (window.height - whole.height) / 2.0,
    );
    let (sin, cos) = whole.turn.to_radians().sin_cos();
    let center = (
        whole.x + whole.width / 2.0 + dx * cos - dy * sin,
        whole.y + whole.height / 2.0 + dx * sin + dy * cos,
    );
    place.x = center.0 - window.width / 2.0;
    place.y = center.1 - window.height / 2.0;
    (place.width, place.height) = (window.width, window.height);
    Crop {
        left: share(window.x, whole.width),
        top: share(window.y, whole.height),
        right: share(right, whole.width),
        bottom: share(bottom, whole.height),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mask_moves_and_crops_the_picture() {
        let mut place = Place {
            x: 100.0,
            y: 50.0,
            width: 200.0,
            height: 100.0,
            ..Place::default()
        };
        let window = Place {
            x: 50.0,
            y: 0.0,
            width: 100.0,
            height: 50.0,
            ..Place::default()
        };
        let own = crop(&mut place, window);
        assert_eq!((own.left, own.right), (25_000, 25_000));
        assert_eq!((own.top, own.bottom), (0, 50_000));
        assert_eq!((place.x, place.y), (150.0, 50.0));
        assert_eq!((place.width, place.height), (100.0, 50.0));
    }
}
