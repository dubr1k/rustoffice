//! Дерево фигур одного рисунка.

use ro_codecs::bytes::Bytes;

use crate::properties::TABLES;
use crate::{Properties, Record, Records};

pub(crate) const GROUP: u16 = 0xF003;
pub(crate) const SHAPE: u16 = 0xF004;
pub(crate) const DRAWING: u16 = 0xF002;
pub(crate) const ANCHOR_SPACE: u16 = 0xF009;
pub(crate) const HEAD: u16 = 0xF00A;
pub const TEXT: u16 = 0xF00D;
pub const CHILD_ANCHOR: u16 = 0xF00F;
pub const ANCHOR: u16 = 0xF010;
pub const DATA: u16 = 0xF011;

/// Глубже настоящие группы не вкладывают.
const MAX_DEPTH: usize = 32;

/// Прямоугольник в единицах группы или документа.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Bounds {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Bounds {
    pub fn read(input: &mut Bytes) -> Option<Self> {
        Some(Self {
            left: input.i32()?,
            top: input.i32()?,
            right: input.i32()?,
            bottom: input.i32()?,
        })
    }

    pub fn width(&self) -> f64 {
        f64::from(self.right) - f64::from(self.left)
    }

    pub fn height(&self) -> f64 {
        f64::from(self.bottom) - f64::from(self.top)
    }
}

#[derive(Debug, Clone, Default)]
pub struct Shape<'a> {
    /// Вид готовой фигуры.
    pub kind: u16,
    pub id: u32,
    flags: u32,
    pub properties: Properties<'a>,
    /// Место в группе.
    pub place: Option<Bounds>,
    /// Место в документе в записи формата-владельца.
    pub anchor: Option<&'a [u8]>,
    /// Связь с объектом документа.
    pub data: Option<Record<'a>>,
    pub text: Option<Record<'a>>,
    /// Прочие записи фигуры, известные только формату-владельцу.
    pub extra: Vec<Record<'a>>,
    /// У группы — её собственные координаты и состав.
    pub space: Option<Bounds>,
    pub children: Vec<Shape<'a>>,
}

impl Shape<'_> {
    pub fn is_group(&self) -> bool {
        self.space.is_some()
    }

    pub fn is_deleted(&self) -> bool {
        self.flags & 8 != 0
    }

    pub fn is_object(&self) -> bool {
        self.flags & 0x10 != 0
    }

    pub fn flips(&self) -> (bool, bool) {
        (self.flags & 0x40 != 0, self.flags & 0x80 != 0)
    }

    pub fn is_connector(&self) -> bool {
        self.flags & 0x100 != 0
    }

    pub fn is_background(&self) -> bool {
        self.flags & 0x400 != 0
    }

    pub fn is_hidden(&self) -> bool {
        self.properties.flag(crate::id::GROUP_FLAGS, 1) == Some(true)
    }

    /// Поворот по часовой стрелке в градусах.
    pub fn rotation(&self) -> f64 {
        let turn = self.properties.fraction(crate::id::ROTATION);
        turn.unwrap_or(0.0).rem_euclid(360.0)
    }
}

/// Фигуры верхнего уровня. `data` — контейнер рисунка целиком или его
/// содержимое. Фон страницы стоит отдельной фигурой.
pub fn shapes(data: &[u8]) -> Vec<Shape<'_>> {
    let mut output = Vec::new();
    for record in Records::new(data) {
        match record.kind {
            DRAWING => output.extend(shapes(record.data)),
            GROUP => {
                // Самая внешняя группа — сам рисунок.
                if let Some(group) = group(&record, 0) {
                    output.extend(group.children);
                }
            }
            SHAPE => output.extend(shape(&record)),
            _ => {}
        }
    }
    output
}

fn group<'a>(record: &Record<'a>, depth: usize) -> Option<Shape<'a>> {
    if depth > MAX_DEPTH {
        return None;
    }
    let mut output: Option<Shape> = None;
    for child in record.children() {
        let own = match child.kind {
            GROUP => group(&child, depth + 1),
            SHAPE => shape(&child),
            _ => None,
        };
        match (&mut output, own) {
            // Первая запись описывает саму группу.
            (None, Some(own)) => output = Some(own),
            (Some(group), Some(own)) => group.children.push(own),
            (_, None) => {}
        }
    }
    let mut group = output?;
    group.space.get_or_insert_default();
    Some(group)
}

fn shape<'a>(record: &Record<'a>) -> Option<Shape<'a>> {
    let mut output = Shape::default();
    let mut is_known = false;
    for child in record.children() {
        let mut input = child.input();
        match child.kind {
            HEAD => {
                output.kind = child.instance;
                output.id = input.u32()?;
                output.flags = input.u32()?;
                is_known = true;
            }
            ANCHOR_SPACE => output.space = Bounds::read(&mut input),
            CHILD_ANCHOR => output.place = Bounds::read(&mut input),
            ANCHOR => output.anchor = Some(child.data),
            DATA => output.data = Some(child),
            TEXT => output.text = Some(child),
            kind if TABLES.contains(&kind) => output.properties.add(&child),
            _ => output.extra.push(child),
        }
    }
    (is_known && !output.is_deleted()).then_some(output)
}
