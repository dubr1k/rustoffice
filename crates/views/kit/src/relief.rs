//! Эффекты, которые строятся по силуэту фигуры: свечение, мягкий край, скос.
//!
//! Точки — RGBA с умноженной прозрачностью, силуэт — непрозрачность точек.

use ro_shapes::Rgba;

/// Далёкая точка: ни одной нужной точки в растре нет.
const FAR: f32 = 1.0e12;

/// Насколько сильно свет меняет цвет грани.
const CONTRAST: f32 = 0.65;

/// Кладёт цвет под рисунок по маске непрозрачности.
pub(crate) fn beneath(pixels: &mut [u8], mask: &[u8], [r, g, b, alpha]: Rgba) {
    for (pixel, cover) in pixels.as_chunks_mut::<4>().0.iter_mut().zip(mask) {
        let below = f32::from(*cover) / 255.0 * f32::from(alpha) / 255.0;
        let free = 1.0 - f32::from(pixel[3]) / 255.0;
        for (part, own) in pixel.iter_mut().zip([r, g, b, 255]) {
            let added = f32::from(own) * below * free;
            *part = (f32::from(*part) + added).round().min(255.0) as u8;
        }
    }
}

/// Маска свечения: гаснет к расстоянию `radius` от силуэта.
pub(crate) fn halo(mask: &[u8], size: (u16, u16), radius: f32) -> Vec<u8> {
    let distances = distances(mask, size, false);
    let cover = distances.into_iter().map(|distance| {
        let left = (1.0 - distance / radius.max(0.5)).clamp(0.0, 1.0);
        // Плавное начало и конец без видимой каймы.
        (left * left * (3.0 - 2.0 * left) * 255.0).round() as u8
    });
    cover.collect()
}

/// Маска обводки вокруг силуэта.
pub(crate) fn rim(mask: &[u8], size: (u16, u16), width: f32) -> Vec<u8> {
    let distances = distances(mask, size, false);
    let cover = distances
        .into_iter()
        .map(|distance| ((width + 0.5 - distance).clamp(0.0, 1.0) * 255.0).round() as u8);
    cover.collect()
}

/// Растворяет край фигуры на ширину `radius` внутрь.
pub(crate) fn soften(pixels: &mut [u8], mask: &[u8], size: (u16, u16), radius: f32) {
    let distances = distances(mask, size, true);
    for (pixel, distance) in pixels.as_chunks_mut::<4>().0.iter_mut().zip(distances) {
        let share = (distance / radius.max(0.5)).clamp(0.0, 1.0);
        let share = share * share * (3.0 - 2.0 * share);
        for part in pixel {
            *part = (f32::from(*part) * share).round() as u8;
        }
    }
}

/// Скос: ширина и высота в точках растра и направление на лампу.
pub(crate) struct Facet<'a> {
    pub preset: &'a str,
    pub width: f32,
    pub height: f32,
    pub light: (f32, f32),
}

impl Facet<'_> {
    /// Наклон грани наружу на доле `at` пути от края к середине.
    fn tilt(&self, at: f32) -> f32 {
        use std::f32::consts::{FRAC_PI_2, PI};
        let steep = (self.height / self.width.max(0.01)).min(1.0);
        let own = match self.preset {
            "angle" | "hardEdge" | "cross" => 0.8,
            // Вдавленная середина: дальняя половина грани смотрит внутрь.
            "relaxedInset" | "softRound" | "convex" | "divot" => (at * PI * 2.0).sin(),
            "riblet" | "artDeco" => match (at * 4.0) as u32 % 2 {
                0 => 0.9,
                _ => 0.2,
            },
            _ => (at * FRAC_PI_2).cos(),
        };
        own * steep
    }
}

/// Освещает скос вдоль края: сторона к лампе светлее, от лампы темнее.
pub(crate) fn chisel(pixels: &mut [u8], mask: &[u8], size: (u16, u16), facet: &Facet<'_>) {
    let distances = distances(mask, size, true);
    let (width, height) = (usize::from(size.0), usize::from(size.1));
    let at = |x: usize, y: usize| distances[y.min(height - 1) * width + x.min(width - 1)];
    for y in 0..height {
        for x in 0..width {
            let distance = at(x, y);
            if distance <= 0.0 || distance >= facet.width {
                continue;
            }
            // Расстояние растёт внутрь, поэтому наружу смотрит обратный склон.
            let across = at(x.saturating_sub(1), y) - at(x + 1, y);
            let down = at(x, y.saturating_sub(1)) - at(x, y + 1);
            let length = across.hypot(down);
            if length < 0.01 {
                continue;
            }
            let facing = (across * facet.light.0 + down * facet.light.1) / length;
            let shade = facing * facet.tilt(distance / facet.width) * CONTRAST;
            let start = (y * width + x) * 4;
            let cover = f32::from(pixels[start + 3]);
            for part in &mut pixels[start..start + 3] {
                let own = f32::from(*part);
                let lit = match shade > 0.0 {
                    true => own + (cover - own) * shade,
                    false => own * (1.0 + shade),
                };
                *part = lit.round().clamp(0.0, cover) as u8;
            }
        }
    }
}

/// Расстояние от каждой точки до ближайшей точки по другую сторону края.
/// `inside` — для точек силуэта, иначе для точек вокруг него.
fn distances(mask: &[u8], (width, height): (u16, u16), inside: bool) -> Vec<f32> {
    let (width, height) = (usize::from(width), usize::from(height));
    let is_goal = |cover: u8| (cover >= 128) != inside;
    let mut field: Vec<f32> = mask
        .iter()
        .map(|cover| if is_goal(*cover) { 0.0 } else { FAR })
        .collect();
    let mut line = Vec::with_capacity(width.max(height));
    let mut sweep = Sweep::default();
    for x in 0..width {
        line.clear();
        line.extend((0..height).map(|y| field[y * width + x]));
        sweep.run(&mut line);
        for (y, value) in line.iter().enumerate() {
            field[y * width + x] = *value;
        }
    }
    for row in field.chunks_exact_mut(width.max(1)) {
        sweep.run(row);
    }
    field.iter().map(|value| value.sqrt()).collect()
}

/// Квадраты расстояний вдоль одной прямой: нижняя огибающая парабол.
#[derive(Default)]
struct Sweep {
    tops: Vec<usize>,
    edges: Vec<f32>,
    source: Vec<f32>,
}

impl Sweep {
    fn run(&mut self, line: &mut [f32]) {
        self.source.clear();
        self.source.extend_from_slice(line);
        self.tops.clear();
        self.edges.clear();
        let source = &self.source;
        let cross = |a: usize, b: usize| {
            let (x, y) = (a as f32, b as f32);
            ((source[b] + y * y) - (source[a] + x * x)) / (2.0 * (y - x))
        };
        for (at, value) in source.iter().enumerate() {
            if *value >= FAR {
                continue;
            }
            let mut edge = f32::NEG_INFINITY;
            while let Some(top) = self.tops.last() {
                edge = cross(*top, at);
                if self.edges.last().is_some_and(|known| edge <= *known) {
                    self.tops.pop();
                    self.edges.pop();
                    edge = f32::NEG_INFINITY;
                } else {
                    break;
                }
            }
            self.tops.push(at);
            self.edges.push(edge);
        }
        if self.tops.is_empty() {
            return;
        }
        let mut now = 0;
        for (at, value) in line.iter_mut().enumerate() {
            while now + 1 < self.tops.len() && self.edges[now + 1] < at as f32 {
                now += 1;
            }
            let top = self.tops[now];
            let shift = at as f32 - top as f32;
            *value = shift * shift + source[top];
        }
    }
}
