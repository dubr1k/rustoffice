//! Узоры штриховки DrawingML: клетка 8 × 8, которая повторяется.

/// Порядок заполнения клетки: доля закрашенных точек растёт равномерно.
const ORDER: [[u8; 8]; 8] = [
    [0, 32, 8, 40, 2, 34, 10, 42],
    [48, 16, 56, 24, 50, 18, 58, 26],
    [12, 44, 4, 36, 14, 46, 6, 38],
    [60, 28, 52, 20, 62, 30, 54, 22],
    [3, 35, 11, 43, 1, 33, 9, 41],
    [51, 19, 59, 27, 49, 17, 57, 25],
    [15, 47, 7, 39, 13, 45, 5, 37],
    [63, 31, 55, 23, 61, 29, 53, 21],
];

/// Закрашена ли точка узора цветом линий.
pub(crate) fn is_front(name: &str, x: usize, y: usize) -> bool {
    let (x, y) = (x % 8, y % 8);
    if let Some(percent) = name.strip_prefix("pct") {
        let percent: usize = percent.parse().unwrap_or(50);
        return usize::from(ORDER[y][x]) * 100 < percent * 64;
    }
    // Номер диагонали: вниз направо и вверх направо.
    let (down, up) = ((x + 8 - y) % 8, (x + y) % 8);
    match name {
        "horz" => y == 0,
        "vert" => x == 0,
        "ltHorz" => y % 4 == 0,
        "ltVert" => x % 4 == 0,
        "dkHorz" => y % 4 < 2,
        "dkVert" => x % 4 < 2,
        "narHorz" => y % 2 == 0,
        "narVert" => x % 2 == 0,
        "dashHorz" => (y == 0 && x < 4) || (y == 4 && x >= 4),
        "dashVert" => (x == 0 && y < 4) || (x == 4 && y >= 4),
        "cross" | "lgGrid" => x == 0 || y == 0,
        "smGrid" => x % 4 == 0 || y % 4 == 0,
        "dotGrid" => (y == 0 && x % 2 == 0) || (x == 0 && y % 2 == 0),
        "dnDiag" | "ltDnDiag" => down % 4 == 0,
        "upDiag" | "ltUpDiag" => up % 4 == 0,
        "dkDnDiag" => down % 4 < 2,
        "dkUpDiag" => up % 4 < 2,
        "wdDnDiag" => down < 3,
        "wdUpDiag" => up < 3,
        "dashDnDiag" => down % 4 == 0 && y < 4,
        "dashUpDiag" => up % 4 == 0 && y < 4,
        "diagCross" | "openDmnd" => down == 0 || up == 7,
        "dotDmnd" => (down == 0 || up == 0) && x % 2 == 0,
        "smCheck" => (x / 2 + y / 2) % 2 == 0,
        "lgCheck" => (x / 4 + y / 4) % 2 == 0,
        "solidDmnd" => x.abs_diff(4) + y.abs_diff(4) < 4,
        "trellis" => y % 2 == 0 || (x + y / 2 * 2) % 4 < 2,
        "horzBrick" => y % 4 == 0 || x == if y < 4 { 0 } else { 4 },
        "diagBrick" => up == 7 || (down == 0 && y < 4),
        "weave" => down % 4 == 0 || (up % 4 == 0 && x % 4 < 2),
        "zigZag" => y % 4 == x.abs_diff(4) % 4,
        "wave" => y % 4 == [1, 0, 0, 1, 2, 3, 3, 2][x],
        "sphere" => (x % 4).abs_diff(1) + (y % 4).abs_diff(1) < 2,
        "shingle" => up == 0 || (down == 4 && x < 4),
        "plaid" => (y < 4 && (x + y) % 2 == 0) || (y >= 4 && x < 4),
        "divot" => (x == 1 && y < 2) || (x == 5 && (4..6).contains(&y)),
        "smConfetti" | "lgConfetti" => ORDER[(y * 3) % 8][(x * 5) % 8] < 14,
        _ => ORDER[y][x] < 32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(name: &str) -> usize {
        let points = (0..64).filter(|at| is_front(name, at % 8, at / 8));
        points.count()
    }

    #[test]
    fn percent_matches_the_share_of_points() {
        assert_eq!(count("pct50"), 32);
        assert_eq!(count("pct25"), 16);
        assert_eq!(count("pct90"), 58);
        assert_eq!(count("ltHorz"), 16);
        assert_eq!(count("lgCheck"), 32);
    }
}
