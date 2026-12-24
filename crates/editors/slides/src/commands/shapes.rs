//! Фигуры: добавление, порядок, вид.

use std::collections::BTreeMap;

use ro_i18n::Phrase;
use ro_session::Lane;
use ro_shapes::{Arrow, ArrowKind, Color, ColorChange, Geometry, Line, Look, Slot};

use super::pages::next_key;
use super::text::plain;
use crate::{
    Align, Anchor, BodyStyle, EMU_PER_POINT, EditError, Frame, Level, Media, Operation, Own,
    Presentation, Selection, Shape, ShapeId, ShapeKind, SlideId, SlidesTransaction, TextParagraph,
};

/// Куда перенести фигуру среди слоёв.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Order {
    Front,
    Forward,
    Backward,
    Back,
}

/// К какому краю или середине выровнять фигуры.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Edge {
    Left,
    Center,
    Right,
    Top,
    Middle,
    Bottom,
}

/// Сдвиг копии относительно оригинала.
const STEP: i64 = 18 * EMU_PER_POINT;

impl Shape {
    /// Новая фигура в цветах темы: акцентная заливка и светлый текст посередине.
    pub fn figure(geometry: Geometry, name: &str, frame: Frame) -> Self {
        let accent = Color::theme(Slot::Accent1);
        let edge = accent.clone().with(ColorChange::LightScale, 50_000);
        let is_open = geometry.is_open();
        let line = match is_open {
            true => Line::solid(accent.clone(), 19_050),
            false => Line::solid(edge, 12_700),
        };
        let look = Look {
            fill: match is_open {
                true => ro_shapes::Fill::None,
                false => ro_shapes::Fill::Solid(accent),
            },
            line,
            ..Look::default()
        };
        Self {
            name: name.to_owned(),
            kind: match is_open {
                true => ShapeKind::Line,
                false => ShapeKind::Figure,
            },
            geometry,
            frame,
            own: Own {
                frame: true,
                fill: true,
                line: true,
                ..Own::default()
            },
            look,
            text: (!is_open).then(|| {
                vec![TextParagraph {
                    align: Some(Align::Center),
                    ..TextParagraph::plain("")
                }]
            }),
            body: BodyStyle {
                color: (!is_open).then(|| Color::theme(Slot::Light1)),
                anchor: Some(Anchor::Middle),
                ..BodyStyle::default()
            },
            ..Self::default()
        }
    }

    /// Линия со стрелкой в конце.
    pub fn arrow(name: &str, frame: Frame) -> Self {
        let mut shape = Self::figure(Geometry::preset("straightConnector1"), name, frame);
        shape.look.line.tail = Some(Arrow::new(ArrowKind::Triangle));
        shape
    }

    /// Надпись без заливки и контура. Высота следует за текстом.
    pub fn text_box(name: &str, frame: Frame, text: &str) -> Self {
        Self {
            name: name.to_owned(),
            frame,
            own: Own {
                frame: true,
                fill: true,
                ..Own::default()
            },
            is_text_box: true,
            text: Some(text.split('\n').map(TextParagraph::plain).collect()),
            body: BodyStyle {
                wraps: Some(true),
                grows: true,
                levels: vec![Level::default()],
                ..BodyStyle::default()
            },
            ..Self::default()
        }
    }

    pub fn picture(name: &str, frame: Frame, resource: String, description: &str) -> Self {
        Self {
            name: name.to_owned(),
            description: description.to_owned(),
            kind: ShapeKind::Picture,
            frame,
            own: Own {
                frame: true,
                ..Own::default()
            },
            resource: Some(resource),
            ..Self::default()
        }
    }
}

impl Presentation {
    pub fn move_shape(
        &self,
        slide: SlideId,
        shape: ShapeId,
        dx: i64,
        dy: i64,
    ) -> Result<SlidesTransaction, EditError> {
        let frame = self.shape(slide, shape)?.frame.offset(dx, dy);
        self.set_frame(slide, shape, frame)
    }

    pub fn set_frame(
        &self,
        slide: SlideId,
        shape: ShapeId,
        frame: Frame,
    ) -> Result<SlidesTransaction, EditError> {
        self.shape(slide, shape)?;
        Ok(SlidesTransaction::single(
            Phrase::new("Положение фигуры", "Move shape"),
            Operation::SetFrame {
                slide,
                shape,
                frame,
                own: true,
            },
        )
        .select(Selection::shape(slide, shape)))
    }

    /// Кладёт фигуру поверх остальных. Номер и наследуемые свойства она
    /// получает здесь.
    pub fn add_shape(
        &self,
        slide: SlideId,
        mut shape: Shape,
    ) -> Result<SlidesTransaction, EditError> {
        let target = self.slide(slide)?;
        shape.id = target.free_id(self.lane);
        renumber(&mut shape);
        shape.name = plain(&shape.name);
        shape.description = plain(&shape.description);
        shape.inherit(&self.inherited_on(target, shape.holder.as_ref()));
        let id = shape.id;
        Ok(SlidesTransaction::single(
            Phrase::new("Новая фигура", "New shape"),
            Operation::InsertShapes {
                slide,
                at: target.shapes.len(),
                shapes: vec![shape],
            },
        )
        .select(Selection::shape(slide, id)))
    }

    /// Добавляет файл изображения и фигуру с ним. Одинаковые файлы хранятся
    /// один раз.
    pub fn add_picture(
        &self,
        slide: SlideId,
        name: &str,
        frame: Frame,
        media: Media,
        description: &str,
    ) -> Result<SlidesTransaction, EditError> {
        let (resource, added) = media_name(&self.media, &media, self.lane);
        let shape = Shape::picture(name, frame, resource.clone(), description);
        let mut edit = self.add_shape(slide, shape)?;
        edit.label = Phrase::new("Новое изображение", "New picture");
        if added {
            let add = Operation::AddMedia {
                name: resource,
                media,
            };
            edit.operations.insert(0, add);
        }
        Ok(edit)
    }

    /// Рамка изображения размером `width` × `height` точек: целиком в области
    /// или посередине слайда. `orientation` — поворот снимка из EXIF.
    pub fn picture_frame(
        &self,
        (width, height): (u32, u32),
        orientation: u8,
        area: Option<Frame>,
    ) -> Frame {
        // Точка экрана — три четверти пункта.
        let side = |pixels: u32| i64::from(pixels.max(1)) * EMU_PER_POINT * 3 / 4;
        let (width, height) = (side(width), side(height));
        let shown = match area {
            Some(area) => {
                let scale =
                    (area.width as f64 / width as f64).min(area.height as f64 / height as f64);
                let part = |value: i64| (value as f64 * scale).round() as i64;
                let (width, height) = (part(width), part(height));
                Frame::new(
                    area.x + (area.width - width) / 2,
                    area.y + (area.height - height) / 2,
                    width,
                    height,
                )
            }
            None => self.middle(width, height),
        };
        let (quarters, mirrored) = match orientation {
            2 => (0, true),
            3 => (2, false),
            4 => (2, true),
            5 => (3, true),
            6 => (1, false),
            7 => (1, true),
            8 => (3, false),
            _ => (0, false),
        };
        let mut frame = shown;
        if quarters % 2 == 1 {
            // Повёрнутая рамка записывается до поворота, середина та же.
            frame = Frame::new(
                shown.x + (shown.width - shown.height) / 2,
                shown.y + (shown.height - shown.width) / 2,
                shown.height,
                shown.width,
            );
        }
        frame.rotation = quarters * 5_400_000;
        frame.flips.0 = mirrored;
        frame
    }

    pub fn remove_shape(
        &self,
        slide: SlideId,
        shape: ShapeId,
    ) -> Result<SlidesTransaction, EditError> {
        self.remove_shapes(slide, &[shape])
    }

    pub fn remove_shapes(
        &self,
        slide: SlideId,
        shapes: &[ShapeId],
    ) -> Result<SlidesTransaction, EditError> {
        let mut layers = Vec::with_capacity(shapes.len());
        for shape in shapes {
            layers.push(self.layer(slide, *shape)?);
        }
        layers.sort_unstable();
        layers.dedup();
        // Сверху вниз: номера нижних слоёв при этом не меняются.
        let steps = layers.into_iter().rev().map(|at| Operation::RemoveShapes {
            slide,
            at,
            count: 1,
        });
        let label = Phrase::new("Удаление фигуры", "Delete shape");
        let steps = self.keep_places(slide, steps.collect());
        Ok(SlidesTransaction::new(label, steps).select(Selection::slide(slide)))
    }

    /// Сдвигает несколько фигур на одно расстояние.
    pub fn move_shapes(
        &self,
        slide: SlideId,
        shapes: &[ShapeId],
        (dx, dy): (i64, i64),
    ) -> Result<SlidesTransaction, EditError> {
        let moved = |frame: Frame| frame.offset(dx, dy);
        self.place_shapes(slide, shapes, |_, frame| moved(frame))
    }

    fn place_shapes(
        &self,
        slide: SlideId,
        shapes: &[ShapeId],
        place: impl Fn(ShapeId, Frame) -> Frame,
    ) -> Result<SlidesTransaction, EditError> {
        let mut operations = Vec::with_capacity(shapes.len());
        for shape in shapes {
            let known = self.shape(slide, *shape)?.frame;
            let frame = place(*shape, known);
            if frame != known {
                operations.push(Operation::SetFrame {
                    slide,
                    shape: *shape,
                    frame,
                    own: true,
                });
            }
        }
        let label = Phrase::new("Положение фигуры", "Move shape");
        let selection = Selection::many(slide, shapes.to_vec());
        Ok(SlidesTransaction::new(label, operations).select(selection))
    }

    /// Выравнивает фигуры друг по другу, а одну — по слайду.
    pub fn align_shapes(
        &self,
        slide: SlideId,
        shapes: &[ShapeId],
        edge: Edge,
    ) -> Result<SlidesTransaction, EditError> {
        let known = self.slide(slide)?;
        let chosen: Vec<Shape> = known
            .shapes
            .iter()
            .filter(|shape| shapes.contains(&shape.id))
            .cloned()
            .collect();
        let area = match chosen.len() {
            0 | 1 => Frame::new(0, 0, self.width, self.height),
            _ => bounds(&chosen),
        };
        self.place_shapes(slide, shapes, |_, frame| {
            let [left, top, right, bottom] = frame.covered();
            let (dx, dy) = match edge {
                Edge::Left => (area.x - left, 0),
                Edge::Center => (area.x + area.width / 2 - (left + right) / 2, 0),
                Edge::Right => (area.x + area.width - right, 0),
                Edge::Top => (0, area.y - top),
                Edge::Middle => (0, area.y + area.height / 2 - (top + bottom) / 2),
                Edge::Bottom => (0, area.y + area.height - bottom),
            };
            frame.offset(dx, dy)
        })
    }

    /// Делает равными промежутки между фигурами. Крайние остаются на месте.
    pub fn distribute_shapes(
        &self,
        slide: SlideId,
        shapes: &[ShapeId],
        is_horizontal: bool,
    ) -> Result<SlidesTransaction, EditError> {
        let mut sides = Vec::with_capacity(shapes.len());
        for shape in shapes {
            let [left, top, right, bottom] = self.shape(slide, *shape)?.frame.covered();
            sides.push(match is_horizontal {
                true => (left, right, *shape),
                false => (top, bottom, *shape),
            });
        }
        sides.sort_unstable();
        let mut places = std::collections::HashMap::new();
        if let ([first, .., last], true) = (sides.as_slice(), sides.len() > 2) {
            let taken: i64 = sides.iter().map(|(start, end, _)| end - start).sum();
            let gap = (last.1 - first.0 - taken) as f64 / (sides.len() - 1) as f64;
            let mut at = first.0 as f64;
            for (start, end, shape) in &sides {
                places.insert(*shape, at.round() as i64 - start);
                at += (end - start) as f64 + gap;
            }
        }
        self.place_shapes(slide, shapes, |shape, frame| {
            let shift = places.get(&shape).copied().unwrap_or(0);
            match is_horizontal {
                true => frame.offset(shift, 0),
                false => frame.offset(0, shift),
            }
        })
    }

    /// Кладёт копии фигур на слайд. Копия на том же слайде сдвигается, чтобы
    /// не закрыть оригинал.
    pub fn paste_shapes(
        &self,
        slide: SlideId,
        shapes: &[Shape],
    ) -> Result<SlidesTransaction, EditError> {
        let target = self.slide(slide)?;
        let mut next = target.free_id(self.lane).0;
        let mut output = Vec::with_capacity(shapes.len());
        for shape in shapes {
            let mut copy = shape.clone();
            while target.shapes.iter().any(|known| known.frame == copy.frame) {
                copy.frame = copy.frame.offset(STEP, STEP);
                copy.own.frame = true;
            }
            copy.id = ShapeId(next);
            next = renumber(&mut copy);
            // Второго заголовка на слайде не бывает: копия становится надписью.
            let taken = target.shapes.iter().chain(&output);
            let is_taken = |known: &Shape| known.holder == copy.holder;
            if let Some(key) = copy.holder.clone()
                && taken.clone().any(is_taken)
            {
                // На макете копия заполнителя — ещё один заполнитель.
                match next_key(target, &output, &key) {
                    Some(key) => copy.holder = Some(key),
                    None => copy.detach_from_layout(),
                }
            }
            copy.inherit(&self.inherited_on(target, copy.holder.as_ref()));
            output.push(copy);
        }
        let ids = output.iter().map(|shape| shape.id).collect();
        let selection = Selection::many(slide, ids);
        Ok(SlidesTransaction::single(
            Phrase::new("Вставка фигуры", "Paste shape"),
            Operation::InsertShapes {
                slide,
                at: target.shapes.len(),
                shapes: output,
            },
        )
        .select(selection))
    }

    pub fn duplicate_shape(
        &self,
        slide: SlideId,
        shape: ShapeId,
    ) -> Result<SlidesTransaction, EditError> {
        let shape = self.shape(slide, shape)?.clone();
        let mut edit = self.paste_shapes(slide, &[shape])?;
        edit.label = Phrase::new("Копия фигуры", "Duplicate shape");
        Ok(edit)
    }

    /// Меняет порядок слоёв. Крайняя фигура остаётся на месте.
    pub fn reorder_shape(
        &self,
        slide: SlideId,
        shape: ShapeId,
        order: Order,
    ) -> Result<SlidesTransaction, EditError> {
        let from = self.layer(slide, shape)?;
        let last = self.slide(slide)?.shapes.len() - 1;
        let to = match order {
            Order::Front => last,
            Order::Forward => (from + 1).min(last),
            Order::Backward => from.saturating_sub(1),
            Order::Back => 0,
        };
        let step = Operation::MoveShape { slide, from, to };
        let label = Phrase::new("Порядок фигур", "Arrange shapes");
        let operations = if from == to { Vec::new() } else { vec![step] };
        Ok(SlidesTransaction::new(label, operations).select(Selection::shape(slide, shape)))
    }

    fn layer(&self, slide: SlideId, shape: ShapeId) -> Result<usize, EditError> {
        let shapes = &self.slide(slide)?.shapes;
        let found = shapes.iter().position(|known| known.id == shape);
        found.ok_or(EditError::UnknownShape(shape))
    }

    /// Меняет любые свойства фигуры, кроме номера.
    pub fn change_shape(
        &self,
        slide: SlideId,
        shape: ShapeId,
        label: Phrase,
        change: impl FnOnce(&mut Shape),
    ) -> Result<SlidesTransaction, EditError> {
        let page = self.slide(slide)?;
        let known = page.shape(shape)?;
        let mut output = known.clone();
        change(&mut output);
        output.id = shape;
        output.name = plain(&output.name);
        output.description = plain(&output.description);
        output.inherit(&self.inherited_on(page, output.holder.as_ref()));
        let operations = match output == *known {
            true => Vec::new(),
            false => vec![Operation::ReplaceShape {
                slide,
                shape: Box::new(output),
            }],
        };
        Ok(SlidesTransaction::new(label, operations).select(Selection::shape(slide, shape)))
    }

    /// Обрезка исходного рисунка в тысячных долях процента, без замены ресурса.
    pub fn crop_picture(
        &self,
        slide: SlideId,
        shape: ShapeId,
        sides: [i32; 4],
    ) -> Result<SlidesTransaction, EditError> {
        let known = self.shape(slide, shape)?;
        if known.kind != ShapeKind::Picture || known.track.is_some() {
            return Err(EditError::NoLook(known.name.clone()));
        }
        let [left, top, right, bottom] = sides;
        if sides.iter().any(|side| !(0..100_000).contains(side))
            || left + right >= 100_000
            || top + bottom >= 100_000
        {
            return Err(EditError::InvalidCrop);
        }
        self.change_shape(
            slide,
            shape,
            Phrase::new("Обрезка рисунка", "Crop picture"),
            |item| {
                item.crop = ro_shapes::Crop {
                    left,
                    top,
                    right,
                    bottom,
                };
            },
        )
    }

    /// Меняет заливку, линию или тень.
    pub fn set_look(
        &self,
        slide: SlideId,
        shape: ShapeId,
        change: impl FnOnce(&mut Look),
    ) -> Result<SlidesTransaction, EditError> {
        let label = Phrase::new("Вид фигуры", "Shape style");
        let known = self.shape(slide, shape)?;
        let mut look = known.look.clone();
        change(&mut look);
        // Таблица и диаграмма описывают свой вид сами, у группы нет контура.
        let is_allowed = match known.kind {
            ShapeKind::Table | ShapeKind::Chart | ShapeKind::Diagram | ShapeKind::Unknown => {
                look == known.look
            }
            ShapeKind::Group => look.line == known.look.line,
            ShapeKind::Figure | ShapeKind::Line | ShapeKind::Picture => true,
        };
        if !is_allowed {
            return Err(EditError::NoLook(known.name.clone()));
        }
        self.change_shape(slide, shape, label, |shape| {
            let before = std::mem::replace(&mut shape.look, look);
            shape.own.fill |= shape.look.fill != before.fill;
            shape.own.line |= shape.look.line != before.line;
            shape.own.effects |= shape.look.effects != before.effects;
            shape.own.solid |= shape.look.solid != before.solid;
        })
    }

    /// Собирает фигуры в группу на месте верхней из них.
    pub fn group_shapes(
        &self,
        slide: SlideId,
        shapes: &[ShapeId],
        name: &str,
    ) -> Result<SlidesTransaction, EditError> {
        let target = self.slide(slide)?;
        let mut layers = Vec::with_capacity(shapes.len());
        for shape in shapes {
            layers.push(self.layer(slide, *shape)?);
        }
        layers.sort_unstable();
        layers.dedup();
        let inner: Vec<Shape> = layers.iter().map(|at| target.shapes[*at].clone()).collect();
        let (Some(top), true) = (layers.last(), inner.len() > 1) else {
            return Err(EditError::UnknownPlace(0));
        };
        let frame = bounds(&inner);
        let id = target.free_id(self.lane);
        let group = Shape {
            id,
            name: name.to_owned(),
            kind: ShapeKind::Group,
            frame,
            own: Own {
                frame: true,
                ..Own::default()
            },
            group: Some(crate::Group {
                space: frame,
                shapes: inner,
            }),
            ..Shape::default()
        };
        let mut operations: Vec<Operation> = layers
            .iter()
            .rev()
            .map(|at| Operation::RemoveShapes {
                slide,
                at: *at,
                count: 1,
            })
            .collect();
        operations.push(Operation::InsertShapes {
            slide,
            at: top + 1 - layers.len(),
            shapes: vec![group],
        });
        let operations = self.keep_places(slide, operations);
        let label = Phrase::new("Группировка", "Group");
        Ok(SlidesTransaction::new(label, operations).select(Selection::shape(slide, id)))
    }

    /// Возвращает фигуры группы на слайд.
    pub fn ungroup_shape(
        &self,
        slide: SlideId,
        shape: ShapeId,
    ) -> Result<SlidesTransaction, EditError> {
        let at = self.layer(slide, shape)?;
        let known = self.shape(slide, shape)?;
        let group = known
            .group
            .as_ref()
            .ok_or_else(|| EditError::NoText(known.name.clone()))?;
        let inner: Vec<Shape> = group
            .shapes
            .iter()
            .map(|shape| shape.lifted(&group.space, &known.frame))
            .collect();
        let ids = inner.iter().map(|shape| shape.id).collect();
        let label = Phrase::new("Разгруппировка", "Ungroup");
        let operations = vec![
            Operation::RemoveShapes {
                slide,
                at,
                count: 1,
            },
            Operation::InsertShapes {
                slide,
                at,
                shapes: inner,
            },
        ];
        Ok(SlidesTransaction::new(label, operations).select(Selection::many(slide, ids)))
    }
}

impl Shape {
    /// Фигура группы на слайде: координаты `space` растянуты на рамку `frame`.
    pub fn lifted(&self, space: &Frame, frame: &Frame) -> Shape {
        let scale = |own: i64, whole: i64| match own {
            0 => 1.0,
            own => whole as f64 / own as f64,
        };
        let (sx, sy) = (
            scale(space.width, frame.width),
            scale(space.height, frame.height),
        );
        let mut output = self.clone();
        let place = |value: f64| value.round() as i64;
        let own = &self.frame;
        let (width, height) = (own.width as f64 * sx, own.height as f64 * sy);
        let mut x = frame.x as f64 + (own.x - space.x) as f64 * sx + width / 2.0;
        let mut y = frame.y as f64 + (own.y - space.y) as f64 * sy + height / 2.0;
        let center = (
            frame.x as f64 + frame.width as f64 / 2.0,
            frame.y as f64 + frame.height as f64 / 2.0,
        );
        let mut rotation = own.rotation;
        if frame.flips.0 {
            x = 2.0 * center.0 - x;
            rotation = -rotation;
        }
        if frame.flips.1 {
            y = 2.0 * center.1 - y;
            rotation = -rotation;
        }
        let (sin, cos) = (frame.rotation as f64 / 60_000.0).to_radians().sin_cos();
        let (dx, dy) = (x - center.0, y - center.1);
        let (x, y) = (
            center.0 + dx * cos - dy * sin,
            center.1 + dx * sin + dy * cos,
        );
        output.frame = Frame {
            x: place(x - width / 2.0),
            y: place(y - height / 2.0),
            width: place(width),
            height: place(height),
            rotation: (rotation + frame.rotation).rem_euclid(21_600_000),
            flips: (own.flips.0 ^ frame.flips.0, own.flips.1 ^ frame.flips.1),
        };
        output.own.frame = true;
        output
    }

    /// Закрепляет унаследованные свойства и отвязывает фигуру от макета.
    pub fn detach_from_layout(&mut self) {
        self.holder = None;
        self.own.frame = true;
        self.body.anchor = Some(self.anchor);
        self.body.insets = self.insets.map(Some);
        self.body.levels = self
            .levels
            .iter()
            .map(|level| Level {
                style: level.style.clone(),
                align: Some(level.align),
                bullet: Some(level.bullet.clone()),
                marker: level.marker.clone(),
                margin: Some(level.margin),
                indent: Some(level.indent),
                tabs: level.tabs.clone(),
                line: level.line,
                before: level.before,
                after: level.after,
            })
            .collect();
    }
}

/// Имя для файла: прежнее, если такие байты уже есть, иначе новое.
pub(super) fn media_name(
    all: &BTreeMap<String, Media>,
    media: &Media,
    lane: Lane,
) -> (String, bool) {
    if let Some((name, _)) = all.iter().find(|(_, known)| *known == media) {
        return (name.clone(), false);
    }
    let number = (lane.range().start.max(1)..).find(|number| {
        let start = format!("?{number}.");
        !all.keys().any(|name| name.starts_with(&start))
    });
    let number = number.unwrap_or_default();
    if ro_shapes::picture_extension(&media.bytes).is_none() {
        return (format!("?{number}.{}", media.extension), true);
    }
    // После отмены номер свободен, но окно ещё помнит текстуру по имени.
    // Сохраняем номер участника и разделяем разные картинки, как в Writer.
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hash = DefaultHasher::new();
    media.bytes.hash(&mut hash);
    (
        format!("?{number}.{:x}.{}", hash.finish(), media.extension),
        true,
    )
}

/// Даёт номера вложенным фигурам вслед за номером самой фигуры. Возвращает
/// следующий свободный.
fn renumber(shape: &mut Shape) -> u32 {
    let mut next = shape.id.0 + 1;
    for inner in shape.group.iter_mut().flat_map(|group| &mut group.shapes) {
        inner.id = ShapeId(next);
        next = renumber(inner);
    }
    next
}

/// Общая рамка с учётом поворота на четверть.
fn bounds(shapes: &[Shape]) -> Frame {
    let mut output: Option<[i64; 4]> = None;
    for shape in shapes {
        let [left, top, right, bottom] = shape.frame.covered();
        output = Some(match output {
            Some([a, b, c, d]) => [a.min(left), b.min(top), c.max(right), d.max(bottom)],
            None => [left, top, right, bottom],
        });
    }
    let [left, top, right, bottom] = output.unwrap_or_default();
    Frame::new(left, top, right - left, bottom - top)
}
