//! Видимые части фигуры или слайда при появлении: шторка, круг, колесо.

/// Прямоугольник в долях размера фигуры.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

impl Area {
    pub const WHOLE: Self = Self::new(0.0, 0.0, 1.0, 1.0);

    pub const fn new(left: f64, top: f64, right: f64, bottom: f64) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    fn flipped(self) -> Self {
        Self::new(self.top, self.left, self.bottom, self.right)
    }

    fn is_empty(&self) -> bool {
        self.right - self.left <= 1e-9 || self.bottom - self.top <= 1e-9
    }

    pub fn intersect(&self, other: &Self) -> Option<Self> {
        let area = Self::new(
            self.left.max(other.left),
            self.top.max(other.top),
            self.right.min(other.right),
            self.bottom.min(other.bottom),
        );
        (!area.is_empty()).then_some(area)
    }
}

/// Полос жалюзи, клеток шахматной доски и случайных полос.
const BLINDS: usize = 6;
const CHECKS: usize = 6;
const BARS: usize = 40;
/// Клеток растворения.
const DOTS: (usize, usize) = (32, 24);
/// Строк и столбцов, на которые делится криволинейная маска.
const RASTER: (usize, usize) = (45, 90);

/// Видимые части для маски `name`, когда открыта доля `share`. Незнакомая
/// маска открывает всё сразу.
pub fn mask(name: &str, share: f64) -> Vec<Area> {
    let share = share.clamp(0.0, 1.0);
    if share <= 0.0 {
        return Vec::new();
    }
    if share >= 1.0 {
        return vec![Area::WHOLE];
    }
    let (kind, option) = match name.split_once('(') {
        Some((kind, rest)) => (kind.trim(), rest.trim_end_matches([')', ' '])),
        None => (name.trim(), ""),
    };
    // Горизонтальный вариант строится как вертикальный и поворачивается.
    let turned = |areas: Vec<Area>| areas.into_iter().map(Area::flipped).collect::<Vec<_>>();
    let is_level = option.to_ascii_lowercase().ends_with("horizontal");
    let is_in = option.starts_with("in");
    let half = share / 2.0;
    let mut areas = match kind {
        // Слово называет край, от которого открывается фигура.
        "wipe" => vec![match option {
            "right" => Area::new(1.0 - share, 0.0, 1.0, 1.0),
            "up" => Area::new(0.0, 0.0, 1.0, share),
            "down" => Area::new(0.0, 1.0 - share, 1.0, 1.0),
            _ => Area::new(0.0, 0.0, share, 1.0),
        }],
        "barn" => {
            let upright = match is_in {
                true => vec![
                    Area::new(0.0, 0.0, half, 1.0),
                    Area::new(1.0 - half, 0.0, 1.0, 1.0),
                ],
                false => vec![Area::new(0.5 - half, 0.0, 0.5 + half, 1.0)],
            };
            if is_level { turned(upright) } else { upright }
        }
        "blinds" => {
            let step = 1.0 / BLINDS as f64;
            let upright = (0..BLINDS).map(|at| {
                let from = at as f64 * step;
                Area::new(from, 0.0, from + step * share, 1.0)
            });
            let upright = upright.collect();
            if is_level { turned(upright) } else { upright }
        }
        "checkerboard" => {
            let across = checks(share);
            if option == "down" {
                turned(across)
            } else {
                across
            }
        }
        "comb" => {
            let step = 1.0 / BLINDS as f64;
            let rows = (0..BLINDS).map(|at| {
                let top = at as f64 * step;
                let (left, right) = match at % 2 {
                    0 => (0.0, share),
                    _ => (1.0 - share, 1.0),
                };
                Area::new(left, top, right, top + step)
            });
            let rows = rows.collect();
            if is_level { rows } else { turned(rows) }
        }
        "randombar" => {
            let step = 1.0 / BARS as f64;
            let shown = (0..BARS).filter(|at| chance(*at) < share);
            let upright = shown
                .map(|at| Area::new(at as f64 * step, 0.0, (at + 1) as f64 * step, 1.0))
                .collect();
            if is_level { turned(upright) } else { upright }
        }
        "dissolve" => {
            let (columns, rows) = DOTS;
            cells(columns, rows, |x, y| chance(y * columns + x) < share)
        }
        "box" => match is_in {
            true => ring(half),
            false => vec![Area::new(0.5 - half, 0.5 - half, 0.5 + half, 0.5 + half)],
        },
        "plus" => match is_in {
            true => corners(half),
            false => vec![
                Area::new(0.0, 0.5 - half, 1.0, 0.5 + half),
                Area::new(0.5 - half, 0.0, 0.5 + half, 0.5 - half),
                Area::new(0.5 - half, 0.5 + half, 0.5 + half, 1.0),
            ],
        },
        // Расстояние до угла прямоугольника от середины — корень из половины.
        "circle" => curved(is_in, share, |x, y| x.hypot(y) / 0.5_f64.sqrt()),
        "diamond" => curved(is_in, share, |x, y| x.abs() + y.abs()),
        "wedge" => curved(false, share, |x, y| {
            angle(x, y).min(1.0 - angle(x, y)) * 2.0
        }),
        "wheel" => {
            let spokes = option.parse::<u32>().unwrap_or(1).clamp(1, 32);
            curved(false, share, |x, y| {
                (angle(x, y) * f64::from(spokes)).fract()
            })
        }
        "strips" => {
            let (columns, rows) = (16, 12);
            let is_left = option.to_ascii_lowercase().ends_with("left");
            let is_up = option.starts_with("up");
            cells(columns, rows, |x, y| {
                let x = if is_left { columns - 1 - x } else { x };
                let y = if is_up { rows - 1 - y } else { y };
                let far = (x as f64 / columns as f64 + y as f64 / rows as f64) / 2.0;
                far < share
            })
        }
        _ => vec![Area::WHOLE],
    };
    areas.retain(|area| !area.is_empty());
    areas
}

/// Угол от направления вверх по часовой стрелке, в долях оборота.
fn angle(x: f64, y: f64) -> f64 {
    let turn = x.atan2(-y) / std::f64::consts::TAU;
    turn.rem_euclid(1.0)
}

/// Постоянное для номера псевдослучайное число от нуля до единицы.
fn chance(index: usize) -> f64 {
    let mut value = (index as u64).wrapping_add(0x9E37_79B9_7F4A_7C15);
    value = (value ^ (value >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    value ^= value >> 31;
    (value % 10_000) as f64 / 10_000.0
}

fn checks(share: f64) -> Vec<Area> {
    let step = 1.0 / CHECKS as f64;
    let mut output = Vec::new();
    for row in 0..CHECKS {
        let (top, bottom) = (row as f64 * step, (row + 1) as f64 * step);
        let shift = if row % 2 == 0 { 0.0 } else { step };
        // Клетка занимает два шага: чёрный и белый квадраты.
        for cell in 0..=CHECKS / 2 {
            let from = cell as f64 * 2.0 * step - shift;
            let to = from + 2.0 * step * share;
            let area = Area::new(from.max(0.0), top, to.min(1.0), bottom);
            if !area.is_empty() {
                output.push(area);
            }
        }
    }
    output
}

fn ring(width: f64) -> Vec<Area> {
    let far = 1.0 - width;
    vec![
        Area::new(0.0, 0.0, 1.0, width),
        Area::new(0.0, far, 1.0, 1.0),
        Area::new(0.0, width, width, far),
        Area::new(far, width, 1.0, far),
    ]
}

fn corners(side: f64) -> Vec<Area> {
    let far = 1.0 - side;
    vec![
        Area::new(0.0, 0.0, side, side),
        Area::new(far, 0.0, 1.0, side),
        Area::new(0.0, far, side, 1.0),
        Area::new(far, far, 1.0, 1.0),
    ]
}

/// Маска, край которой задан удалённостью точки от нуля до единицы.
fn curved(is_in: bool, share: f64, far: impl Fn(f64, f64) -> f64) -> Vec<Area> {
    let (rows, columns) = RASTER;
    cells(columns, rows, |x, y| {
        let x = (x as f64 + 0.5) / columns as f64 - 0.5;
        let y = (y as f64 + 0.5) / rows as f64 - 0.5;
        match is_in {
            true => far(x, y) > 1.0 - share,
            false => far(x, y) <= share,
        }
    })
}

/// Клетки, соседние по строке клетки соединяются.
fn cells(columns: usize, rows: usize, is_shown: impl Fn(usize, usize) -> bool) -> Vec<Area> {
    let mut output: Vec<Area> = Vec::new();
    let (wide, high) = (1.0 / columns as f64, 1.0 / rows as f64);
    for row in 0..rows {
        let mut start = None;
        for column in 0..=columns {
            let is_on = column < columns && is_shown(column, row);
            match (is_on, start) {
                (true, None) => start = Some(column),
                (false, Some(from)) => {
                    output.push(Area::new(
                        from as f64 * wide,
                        row as f64 * high,
                        column as f64 * wide,
                        (row + 1) as f64 * high,
                    ));
                    start = None;
                }
                _ => {}
            }
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    fn size(areas: &[Area]) -> f64 {
        let own = areas.iter();
        own.map(|area| (area.right - area.left) * (area.bottom - area.top))
            .sum()
    }

    #[test]
    fn masks_open_gradually_without_overlaps() {
        let names = [
            "wipe(left)",
            "wipe(right)",
            "wipe(up)",
            "wipe(down)",
            "barn(inVertical)",
            "barn(outHorizontal)",
            "blinds(horizontal)",
            "blinds(vertical)",
            "checkerboard(across)",
            "checkerboard(down)",
            "comb(horizontal)",
            "randombar(vertical)",
            "dissolve",
            "box(in)",
            "box(out)",
            "circle(in)",
            "circle(out)",
            "diamond(in)",
            "diamond(out)",
            "plus(in)",
            "plus(out)",
            "wedge",
            "wheel(1)",
            "wheel(8)",
            "strips(downLeft)",
            "strips(upRight)",
        ];
        for name in names {
            assert!(mask(name, 0.0).is_empty(), "{name}");
            assert_eq!(mask(name, 1.0), [Area::WHOLE], "{name}");
            let mut before = 0.0;
            for step in 1..=9 {
                let areas = mask(name, f64::from(step) / 10.0);
                let shown = size(&areas);
                assert!(
                    shown >= before && shown < 1.0 + 1e-9,
                    "{name} {step}: {shown}"
                );
                before = shown;
                for (at, area) in areas.iter().enumerate() {
                    let rest = &areas[at + 1..];
                    let clash = rest.iter().find(|other| area.intersect(other).is_some());
                    assert_eq!(clash, None, "{name} {step}: {area:?}");
                }
            }
            assert!(before > 0.4, "{name}: {before}");
        }
        assert_eq!(mask("неизвестная", 0.1), [Area::WHOLE]);
    }

    #[test]
    fn wipe_starts_at_the_named_edge() {
        assert_eq!(mask("wipe(up)", 0.25), [Area::new(0.0, 0.0, 1.0, 0.25)]);
        assert_eq!(mask("wipe(right)", 0.25), [Area::new(0.75, 0.0, 1.0, 1.0)]);
    }
}
