//! Таблицы с начерченной сеткой.

use super::Grid;
use super::lines::{Symbol, rows};

/// На столько расходятся концы черт, которые на глаз сходятся.
const SNAP: f64 = 2.0;
/// Больше пересечений бывает у чертежа, а не у таблицы.
const MAX_CROSSES: usize = 20_000_000;
const MAX_CELLS: usize = 200_000;

/// Черта вдоль края страницы: место и концы.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Rule {
    at: f64,
    from: f64,
    to: f64,
}

impl Rule {
    pub fn new(at: f64, a: f64, b: f64) -> Self {
        Self {
            at,
            from: a.min(b),
            to: a.max(b),
        }
    }

    fn covers(&self, place: f64) -> bool {
        (self.from - SNAP..=self.to + SNAP).contains(&place)
    }
}

/// Черты без повторов: части одной черты сложены вместе.
fn united(rules: &[Rule]) -> Vec<Rule> {
    let mut all = rules.to_vec();
    all.sort_by(|a, b| a.at.total_cmp(&b.at));
    let mut output: Vec<Rule> = Vec::new();
    let mut at = 0;
    while at < all.len() {
        let end = all[at..].partition_point(|own| own.at - all[at].at <= SNAP) + at;
        let group = &mut all[at..end];
        let place = group.iter().map(|own| own.at).sum::<f64>() / group.len() as f64;
        group.sort_by(|a, b| a.from.total_cmp(&b.from));
        let first = output.len();
        for own in group.iter() {
            match output[first..].last_mut() {
                Some(last) if own.from - last.to <= SNAP => last.to = last.to.max(own.to),
                _ => output.push(Rule { at: place, ..*own }),
            }
        }
        at = end;
    }
    output
}

/// Разбиение на связные части.
struct Parts(Vec<usize>);

impl Parts {
    fn new(count: usize) -> Self {
        Self((0..count).collect())
    }

    fn root(&mut self, mut at: usize) -> usize {
        while self.0[at] != at {
            self.0[at] = self.0[self.0[at]];
            at = self.0[at];
        }
        at
    }

    /// Корнем остаётся меньший номер.
    fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.root(a), self.root(b));
        self.0[a.max(b)] = a.min(b);
    }
}

pub(super) struct Borders {
    across: Vec<Rule>,
    down: Vec<Rule>,
}

impl Borders {
    pub fn new(across: &[Rule], down: &[Rule]) -> Self {
        Self {
            across: united(across),
            down: united(down),
        }
    }

    /// Таблицы из пересекающихся черт. Буквы внутри них отмечаются в `used`.
    pub fn grids(&self, letters: &[Symbol], used: &mut [bool]) -> Vec<Grid> {
        let count = self.across.len();
        if count * self.down.len() > MAX_CROSSES {
            return Vec::new();
        }
        let mut parts = Parts::new(count + self.down.len());
        for (a, across) in self.across.iter().enumerate() {
            for (b, down) in self.down.iter().enumerate() {
                if across.covers(down.at) && down.covers(across.at) {
                    parts.join(a, count + b);
                }
            }
        }
        let mut groups: std::collections::BTreeMap<usize, (Vec<Rule>, Vec<Rule>)> =
            Default::default();
        for (at, own) in self.across.iter().enumerate() {
            let root = parts.root(at);
            groups.entry(root).or_default().0.push(*own);
        }
        for (at, own) in self.down.iter().enumerate() {
            let root = parts.root(count + at);
            groups.entry(root).or_default().1.push(*own);
        }
        let groups = groups.into_values();
        groups
            .filter_map(|(across, down)| grid(&across, &down, letters, used))
            .collect()
    }
}

/// Разные места черт по порядку.
fn places(rules: &[Rule]) -> Vec<f64> {
    let mut output: Vec<f64> = rules.iter().map(|own| own.at).collect();
    output.sort_by(f64::total_cmp);
    output.dedup_by(|a, b| (*a - *b).abs() <= SNAP);
    output
}

fn grid(across: &[Rule], down: &[Rule], letters: &[Symbol], used: &mut [bool]) -> Option<Grid> {
    let (edges, levels) = (places(down), places(across));
    let (width, height) = (edges.len().checked_sub(1)?, levels.len().checked_sub(1)?);
    // Рамка вокруг текста таблицей не считается.
    if width < 2 || height == 0 || width * height > MAX_CELLS {
        return None;
    }
    let has = |rules: &[Rule], at: f64, place: f64| {
        let mut rules = rules.iter();
        rules.any(|own| (own.at - at).abs() <= SNAP && own.from <= place && place <= own.to)
    };
    // Клетки без границы между ними объединены.
    let mut cells = Parts::new(width * height);
    for row in 0..height {
        let middle = (levels[row] + levels[row + 1]) / 2.0;
        for column in 0..width {
            let own = row * width + column;
            if column + 1 < width && !has(down, edges[column + 1], middle) {
                cells.join(own, own + 1);
            }
            let center = (edges[column] + edges[column + 1]) / 2.0;
            if row + 1 < height && !has(across, levels[row + 1], center) {
                cells.join(own, own + width);
            }
        }
    }
    let mut inside: Vec<Vec<usize>> = vec![Vec::new(); width * height];
    for (at, own) in letters.iter().enumerate() {
        let (x, y) = ((own.left + own.right) / 2.0, (own.top + own.bottom) / 2.0);
        let column = edges.partition_point(|edge| *edge <= x);
        let row = levels.partition_point(|level| *level <= y);
        if used[at] || !(1..=width).contains(&column) || !(1..=height).contains(&row) {
            continue;
        }
        inside[cells.root((row - 1) * width + column - 1)].push(at);
    }
    let filled = inside.iter().filter(|own| !own.is_empty()).count();
    if filled < 2 {
        return None;
    }
    let mut output: Vec<Vec<String>> = Vec::with_capacity(height);
    for line in inside.chunks(width) {
        let cells = line.iter().map(|own| {
            let lines = rows(own.iter().map(|at| &letters[*at]));
            let lines: Vec<String> = lines.iter().map(super::Row::text).collect();
            lines.join(" ")
        });
        output.push(cells.collect());
    }
    for at in inside.into_iter().flatten() {
        used[at] = true;
    }
    Some(Grid {
        top: levels[0],
        bottom: levels[height],
        edges,
        rows: trimmed(output),
    })
}

/// Убирает пустые строки и столбцы: их дают двойные черты.
pub(super) fn trimmed(mut rows: Vec<Vec<String>>) -> Vec<Vec<String>> {
    rows.retain(|row| row.iter().any(|own| !own.is_empty()));
    let width = rows.first().map_or(0, Vec::len);
    let kept: Vec<bool> = (0..width)
        .map(|at| rows.iter().any(|row| !row[at].is_empty()))
        .collect();
    for row in &mut rows {
        let mut kept = kept.iter();
        row.retain(|_| kept.next().copied().unwrap_or(true));
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn letter(text: &str, x: f64, y: f64) -> Symbol {
        Symbol {
            text: text.to_owned(),
            left: x,
            right: x + 5.0,
            top: y,
            bottom: y + 10.0,
            base: y + 8.0,
        }
    }

    #[test]
    fn cells_without_a_border_between_them_are_one() {
        // Две строки по три клетки, в первой объединены две левые.
        let across = [0.0, 20.0, 40.0].map(|y| Rule::new(y, 0.0, 90.0));
        let down = [
            Rule::new(0.0, 0.0, 40.0),
            Rule::new(30.0, 20.0, 40.0),
            Rule::new(60.0, 0.0, 20.5),
            Rule::new(60.0, 20.0, 40.0),
            Rule::new(90.0, 0.0, 40.0),
        ];
        let letters = [
            letter("a", 28.0, 5.0),
            letter("b", 70.0, 5.0),
            letter("c", 5.0, 25.0),
            letter("d", 35.0, 25.0),
            letter("e", 70.0, 25.0),
            letter("x", 5.0, 80.0),
        ];
        let mut used = [false; 6];
        let found = Borders::new(&across, &down).grids(&letters, &mut used);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].rows, [["a", "", "b"], ["c", "d", "e"]]);
        assert_eq!(used, [true, true, true, true, true, false]);
    }

    #[test]
    fn a_frame_is_not_a_table() {
        let across = [0.0, 40.0].map(|y| Rule::new(y, 0.0, 90.0));
        let down = [0.0, 90.0].map(|x| Rule::new(x, 0.0, 40.0));
        let letters = [letter("a", 5.0, 5.0), letter("b", 50.0, 5.0)];
        let found = Borders::new(&across, &down).grids(&letters, &mut [false; 2]);
        assert!(found.is_empty());
    }
}
