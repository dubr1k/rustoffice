//! Проигрывание EMF по MS-EMF.
//!
//! Записи EMF+ не читаются: у файлов с двойной записью рядом лежит обычный EMF,
//! а файл только с EMF+ остаётся рамкой.

mod blit;
mod outline;
mod state;
mod text;

use crate::canvas::Canvas;
use crate::drawing::{Drawing, Matrix};
use crate::objects::Object;
use crate::reader::Reader;

const SIGNATURE: u32 = 0x464D_4520;
/// Больше объектов GDI процессу не даёт.
const MAX_OBJECTS: usize = 65_536;
/// Пункт в сотых долях миллиметра.
const POINT: f64 = 2540.0 / 72.0;

pub(crate) fn is_known(bytes: &[u8]) -> bool {
    Reader(bytes).u32(0) == Some(1) && Reader(bytes).u32(40) == Some(SIGNATURE)
}

pub(crate) struct Player {
    pub canvas: Canvas,
    pub objects: Vec<Option<Object>>,
    /// Из точек устройства в пункты рисунка.
    pub device: Matrix,
    /// Точек устройства в миллиметре по осям.
    pub density: [f64; 2],
}

pub(crate) fn read(bytes: &[u8]) -> Option<Drawing> {
    let header = Reader(bytes);
    let bounds = header.area(8)?;
    let mut frame = header.area(24)?;
    let pixels = header.point(72)?;
    let mut size = header.point(80)?;
    // Точный размер устройства в микрометрах есть в поздних заголовках.
    if header.u32(4)? >= 108
        && let Some(exact) = header.point(100)
        && exact.iter().all(|side| *side > 0.0)
    {
        size = exact.map(|side| side / 1000.0);
    }
    if pixels.iter().chain(&size).any(|side| *side <= 0.0) {
        return None;
    }
    let density = [pixels[0] / size[0], pixels[1] / size[1]];
    let is_empty = |[from, to]: [[f64; 2]; 2]| to[0] <= from[0] || to[1] <= from[1];
    if is_empty(frame) {
        frame = bounds.map(|[x, y]| [x / density[0] * 100.0, y / density[1] * 100.0]);
    }
    if is_empty(frame) {
        return None;
    }
    let unit = density.map(|density| 100.0 / density / POINT);
    let device = Matrix([
        unit[0],
        0.0,
        0.0,
        unit[1],
        -frame[0][0] / POINT,
        -frame[0][1] / POINT,
    ]);
    let mut player = Player {
        canvas: Canvas::default(),
        objects: Vec::new(),
        device,
        density,
    };
    player.canvas.state.page = device;
    let mut at = header.index(4)?;
    while let Some(record) = record(bytes, at) {
        let kind = record.u32(0)?;
        if kind == 14 || player.canvas.is_full() {
            break;
        }
        if player.play(kind, record).is_none() {
            player.canvas.miss();
        }
        at += record.0.len();
    }
    let side = |axis: usize| (frame[1][axis] - frame[0][axis]) / POINT;
    Some(player.canvas.finish((side(0), side(1))))
}

fn record(bytes: &[u8], at: usize) -> Option<Reader<'_>> {
    let size = Reader(bytes).index(at.checked_add(4)?)?;
    (size >= 8).then_some(())?;
    Reader(bytes).part(at, size).map(Reader)
}

impl Player {
    /// `None` — запись не разобрана.
    fn play(&mut self, kind: u32, record: Reader<'_>) -> Option<()> {
        match kind {
            // Подсказки печати, палитры, цветовые профили и комментарии.
            13 | 16 | 21 | 23 | 28 | 48..=52 | 58 | 65 | 70 | 98..=101 | 119 | 120 => Some(()),
            2..=8 | 15 | 27 | 41..=47 | 54..=64 | 66..=69 | 71..=74 | 85..=92 => {
                self.outline(kind, record)
            }
            76..=81 | 114 | 116 | 118 => self.blit(kind, record),
            82..=84 | 96 | 97 | 108 => self.text(kind, record),
            _ => self.change(kind, record),
        }
    }

    fn keep(&mut self, index: usize, object: Object) -> Option<()> {
        if index >= MAX_OBJECTS {
            return None;
        }
        if self.objects.len() <= index {
            self.objects.resize(index + 1, None);
        }
        *self.objects.get_mut(index)? = Some(object);
        Some(())
    }
}

/// Прямоугольники записанной области. `at` — начало её заголовка.
fn region(record: Reader<'_>, at: usize) -> Option<Vec<[[f64; 2]; 2]>> {
    let start = at.checked_add(record.index(at)?)?;
    let count = record.index(at + 8)?;
    let bytes = record.part(start, count.checked_mul(16)?)?;
    let areas = bytes
        .as_chunks::<16>()
        .0
        .iter()
        .map(|bytes| Reader(bytes).area(0));
    areas.collect()
}
