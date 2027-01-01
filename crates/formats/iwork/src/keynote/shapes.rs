//! Объекты слайда и шаблона.

use ro_slides::shapes::{Fill, Look, Theme, Tone};
use ro_slides::{
    Action, Anchor, BodyStyle, Change, Comment, Effect, EffectClass, Flow, Frame, Group, HolderKey,
    Own, Playback, Shape, ShapeId, ShapeKind, Start, Track,
};

use super::{Holder, Reader, link, table, words};
use crate::chart;
use crate::draw::{self, Item, Kind, Place};
use crate::lost::Loss;
use crate::paint::{Keeper, emu};
use crate::remarks;
use crate::text::Letters;

/// Кегль надписей диаграммы в сотых долях пункта.
const CHART_SIZE: u32 = 1200;

/// Страница, фигуры которой собираются.
pub struct Canvas {
    /// Номер слайда в показе.
    pub number: u32,
    /// Слайд, а не макет: только его текст правят на месте.
    pub is_slide: bool,
    pub shapes: Vec<Shape>,
    pub comments: Vec<Comment>,
    pub effects: Vec<Effect>,
    last: u32,
}

impl Canvas {
    pub fn new(number: u32) -> Self {
        Self {
            number,
            is_slide: false,
            shapes: Vec::new(),
            comments: Vec::new(),
            effects: Vec::new(),
            last: 1,
        }
    }

    fn next(&mut self) -> ShapeId {
        self.last += 1;
        ShapeId(self.last)
    }
}

/// Назначение заполнителя Keynote.
pub fn holder(kind: u64) -> Option<HolderKey> {
    let (kind, index) = match kind {
        1 => ("sldNum", Some(12)),
        2 => ("title", None),
        3 => ("body", Some(1)),
        _ => return None,
    };
    Some(HolderKey {
        kind: Some(kind.to_owned()),
        index,
    })
}

fn frame(own: &Place) -> Frame {
    Frame {
        rotation: (own.turn * 60_000.0).round() as i64,
        flips: own.flips,
        ..Frame::new(emu(own.x), emu(own.y), emu(own.width), emu(own.height))
    }
    .limited()
}

fn named(kind: &str, id: ShapeId) -> String {
    format!("{kind} {}", id.0 - 1)
}

impl Reader<'_, '_> {
    /// Ставит объект на страницу. `key` — его роль, если это заполнитель.
    pub fn put(&mut self, canvas: &mut Canvas, item: &Item, key: Option<HolderKey>) {
        if let Some(mut shape) = self.shape(canvas, item) {
            if key.is_some() {
                shape.is_text_box = false;
                shape.holder = key;
            }
            canvas.shapes.push(shape);
        }
    }

    fn shape(&mut self, canvas: &mut Canvas, item: &Item) -> Option<Shape> {
        if let Kind::Remark(id) = item.kind {
            self.remark(
                canvas,
                id,
                None,
                Some((emu(item.place.x), emu(item.place.y))),
            );
            return None;
        }
        let id = canvas.next();
        if let Some(own) = item.comment {
            self.remark(canvas, own, Some(id), None);
        }
        let link = item.link.as_deref();
        let base = Shape {
            id,
            description: item.description.clone(),
            frame: frame(&item.place),
            link: link.and_then(|own| self::link(own, &mut self.store)),
            own: Own {
                frame: true,
                ..Own::default()
            },
            ..Shape::default()
        };
        let place = match &item.kind {
            Kind::Figure(own) => own.body.as_ref().map(|own| Holder::Story {
                storage: own.storage,
                shape: item.id,
            }),
            Kind::Table(own) => Some(Holder::Table(*own)),
            _ => None,
        };
        if let Some(own) = place.filter(|_| canvas.is_slide) {
            let slide = canvas.number as usize - 1;
            self.places.shapes.insert((slide, id), own);
        }
        match &item.kind {
            Kind::Figure(own) => Some(self.figure(canvas.number, base, own)),
            Kind::Picture(own) => {
                let resource = self.store.keep(own.data)?;
                Some(Shape {
                    name: named("Picture", id),
                    kind: ShapeKind::Picture,
                    geometry: own.geometry.clone(),
                    look: own.look.clone(),
                    own: dressed(),
                    crop: own.crop,
                    resource: Some(resource),
                    tone: Tone {
                        opacity: (own.opacity * 100_000.0).round() as u32,
                        ..Tone::default()
                    },
                    ..base
                })
            }
            Kind::Movie(own) => Some(self.movie(canvas, base, own)),
            Kind::Group(items) => {
                let inner = items.iter().filter_map(|own| self.shape(canvas, own));
                let shapes: Vec<Shape> = inner.collect();
                (!shapes.is_empty()).then(|| Shape {
                    name: named("Group", id),
                    kind: ShapeKind::Group,
                    // Места внутри группы отсчитаны от её угла.
                    group: Some(Group {
                        space: Frame::new(0, 0, base.frame.width, base.frame.height),
                        shapes,
                    }),
                    ..base
                })
            }
            Kind::Table(own) => {
                let number = canvas.number;
                let own = table::read(self.file, self.texts, &mut self.store, *own, number)?;
                let mut frame = base.frame;
                frame.width = own.widths.iter().sum();
                frame.height = own.rows.iter().map(|own| own.height).sum();
                Some(Shape {
                    name: named("Table", id),
                    kind: ShapeKind::Table,
                    frame: frame.limited(),
                    table: Some(own),
                    ..base
                })
            }
            Kind::Chart(own) => {
                let chart = chart::read(self.file, *own, &mut self.store)?;
                let own = ro_chart_book::embed(&chart, &Theme::default(), CHART_SIZE);
                let Ok(own) = own else {
                    self.store.lose(Loss::Objects);
                    return None;
                };
                Some(Shape {
                    id,
                    description: base.description,
                    ..Shape::new_chart(&named("Chart", id), base.frame, own)
                })
            }
            Kind::Remark(_) => None,
        }
    }

    fn figure(&mut self, number: u32, base: Shape, own: &draw::Figure) -> Shape {
        let id = base.id;
        let mut shape = Shape {
            name: named(if own.is_line { "Line" } else { "Shape" }, id),
            kind: match own.is_line {
                true => ShapeKind::Line,
                false => ShapeKind::Figure,
            },
            geometry: own.geometry.clone(),
            look: own.look.clone(),
            own: dressed(),
            is_text_box: own.is_text_box,
            ..base
        };
        if own.is_line {
            shape.look.fill = Fill::None;
            shape.own.fill = false;
        }
        if let Some(body) = &own.body {
            let lines = self.texts.read(Some(body.storage));
            let usual = Letters::default();
            let store = &mut self.store;
            shape.text = Some(words::paragraphs(self.file, &lines, &usual, number, store));
            shape.body = BodyStyle {
                anchor: Some(match body.anchor {
                    draw::Anchor::Top => Anchor::Top,
                    draw::Anchor::Middle => Anchor::Middle,
                    draw::Anchor::Bottom => Anchor::Bottom,
                }),
                insets: body.insets.map(|own| Some(emu(own))),
                flow: Some(match body.is_vertical {
                    true => Flow::Down,
                    false => Flow::Horizontal,
                }),
                wraps: Some(!body.grows.0),
                grows: body.grows.1,
                shrinks: Some(body.shrinks),
                ..BodyStyle::default()
            };
        }
        shape
    }

    /// Видео и звук. Картинка — кадр из файла или обычная заставка.
    fn movie(&mut self, canvas: &mut Canvas, base: Shape, own: &draw::Movie) -> Shape {
        let id = base.id;
        let recording = own.data.and_then(|data| self.store.recording(data));
        let is_video = recording.as_ref().map_or(!own.is_sound, |own| own.1);
        let poster = own.poster.and_then(|data| self.store.keep(data));
        let resource = poster.unwrap_or_else(|| self.store.poster(is_video));
        let mut shape = Shape {
            name: named(if is_video { "Video" } else { "Audio" }, id),
            kind: ShapeKind::Picture,
            resource: Some(resource),
            look: Look::default(),
            ..base
        };
        let Some((resource, _)) = recording else {
            self.store.lose(Loss::Media);
            return shape;
        };
        // Щелчок по записи занят её запуском.
        shape.link = None;
        shape.track = Some(Track {
            is_video,
            resource,
            is_external: false,
            is_narration: false,
            playback: Playback {
                volume: (own.volume * 100_000.0).round() as u32,
                loops: own.loops,
                ..Playback::default()
            },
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
        shape
    }

    fn remark(
        &mut self,
        canvas: &mut Canvas,
        id: u64,
        shape: Option<ShapeId>,
        at: Option<(i64, i64)>,
    ) {
        let thread = remarks::thread(self.file, id, &mut self.remarks);
        canvas
            .comments
            .extend(thread.map(|thread| Comment { thread, shape, at }));
    }
}

fn dressed() -> Own {
    Own {
        frame: true,
        fill: true,
        line: true,
        effects: true,
        solid: false,
    }
}
