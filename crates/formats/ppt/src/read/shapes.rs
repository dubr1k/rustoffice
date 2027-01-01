//! Фигуры страницы.

use ro_codecs::bytes::Bytes;
use ro_odraw::{Bounds, Record, Shape as Source, id, shapes};
use ro_shapes::{Backdrop, Effects, Fill, Line, Look};
use ro_slides::figures::{Anchor as Side, Flow as Turn};
use ro_slides::{
    Align, Anchor, BodyStyle, Flow, Frame, Group, HolderKey, Level, Own, Shape, ShapeId, ShapeKind,
    TextParagraph, TextRun, TextStyle,
};

use super::footers::Footer;
use super::levels::{self, Scheme, Step};
use super::paint::Palette;
use super::passage::{self, Passage};
use super::sheets::Sheet;
use super::{Reader, emu, holders};
use crate::ids;
use crate::lost::Loss;

/// Глубже настоящие группы не вкладывают.
const MAX_DEPTH: usize = 16;
/// Номер рамки рисунка среди готовых фигур.
const PICTURE_FRAME: u16 = 75;
/// Дальше единицы слайда не заходят: слайд не шире 56 дюймов.
const WIDEST: u32 = 100_000;
/// Полный оборот модели.
const TURN: f64 = 21_600_000.0;

/// Страница, фигуры которой читаются.
pub(super) struct Canvas<'a, 's> {
    pub sheet: &'s Sheet<'a>,
    pub scheme: &'s Scheme,
    pub footer: &'s Footer,
    /// Тексты заполнителей, записанные в документе.
    pub outline: &'s [Passage<'a>],
    /// Занятые заполнители: второй такой становится обычной фигурой.
    pub taken: Vec<HolderKey>,
    /// Номер слайда в показе.
    pub number: u32,
    /// Читается сам макет, наследовать ему не у кого.
    pub is_layout: bool,
    last: u32,
}

impl<'a, 's> Canvas<'a, 's> {
    pub fn new(sheet: &'s Sheet<'a>, footer: &'s Footer) -> Self {
        Self {
            sheet,
            scheme: &sheet.scheme,
            footer,
            outline: &[],
            taken: Vec::new(),
            number: 1,
            is_layout: false,
            last: 1,
        }
    }

    pub fn next(&mut self) -> ShapeId {
        self.last += 1;
        ShapeId(self.last)
    }
}

impl<'a> Reader<'a> {
    /// Фигуры страницы и её фон.
    pub(super) fn shapes(
        &mut self,
        page: &Record<'a>,
        canvas: &mut Canvas<'a, '_>,
    ) -> (Vec<Shape>, Option<Backdrop>) {
        let mut output = Vec::new();
        let drawing = page.child(ids::DRAWING);
        for shape in drawing.iter().flat_map(|own| shapes(own.data)) {
            if shape.is_background() {
                continue;
            }
            let frame = shape.anchor.and_then(anchor).unwrap_or_default();
            output.extend(self.shape(shape, frame, canvas, 0));
        }
        (output, self.background(page, canvas.scheme))
    }

    pub(super) fn background(&mut self, page: &Record<'a>, scheme: &Scheme) -> Option<Backdrop> {
        let drawing = page.child(ids::DRAWING)?;
        let shapes = shapes(drawing.data);
        let shape = shapes.iter().find(|shape| shape.is_background())?;
        let palette = self.palette(shape, scheme);
        let fill = shape.background(&palette);
        (fill != Fill::None).then_some(Backdrop { fill })
    }

    fn palette<'r>(&mut self, shape: &Source, scheme: &'r Scheme) -> Palette<'r> {
        let own = &shape.properties;
        let is_picture = matches!(own.number(id::FILL_KIND), Some(1..=3));
        Palette {
            scheme,
            picture: is_picture
                .then(|| self.resource(own, id::FILL_PICTURE))
                .flatten(),
        }
    }

    fn shape(
        &mut self,
        mut own: Source<'a>,
        place: Frame,
        canvas: &mut Canvas<'a, '_>,
        depth: usize,
    ) -> Option<Shape> {
        if depth > MAX_DEPTH {
            self.lost.add(Loss::Damaged);
            return None;
        }
        let data = own.data;
        let kind = holders::kind(&own);
        let key = kind.and_then(holders::key);
        let key = key.filter(|key| !canvas.taken.iter().any(|known| known.matches(key)));
        // Своё оформление заполнителя дополняет образец.
        let master = own.properties.number(id::MASTER);
        let master = master.and_then(|id| canvas.sheet.properties.get(&id));
        let from = master.or_else(|| {
            let key = key.as_ref()?;
            let mut known = canvas.sheet.holders.iter();
            known
                .find(|(known, _)| known.matches(key))
                .map(|own| &own.1)
        });
        if let Some(from) = from {
            own.properties.inherit(from);
        }
        self.notice(data.as_ref());
        let link = data.and_then(|data| {
            let mut own = data.children();
            own.find(|own| own.kind == ids::ACTION && own.instance == 0)
        });
        let link = link.and_then(|own| self.link(&own));
        let id = canvas.next();
        let mut frame = place;
        frame.rotation = (own.rotation() / 360.0 * TURN).round() as i64;
        frame.flips = own.flips();
        if own.is_sideways() {
            frame = upright(frame);
        }
        if own.is_group() {
            let group = self.group(&own, canvas, depth)?;
            let mut shape = Shape {
                id,
                name: name(&own, "Group", id),
                description: own.properties.text(id::DESCRIPTION).unwrap_or_default(),
                kind: ShapeKind::Group,
                own: framed(),
                frame: frame.limited(),
                link,
                ..Shape::default()
            };
            if own
                .properties
                .number(ids::TABLE)
                .is_some_and(|bits| bits & 1 != 0)
            {
                if group.shapes.len() == own.children.len()
                    && own
                        .children
                        .iter()
                        .zip(&group.shapes)
                        .all(|(source, child)| {
                            !source.is_hidden()
                                && !source.is_deleted()
                                && !source.is_object()
                                && (child.kind != ShapeKind::Line || source.text.is_none())
                        })
                    && let Some(data) = own.properties.data(ids::ROW_HEIGHTS)
                    && let Some(table) = super::table::restore(&group, shape.frame, data)
                {
                    shape.kind = ShapeKind::Table;
                    shape.table = Some(table);
                    return Some(shape);
                }
                self.lost.add(Loss::Table);
            }
            shape.group = Some(group);
            return Some(shape);
        }
        let mut shape = Shape {
            id,
            description: own.properties.text(id::DESCRIPTION).unwrap_or_default(),
            link,
            own: Own {
                frame: true,
                fill: true,
                line: true,
                effects: true,
                solid: false,
            },
            ..Shape::default()
        };
        let palette = self.palette(&own, canvas.scheme);
        if own
            .properties
            .number(id::PICTURE)
            .is_some_and(|own| own > 0)
        {
            let Some(resource) = self.resource(&own.properties, id::PICTURE) else {
                self.lost.add(Loss::Picture);
                return None;
            };
            shape.name = name(&own, "Picture", id);
            shape.kind = ShapeKind::Picture;
            shape.frame = frame.limited();
            shape.crop = own.crop();
            shape.resource = Some(resource);
            shape.look = Look {
                fill: Fill::None,
                ..own.look(&palette)
            };
            return Some(shape);
        }
        if own.kind == PICTURE_FRAME {
            self.lost.add(Loss::Picture);
            return None;
        }
        let size = (frame.width as f64, frame.height as f64);
        let figure = own.figure(size, &palette);
        frame.flips = figure.flips;
        shape.frame = frame.limited();
        shape.geometry = figure.geometry;
        shape.look = figure.look;
        if figure.is_line || shape.geometry.is_open() {
            shape.name = name(&own, "Line", id);
            shape.kind = ShapeKind::Line;
            shape.look.fill = Fill::None;
            shape.own.fill = false;
            return Some(shape);
        }
        shape.name = name(&own, "Shape", id);
        let source = own.body();
        shape.body = body(&own, &source);
        if let Some(art) = figure.body {
            shape.is_text_box = true;
            shape.look.effects = Effects::default();
            shape.look.line = Line::default();
            shape.text = Some(art_text(&art));
            return Some(shape);
        }
        let passage = own
            .text
            .map(|record| passage::inside(&record, canvas.outline));
        // Обычная фигура без указаний залита и обведена, а текст прозрачен, пока
        // ему не выбрали цвет не из схемы.
        let is_content = passage
            .as_ref()
            .is_some_and(|own| own.kind != passage::OTHER);
        if kind.is_some() || is_content || own.is_text_box() {
            let is_unset = |flags, bit, color| {
                let color = own.properties.number(color);
                own.properties.flag(flags, bit).is_none()
                    && color.is_none_or(|color| color >> 24 & 0x08 != 0)
            };
            if is_unset(id::FILL_FLAGS, 4, id::FILL_COLOR) {
                shape.look.fill = Fill::None;
            }
            if is_unset(id::LINE_FLAGS, 3, id::LINE_COLOR) {
                shape.look.line = Line::default();
            }
        }
        // Пустое место под рисунок, таблицу или диаграмму в показе не видно.
        let is_empty = passage.as_ref().is_none_or(|own| own.units.is_empty());
        if kind.is_some() && key.is_none() && is_empty {
            canvas.last -= 1;
            return None;
        }
        shape.is_text_box = own.is_text_box() && key.is_none();
        if passage.is_some() || key.is_some() {
            let passage = passage.unwrap_or_else(|| Passage::new(usual_kind(key.as_ref())));
            let ruler = levels::ruler(passage.ruler);
            let steps = levels::over(&ruler, canvas.sheet.steps(passage.kind));
            let own: Vec<Level> = steps.iter().map(Step::level).collect();
            let known = key.as_ref().filter(|_| !canvas.is_layout).and_then(|key| {
                let shapes = &canvas.sheet.layout.page.shapes;
                shapes
                    .iter()
                    .find(|shape| shape.holder.as_ref().is_some_and(|own| own.matches(key)))
            });
            if known.is_none_or(|known| known.body.levels != own) {
                shape.body.levels = own;
            }
            shape.text = Some(self.paragraphs(&passage, &steps, canvas, data.as_ref()));
        }
        canvas.taken.extend(key.clone());
        shape.holder = key;
        Some(shape)
    }

    /// Замечает у фигуры то, чего модель не хранит.
    fn notice(&mut self, data: Option<&Record>) {
        let Some(data) = data else {
            return;
        };
        for own in data.children() {
            match own.kind {
                ids::OBJECT_REF => self.lost.add(Loss::Object),
                ids::ANIMATION => self.lost.add(Loss::Animation),
                _ => {}
            }
        }
    }

    fn group(
        &mut self,
        own: &Source<'a>,
        canvas: &mut Canvas<'a, '_>,
        depth: usize,
    ) -> Option<Group> {
        let space = own.space.unwrap_or_default();
        // Новые версии PowerPoint пишут пространство группы сразу в EMU.
        // Умноженные ещё раз, такие числа вышли бы за пределы файла.
        let sides = [space.left, space.top, space.right, space.bottom];
        let is_fine = sides.iter().any(|side| side.unsigned_abs() > WIDEST);
        let bounds = |own: &Bounds| match is_fine {
            true => framed_by(own, i64::from),
            false => bounds(own),
        };
        let space = bounds(&space);
        let mut shapes = Vec::new();
        for child in own.children.iter().cloned() {
            // Часть программ пишет частям группы место на слайде вместо места в
            // группе. Её координаты у них те же, что у слайда.
            let place = child.place.as_ref().map(&bounds);
            let place = place.or_else(|| child.anchor.and_then(anchor));
            let place = place.unwrap_or_default();
            shapes.extend(self.shape(child, place, canvas, depth + 1));
        }
        (!shapes.is_empty()).then_some(Group { space, shapes })
    }
}

fn framed() -> Own {
    Own {
        frame: true,
        ..Own::default()
    }
}

fn usual_kind(key: Option<&HolderKey>) -> u16 {
    match key.map(HolderKey::family) {
        Some("title") => 0,
        Some("body") => 1,
        _ => passage::OTHER,
    }
}

fn name(own: &Source, kind: &str, id: ShapeId) -> String {
    let own = own.properties.text(id::NAME);
    own.unwrap_or_else(|| format!("{kind} {}", id.0 - 1))
}

/// Место фигуры: верх, лево, право и низ в коротких или длинных числах.
fn anchor(data: &[u8]) -> Option<Frame> {
    let mut input = Bytes::new(data);
    let mut side = || match data.len() {
        0..16 => input.i16().map(i32::from),
        _ => input.i32(),
    };
    let (top, left, right, bottom) = (side()?, side()?, side()?, side()?);
    Some(bounds(&Bounds {
        left,
        top,
        right,
        bottom,
    }))
}

fn bounds(own: &Bounds) -> Frame {
    framed_by(own, emu)
}

fn framed_by(own: &Bounds, unit: impl Fn(i32) -> i64) -> Frame {
    let (x, y) = (unit(own.left), unit(own.top));
    let side = |start: i64, end: i32| (unit(end) - start).max(0);
    Frame::new(x, y, side(x, own.right), side(y, own.bottom))
}

/// Рамка до поворота: у стоящей на боку записана повёрнутая.
fn upright(own: Frame) -> Frame {
    Frame {
        x: own.x + (own.width - own.height) / 2,
        y: own.y + (own.height - own.width) / 2,
        width: own.height,
        height: own.width,
        ..own
    }
}

fn body(own: &Source, source: &ro_slides::figures::Body) -> BodyStyle {
    BodyStyle {
        anchor: Some(match source.anchor {
            Side::Top => Anchor::Top,
            Side::Middle => Anchor::Middle,
            Side::Bottom => Anchor::Bottom,
        }),
        insets: source.insets.map(|own| Some(own.clamp(0, 51_206_400))),
        flow: Some(match source.flow {
            Turn::Horizontal => Flow::Horizontal,
            Turn::Down => Flow::Down,
            Turn::Up => Flow::Up,
        }),
        wraps: Some(source.wraps),
        // Фигура растёт вместе с текстом.
        grows: own.properties.flag(id::TEXT_FLAGS, 1) == Some(true),
        ..BodyStyle::default()
    }
}

/// Текст объекта WordArt обычными абзацами.
fn art_text(source: &ro_slides::figures::Body) -> Vec<TextParagraph> {
    let lines = source.paragraphs.iter().map(|line| {
        let runs = line.runs.iter().map(|run| TextRun {
            text: run.text.clone(),
            style: TextStyle {
                centipoints: Some(run.style.size),
                color: run.style.color.clone(),
                font: run.style.font.clone(),
                ..TextStyle::default()
            },
            ..TextRun::default()
        });
        TextParagraph {
            runs: runs.collect(),
            align: Some(Align::Center),
            bullet: Some(None),
            ..TextParagraph::default()
        }
    });
    lines.collect()
}
