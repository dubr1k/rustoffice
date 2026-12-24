//! Фигуры страницы.

use std::sync::Arc;

use ro_codecs::raster;
use ro_codecs::xml::NodeId;
use ro_i18n::Phrase;
use ro_odf::Props;
use ro_odf::units::crop;
use ro_slides::shapes::{Color, Crop, Fill, Geometry, Line, Look, Theme, Tone};
use ro_slides::{
    Action, Change, Effect, EffectClass, Frame, Group, HolderKey, Level, Link, Media, Own,
    Playback, Shape, ShapeId, ShapeKind, Start, Track,
};

use super::look::{body, effects};
use super::style::Cloth;
use super::text::{Dress, LEVELS, ListAt, plain};
use super::{Place, Reader};
use crate::geometry::{custom, enhanced, path, polygon};
use crate::units::{degrees, emu, share, turn};

/// Глубже настоящие группы не вкладывают.
const MAX_DEPTH: usize = 16;
/// EMU в сотой доле миллиметра: в ней записан путь соединителя.
const FINE: f64 = 360.0;
/// Кегль надписей диаграммы в сотых долях пункта.
const CHART_SIZE: u32 = 1000;

const OBJECTS: Phrase = Phrase::new(
    "Вложенные объекты перенесены картинками",
    "Embedded objects were carried over as pictures",
);
const LOST: Phrase = Phrase::new(
    "Объёмные фигуры, элементы форм и окна страниц не перенесены",
    "3D scenes, form controls and page frames were not carried over",
);
const PICTURES: Phrase = Phrase::new(
    "Часть рисунков не перенесена: они лежат в другом файле или в незнакомом виде",
    "Some pictures were not carried over: they are in another file or in an unknown format",
);

/// Страница, фигуры которой читаются.
pub(super) struct Canvas<'a> {
    pub place: Place<'a>,
    /// Уровни текста заполнителей макета. `None` — читается сам макет.
    pub bases: Option<Vec<(HolderKey, Vec<Level>)>>,
    pub last: u32,
    pub effects: Vec<Effect>,
    /// Занятые заполнители: второй такой становится обычной фигурой.
    pub taken: Vec<HolderKey>,
}

impl Canvas<'_> {
    pub fn next(&mut self) -> ShapeId {
        self.last += 1;
        ShapeId(self.last)
    }
}

/// Поворот и перенос из `draw:transform`.
#[derive(Clone, Copy)]
struct Matrix([f64; 6]);

impl Matrix {
    fn read(text: &str) -> Self {
        let mut own = Self([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
        for piece in text.split(')') {
            let Some((name, values)) = piece.split_once('(') else {
                continue;
            };
            let words = values.split([' ', ',']).filter(|word| !word.is_empty());
            let words: Vec<&str> = words.collect();
            let length = |at: usize| words.get(at).and_then(|word| emu(word)).unwrap_or(0) as f64;
            let number = |at: usize, usual: f64| {
                let own = words.get(at).and_then(|word| word.parse::<f64>().ok());
                own.unwrap_or(usual)
            };
            // Угол без единицы здесь в радианах.
            let angle = words.first().map_or(0.0, |word| match word.parse::<f64>() {
                Ok(own) => own,
                Err(_) => degrees(word).unwrap_or(0.0).to_radians(),
            });
            let next = match name.trim_matches([' ', ',']) {
                "rotate" => {
                    let (sin, cos) = angle.sin_cos();
                    [cos, -sin, sin, cos, 0.0, 0.0]
                }
                "translate" => [1.0, 0.0, 0.0, 1.0, length(0), length(1)],
                "scale" => {
                    let x = number(0, 1.0);
                    [x, 0.0, 0.0, number(1, x), 0.0, 0.0]
                }
                "skewX" => [1.0, 0.0, -angle.tan(), 1.0, 0.0, 0.0],
                "skewY" => [1.0, -angle.tan(), 0.0, 1.0, 0.0, 0.0],
                "matrix" => [
                    number(0, 1.0),
                    number(1, 0.0),
                    number(2, 0.0),
                    number(3, 1.0),
                    length(4),
                    length(5),
                ],
                _ => continue,
            };
            own = own.then(next);
        }
        own
    }

    /// Сначала это преобразование, затем `next`.
    fn then(self, next: [f64; 6]) -> Self {
        let [a, b, c, d, e, f] = self.0;
        let [p, q, r, s, t, u] = next;
        Self([
            a * p + b * r,
            a * q + b * s,
            c * p + d * r,
            c * q + d * s,
            e * p + f * r + t,
            e * q + f * s + u,
        ])
    }

    fn point(self, x: f64, y: f64) -> (f64, f64) {
        let [a, b, c, d, e, f] = self.0;
        (a * x + c * y + e, b * x + d * y + f)
    }
}

impl Reader<'_> {
    pub(super) fn shapes(&mut self, canvas: &mut Canvas<'_>, node: NodeId) -> Vec<Shape> {
        self.inside(canvas, node, 0)
    }

    fn inside(&mut self, canvas: &mut Canvas<'_>, node: NodeId, depth: usize) -> Vec<Shape> {
        let children: Vec<NodeId> = canvas.place.part.elements(node).collect();
        let mut output = Vec::new();
        for child in children {
            if let ("draw" | "dr3d", _) = canvas.place.part.name(child) {
                self.shape(canvas, child, depth, &mut output);
            }
        }
        output
    }

    fn shape(
        &mut self,
        canvas: &mut Canvas<'_>,
        node: NodeId,
        depth: usize,
        output: &mut Vec<Shape>,
    ) {
        let place = canvas.place;
        let part = place.part;
        let name = match part.name(node) {
            ("draw", name) => name,
            _ => return self.notice(LOST),
        };
        if depth > MAX_DEPTH {
            return;
        }
        let shape = match name {
            "a" => {
                let address = part.attribute(node, "xlink:href");
                let link = address.and_then(|address| self.link(&address));
                let mut inner = self.inside(canvas, node, depth + 1);
                for shape in &mut inner {
                    shape.link = shape.link.take().or_else(|| link.clone());
                }
                output.extend(inner);
                return;
            }
            "g" => self.group(canvas, node, depth),
            "frame" => self.frame(canvas, node),
            "custom-shape" | "rect" | "ellipse" | "circle" | "caption" | "regular-polygon" => {
                Some(self.figure(canvas, node, name))
            }
            "line" | "connector" | "measure" => Some(self.line_shape(canvas, node, name)),
            "polyline" | "polygon" | "path" => self.outline(canvas, node, name),
            "page-thumbnail" | "layer-set" | "glue-point" => None,
            _ => {
                self.notice(LOST);
                None
            }
        };
        output.extend(shape);
    }

    fn group(&mut self, canvas: &mut Canvas<'_>, node: NodeId, depth: usize) -> Option<Shape> {
        let id = canvas.next();
        let shapes = self.inside(canvas, node, depth + 1);
        let first = shapes.first()?.frame;
        let bounds = (
            first.x,
            first.y,
            first.x + first.width,
            first.y + first.height,
        );
        let (left, top, right, bottom) = shapes.iter().fold(bounds, |known, shape| {
            let own = shape.frame;
            (
                known.0.min(own.x),
                known.1.min(own.y),
                known.2.max(own.x + own.width),
                known.3.max(own.y + own.height),
            )
        });
        let space = Frame::new(left, top, (right - left).max(1), (bottom - top).max(1));
        let mut shape = self.base(canvas, node, id, ShapeKind::Group);
        shape.frame = space;
        shape.group = Some(Group { space, shapes });
        Some(shape)
    }

    /// Имя, описание и ссылка.
    fn base(&mut self, canvas: &Canvas<'_>, node: NodeId, id: ShapeId, kind: ShapeKind) -> Shape {
        let part = canvas.place.part;
        let name = part
            .attribute(node, "draw:name")
            .filter(|own| !own.is_empty());
        let words = ["svg:desc", "svg:title"];
        let mut words = words.iter().filter_map(|name| part.child(node, name));
        let word = words.next().map(|node| part.text(node).trim().to_owned());
        Shape {
            id,
            name: name.unwrap_or_else(|| {
                let kind = match kind {
                    ShapeKind::Line => "Line",
                    ShapeKind::Picture => "Picture",
                    ShapeKind::Chart => "Chart",
                    ShapeKind::Table => "Table",
                    ShapeKind::Group => "Group",
                    _ => "Shape",
                };
                format!("{kind} {}", id.0 - 1)
            }),
            description: word.unwrap_or_default(),
            kind,
            own: Own {
                frame: true,
                ..Own::default()
            },
            link: self.event(canvas.place, node),
            ..Shape::default()
        }
    }

    /// Действие по щелчку.
    fn event(&mut self, place: Place<'_>, node: NodeId) -> Option<Link> {
        let part = place.part;
        let events = part.child(node, "office:event-listeners")?;
        let own = part.child(events, "presentation:event-listener")?;
        let action = part.attribute(own, "presentation:action");
        Some(match action.as_deref()? {
            "next-page" => Link::Next,
            "previous-page" => Link::Previous,
            "first-page" => Link::First,
            "last-page" => Link::Last,
            "stop" => Link::End,
            "show" => {
                let address = part.attribute(own, "xlink:href")?;
                return self.link(&address);
            }
            _ => {
                self.notice(Phrase::new(
                    "Часть действий по щелчку не перенесена",
                    "Some click actions were not carried over",
                ));
                return None;
            }
        })
    }

    /// Рамка по размерам и преобразованию.
    fn place(&self, place: Place<'_>, node: NodeId, usual: (i64, i64)) -> Frame {
        let length = |name: &str| place.part.attribute(node, name).as_deref().and_then(emu);
        let least = length("fo:min-height");
        let width = length("svg:width").unwrap_or(usual.0).max(0);
        let height = length("svg:height").or(least).unwrap_or(usual.1).max(0);
        let (x, y) = (length("svg:x").unwrap_or(0), length("svg:y").unwrap_or(0));
        let Some(text) = place.part.attribute(node, "draw:transform") else {
            return Frame::new(x, y, width, height).limited();
        };
        let matrix = Matrix::read(&text);
        let half = (width as f64 / 2.0, height as f64 / 2.0);
        let center = matrix.point(x as f64 + half.0, y as f64 + half.1);
        let [a, b, ..] = matrix.0;
        Frame {
            rotation: turn(b.atan2(a).to_degrees()),
            ..Frame::new(
                (center.0 - half.0).round() as i64,
                (center.1 - half.1).round() as i64,
                width,
                height,
            )
        }
        .limited()
    }

    fn style_of(&self, place: Place<'_>, node: NodeId) -> Option<(&'static str, String)> {
        let part = place.part;
        let own = part.attribute(node, "presentation:style-name");
        let own = own.map(|name| ("presentation", name));
        own.or_else(|| Some(("graphic", part.attribute(node, "draw:style-name")?)))
    }

    /// Свойства фигуры для уровня текста.
    fn cloth(&self, place: Place<'_>, node: NodeId, level: usize) -> Cloth {
        let styles = &self.file.styles;
        let mut cloth = Cloth::of(styles);
        if let Some((family, name)) = self.style_of(place, node) {
            cloth.shape(styles, place.scope, (family, &name), level);
        }
        if let Some(name) = place.part.attribute(node, "draw:text-style-name") {
            cloth.dress(styles, place.scope, "paragraph", &name);
        }
        cloth
    }

    /// Список внутри стиля фигуры.
    fn list_of(&self, place: Place<'_>, node: NodeId) -> ListAt {
        let (family, name) = self.style_of(place, node)?;
        let styles = &self.file.styles;
        let mut lineage = styles.lineage(place.scope, family, &name);
        lineage.find_map(|style| {
            let part = styles.part(style.scope);
            let inner = part.child(style.node, "style:graphic-properties")?;
            Some((style.scope, part.child(inner, "text:list-style")?))
        })
    }

    /// Оформление и текст фигуры. `node` — сама фигура, `inner` — её текст.
    fn dress(
        &mut self,
        canvas: &mut Canvas<'_>,
        shape: &mut Shape,
        node: NodeId,
        inner: Option<NodeId>,
    ) {
        let place = canvas.place;
        let list = self.list_of(place, node);
        let sheets: Vec<Cloth> = (0..LEVELS)
            .map(|level| self.cloth(place, node, level))
            .collect();
        let own = &sheets[0];
        self.look(place, &own.graphic, shape);
        let Some(inner) = inner else {
            return;
        };
        shape.body = body(&own.graphic, &own.paragraph);
        let usual = [plain()];
        let known = shape.holder.as_ref().and_then(|key| {
            let bases = canvas.bases.as_ref()?;
            let known = bases.iter().find(|(known, _)| known.matches(key));
            known.map(|(_, levels)| levels.clone())
        });
        let mut dress = Dress {
            cloth: &|level| sheets[level.min(LEVELS - 1)].clone(),
            list,
            base: &usual,
        };
        let mut levels = Vec::new();
        if let Some(key) = &shape.holder {
            let count = if key.family() == "body" { LEVELS } else { 1 };
            levels = known.unwrap_or_else(|| {
                // Наследовать не у кого: уровни остаются у самой фигуры.
                shape.body.levels = self.levels(&dress, count);
                shape.body.levels.clone()
            });
        }
        if !levels.is_empty() {
            dress.base = &levels;
        }
        shape.text = Some(self.paragraphs(place, inner, &dress));
    }

    fn look(&mut self, place: Place<'_>, props: &Props, shape: &mut Shape) {
        let is_drawn = !shape.is_text_box && shape.holder.is_none();
        let is_drawn = is_drawn && shape.kind != ShapeKind::Picture;
        // Фигура без описания у LibreOffice голубая с чёрной линией.
        let fill = self.fill(place, props).unwrap_or(match is_drawn {
            true => Fill::Solid(Color::rgb([0x72, 0x9F, 0xCF])),
            false => Fill::None,
        });
        let line = self.line(place, props).unwrap_or(match is_drawn {
            true => Line {
                fill: Fill::Solid(Color::rgb([0; 3])),
                width: 3175,
                ..Line::default()
            },
            false => Line::default(),
        });
        shape.look = Look {
            fill: match shape.kind {
                ShapeKind::Line => Fill::None,
                _ => fill,
            },
            line,
            effects: effects(props),
            solid: None,
        };
        shape.own = Own {
            frame: true,
            fill: shape.kind != ShapeKind::Line,
            line: true,
            effects: true,
            solid: false,
        };
    }

    fn figure(&mut self, canvas: &mut Canvas<'_>, node: NodeId, name: &str) -> Shape {
        let place = canvas.place;
        let part = place.part;
        let id = canvas.next();
        let mut shape = self.base(canvas, node, id, ShapeKind::Figure);
        let radius = |name: &str| part.attribute(node, name).as_deref().and_then(emu);
        let usual = match (radius("svg:rx"), radius("svg:ry"), radius("svg:r")) {
            (Some(x), Some(y), _) => (x * 2, y * 2),
            (_, _, Some(r)) => (r * 2, r * 2),
            _ => (0, 0),
        };
        shape.frame = self.place(place, node, usual);
        if let (Some(x), Some(y)) = (radius("svg:cx"), radius("svg:cy"))
            && part.attribute(node, "svg:x").is_none()
        {
            shape.frame.x += x - shape.frame.width / 2;
            shape.frame.y += y - shape.frame.height / 2;
        }
        let size = (shape.frame.width, shape.frame.height);
        shape.geometry = match name {
            "custom-shape" => match part.child(node, "draw:enhanced-geometry") {
                Some(own) => {
                    shape.frame.flips = (
                        part.flag(own, "draw:mirror-horizontal"),
                        part.flag(own, "draw:mirror-vertical"),
                    );
                    enhanced(part, own, size)
                }
                None => Geometry::default(),
            },
            "ellipse" | "circle" => round(place, node),
            "regular-polygon" => regular(place, node),
            "caption" => caption(place, node, size),
            _ => cornered(place, node, size),
        };
        // Линию среди готовых фигур Office пишет соединителем.
        if shape.geometry.is_open() {
            shape.kind = ShapeKind::Line;
        }
        let inner = (shape.kind == ShapeKind::Figure).then_some(node);
        self.dress(canvas, &mut shape, node, inner);
        shape
    }

    fn line_shape(&mut self, canvas: &mut Canvas<'_>, node: NodeId, name: &str) -> Shape {
        let place = canvas.place;
        let part = place.part;
        let id = canvas.next();
        let mut shape = self.base(canvas, node, id, ShapeKind::Line);
        let length = |name: &str| {
            let own = part.attribute(node, name);
            own.as_deref().and_then(emu).unwrap_or(0) as f64
        };
        let matrix = part.attribute(node, "draw:transform");
        let matrix = Matrix::read(&matrix.unwrap_or_default());
        let from = matrix.point(length("svg:x1"), length("svg:y1"));
        let to = matrix.point(length("svg:x2"), length("svg:y2"));
        let whole = |value: f64| value.round() as i64;
        shape.frame = Frame {
            flips: (to.0 < from.0, to.1 < from.1),
            ..Frame::new(
                whole(from.0.min(to.0)),
                whole(from.1.min(to.1)),
                whole((from.0 - to.0).abs()),
                whole((from.1 - to.1).abs()),
            )
        }
        .limited();
        let kind = part.attribute(node, "draw:type").unwrap_or_default();
        shape.geometry = Geometry::preset(match name {
            "connector" => "straightConnector1",
            _ => "line",
        });
        if name == "connector" && kind != "line" {
            let route = part.attribute(node, "svg:d").unwrap_or_default();
            match bent(&route, from) {
                Some((frame, geometry)) => (shape.frame, shape.geometry) = (frame, geometry),
                None if kind == "curve" => {
                    shape.geometry = Geometry::preset("curvedConnector3");
                }
                None => shape.geometry = Geometry::preset("bentConnector3"),
            }
        }
        self.dress(canvas, &mut shape, node, None);
        let has_text = part.children(node, "text:p");
        if has_text
            .into_iter()
            .any(|own| !part.text(own).trim().is_empty())
        {
            self.notice(Phrase::new(
                "Надписи на линиях не перенесены",
                "Text on lines was not carried over",
            ));
        }
        shape
    }

    /// Ломаная, многоугольник или свободный контур.
    fn outline(&mut self, canvas: &mut Canvas<'_>, node: NodeId, name: &str) -> Option<Shape> {
        let place = canvas.place;
        let part = place.part;
        let segments = match name {
            "path" => path(&part.attribute(node, "svg:d")?),
            _ => polygon(&part.attribute(node, "draw:points")?, name == "polygon"),
        };
        let view = part.attribute(node, "svg:viewBox")?;
        let view: Vec<f64> = view
            .split([' ', ','])
            .filter_map(|word| word.parse().ok())
            .collect();
        let mut view = <[f64; 4]>::try_from(view).ok()?;
        // У прямой черты одна из сторон нулевая.
        view[2] = view[2].max(1.0);
        view[3] = view[3].max(1.0);
        let is_closed = segments.contains(&ro_slides::shapes::Segment::Close);
        let shade = match is_closed {
            true => ro_slides::shapes::Shade::Normal,
            false => ro_slides::shapes::Shade::None,
        };
        let id = canvas.next();
        let mut shape = self.base(canvas, node, id, ShapeKind::Figure);
        shape.frame = self.place(place, node, (0, 0));
        shape.geometry = custom(&[(segments, shade, true)], view, None)?;
        self.dress(canvas, &mut shape, node, Some(node));
        Some(shape)
    }

    fn frame(&mut self, canvas: &mut Canvas<'_>, node: NodeId) -> Option<Shape> {
        let place = canvas.place;
        let part = place.part;
        let class = part
            .attribute(node, "presentation:class")
            .unwrap_or_default();
        let id = canvas.next();
        if let Some(own) = part.child(node, "table:table") {
            let mut shape = self.base(canvas, node, id, ShapeKind::Table);
            shape.frame = self.place(place, node, (0, 0));
            let table = self.table(place, own, shape.frame.width)?;
            shape.frame.width = table.widths.iter().sum();
            shape.frame.height = table.rows.iter().map(|row| row.height).sum();
            shape.table = Some(table);
            return Some(shape);
        }
        let object = part.child(node, "draw:object");
        let chart = object.and_then(|object| {
            let address = part.attribute(object, "xlink:href")?;
            let (inner, styles) = self.file.object(&address)?;
            // Ряды лежат в самой диаграмме, внешних ячеек у слайда нет.
            let chart = ro_odf_chart::read(&inner, &styles, &|_| None)?;
            ro_chart_book::embed(&chart, &Theme::default(), CHART_SIZE).ok()
        });
        if let Some(chart) = chart {
            let base = self.base(canvas, node, id, ShapeKind::Chart);
            let frame = self.place(place, node, (0, 0));
            return Some(Shape {
                id,
                description: base.description,
                link: base.link,
                ..Shape::new_chart(&base.name, frame, chart)
            });
        }
        if let Some(inner) = part.child(node, "draw:text-box") {
            let is_stub = part.flag(node, "presentation:placeholder");
            let mut shape = self.base(canvas, node, id, ShapeKind::Figure);
            shape.frame = self.place(place, node, (0, 0));
            shape.holder =
                holder(&class).filter(|key| !canvas.taken.iter().any(|known| known.matches(key)));
            // Место под таблицу или диаграмму, которое не заполнили.
            if is_stub && shape.holder.is_none() {
                return None;
            }
            canvas.taken.extend(shape.holder.clone());
            shape.is_text_box = shape.holder.is_none();
            let radius = part.attribute(inner, "draw:corner-radius");
            let size = (shape.frame.width, shape.frame.height);
            if let Some(radius) = radius.as_deref().and_then(emu).filter(|own| *own > 0) {
                shape.geometry = rounded(radius, size);
            }
            self.dress(canvas, &mut shape, node, Some(inner));
            return Some(shape);
        }
        let image = self.image(canvas, node, id);
        if let Some(own) = part.child(node, "draw:plugin") {
            if let Some(shape) = self.track(canvas, node, own, (id, image.clone())) {
                return Some(shape);
            }
            self.notice(Phrase::new(
                "Часть звука и видео не перенесена: записи лежат вне файла",
                "Some audio and video was not carried over: it is outside the file",
            ));
            return image;
        }
        let is_object = object.is_some() || part.child(node, "draw:object-ole").is_some();
        match &image {
            Some(_) if is_object => self.notice(OBJECTS),
            None if part.child(node, "draw:image").is_some() => self.notice(PICTURES),
            None if is_object => self.notice(LOST),
            _ => {}
        }
        image
    }

    fn image(&mut self, canvas: &mut Canvas<'_>, node: NodeId, id: ShapeId) -> Option<Shape> {
        let place = canvas.place;
        let part = place.part;
        let images: Vec<NodeId> = part.children(node, "draw:image").collect();
        let resource = images.iter().find_map(|image| self.picture(part, *image))?;
        let mut shape = self.base(canvas, node, id, ShapeKind::Picture);
        // Точек на дюйм по умолчанию 96.
        let data = self.deck.resource(&resource);
        let natural = data.and_then(raster::pixels).map_or((96.0, 96.0), |size| {
            (f64::from(size.0) * 0.75, f64::from(size.1) * 0.75)
        });
        let usual = |side: f64| (side * ro_slides::EMU_PER_POINT as f64).round() as i64;
        shape.frame = self.place(place, node, (usual(natural.0), usual(natural.1)));
        let props = self.cloth(place, node, 0).graphic;
        let get = |name: &str| props.get(name).map(String::as_str).unwrap_or_default();
        let [left, top, right, bottom] = crop(get("fo:clip"), natural);
        shape.crop = Crop {
            left,
            top,
            right,
            bottom,
        };
        let mirror = get("style:mirror");
        shape.frame.flips = (mirror.contains("horizontal"), mirror.contains("vertical"));
        shape.tone = Tone {
            opacity: share(get("draw:image-opacity"))
                .unwrap_or(100_000)
                .clamp(0, 100_000) as u32,
            ..Tone::default()
        };
        shape.resource = Some(resource);
        self.dress(canvas, &mut shape, node, None);
        Some(shape)
    }

    fn track(
        &mut self,
        canvas: &mut Canvas<'_>,
        node: NodeId,
        plugin: NodeId,
        (id, image): (ShapeId, Option<Shape>),
    ) -> Option<Shape> {
        let place = canvas.place;
        let (resource, is_video) = self.recording(place.part, plugin)?;
        let mut shape = image.unwrap_or_else(|| {
            let Media { extension, bytes } = Track::poster(is_video);
            let mut shape = self.base(canvas, node, id, ShapeKind::Picture);
            shape.frame = self.place(place, node, (0, 0));
            shape.resource = Some(self.store(Arc::clone(&bytes), extension));
            shape
        });
        shape.link = None;
        shape.track = Some(Track {
            is_video,
            resource,
            is_external: false,
            is_narration: false,
            playback: Playback::default(),
        });
        let play = Change::Command {
            name: "playFrom(0.0)".to_owned(),
        };
        canvas.effects.push(Effect {
            shape: id,
            class: EffectClass::Media,
            preset: 1,
            start: Start::Click,
            actions: vec![Action::new(play, 0, 1)],
            ..Effect::default()
        });
        Some(shape)
    }
}

/// Заполнитель по виду рамки. Номера совпадают с обычными макетами.
fn holder(class: &str) -> Option<HolderKey> {
    let (kind, index) = match class {
        "title" => ("title", None),
        "subtitle" => ("subTitle", Some(1)),
        "outline" | "text" => ("body", Some(1)),
        "date-time" => ("dt", Some(10)),
        "footer" => ("ftr", Some(11)),
        "page-number" => ("sldNum", Some(12)),
        _ => return None,
    };
    Some(HolderKey {
        kind: Some(kind.to_owned()),
        index,
    })
}

fn adjusted(name: &str, adjust: &[(&str, f64)]) -> Geometry {
    Geometry::Preset {
        name: name.to_owned(),
        adjust: adjust
            .iter()
            .map(|(name, value)| ((*name).to_owned(), value.round().clamp(-1e9, 1e9) as i64))
            .collect(),
    }
}

fn rounded(radius: i64, (width, height): (i64, i64)) -> Geometry {
    let share = radius as f64 / width.min(height).max(1) as f64 * 100_000.0;
    adjusted("roundRect", &[("adj", share.clamp(0.0, 50_000.0))])
}

fn cornered(place: Place<'_>, node: NodeId, size: (i64, i64)) -> Geometry {
    let radius = |name: &str| place.part.attribute(node, name).as_deref().and_then(emu);
    match radius("draw:corner-radius").or_else(|| radius("svg:rx")) {
        Some(radius @ 1..) => rounded(radius, size),
        _ => Geometry::default(),
    }
}

/// Эллипс целиком, сектор, сегмент или дуга. Углы в файле идут против часовой
/// стрелки, у Office — по часовой.
fn round(place: Place<'_>, node: NodeId) -> Geometry {
    let angle = |name: &str| {
        let own = place.part.attribute(node, name);
        // Здесь число без единицы — градусы.
        let own = own.map(|text| match text.trim().parse::<f64>() {
            Ok(own) => own,
            Err(_) => degrees(&text).unwrap_or(0.0),
        });
        turn(-own.unwrap_or(0.0)) as f64
    };
    let kind = place.part.attribute(node, "draw:kind").unwrap_or_default();
    let name = match kind.as_str() {
        "section" => "pie",
        "cut" => "chord",
        "arc" => "arc",
        _ => return Geometry::preset("ellipse"),
    };
    let (start, end) = (angle("draw:start-angle"), angle("draw:end-angle"));
    adjusted(name, &[("adj1", end), ("adj2", start)])
}

fn regular(place: Place<'_>, node: NodeId) -> Geometry {
    let part = place.part;
    let corners = part.number(node, "draw:corners").unwrap_or(3).clamp(3, 200);
    let sharpness = part.attribute(node, "draw:sharpness");
    let sharpness = sharpness.as_deref().and_then(share).unwrap_or(0);
    let depth = 1.0 - f64::from(sharpness.clamp(0, 100_000)) / 100_000.0;
    let is_star = part.flag(node, "draw:concave");
    let count = if is_star { corners * 2 } else { corners };
    let points = (0..count).map(|at| {
        let angle = std::f64::consts::TAU * at as f64 / count as f64;
        let reach = if is_star && at % 2 == 1 { depth } else { 1.0 };
        let x = 5000.0 + 5000.0 * reach * angle.sin();
        let y = 5000.0 - 5000.0 * reach * angle.cos();
        format!("{x},{y}")
    });
    let points: Vec<String> = points.collect();
    let segments = polygon(&points.join(" "), true);
    let shade = ro_slides::shapes::Shade::Normal;
    custom(
        &[(segments, shade, true)],
        [0.0, 0.0, 10_000.0, 10_000.0],
        None,
    )
    .unwrap_or_default()
}

/// Выноска: хвост ведёт в точку, заданную от угла фигуры.
fn caption(place: Place<'_>, node: NodeId, (width, height): (i64, i64)) -> Geometry {
    let part = place.part;
    let length = |name: &str| part.attribute(node, name).as_deref().and_then(emu);
    let share = |at: Option<i64>, side: i64| {
        let side = side.max(1) as f64;
        (at.unwrap_or(0) as f64 - side / 2.0) / side * 100_000.0
    };
    let tail = [
        ("adj1", share(length("draw:caption-point-x"), width)),
        ("adj2", share(length("draw:caption-point-y"), height)),
    ];
    match length("draw:corner-radius") {
        Some(1..) => adjusted("wedgeRoundRectCallout", &tail),
        _ => adjusted("wedgeRectCallout", &tail),
    }
}

/// Ломаный или кривой соединитель: рамка и контур по его пути. Путь начинается
/// в точке `from`.
fn bent(route: &str, from: (f64, f64)) -> Option<(Frame, Geometry)> {
    use ro_slides::shapes::{Segment, Shade};
    let segments = path(route);
    let Some(Segment::Move(x, y)) = segments.first().cloned() else {
        return None;
    };
    let mut bounds = (x, y, x, y);
    let mut add = |x: f64, y: f64| {
        bounds = (
            bounds.0.min(x),
            bounds.1.min(y),
            bounds.2.max(x),
            bounds.3.max(y),
        );
    };
    for segment in &segments {
        match segment {
            Segment::Move(x, y) | Segment::Line(x, y) => add(*x, *y),
            Segment::Cubic([a, b, c, d, x, y]) => {
                add(*a, *b);
                add(*c, *d);
                add(*x, *y);
            }
            Segment::Close => {}
        }
    }
    if segments.len() < 2 {
        return None;
    }
    let (left, top) = (bounds.0, bounds.1);
    let width = (bounds.2 - left).max(1.0);
    let height = (bounds.3 - top).max(1.0);
    let whole = |value: f64| value.round() as i64;
    let frame = Frame::new(
        whole(from.0 + (left - x) * FINE),
        whole(from.1 + (top - y) * FINE),
        whole(width * FINE),
        whole(height * FINE),
    );
    let geometry = custom(
        &[(segments, Shade::None, true)],
        [left, top, width, height],
        None,
    )?;
    Some((frame.limited(), geometry))
}
