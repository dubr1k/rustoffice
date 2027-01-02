//! Таблицы без сетки: столбцы разделяют просветы, общие для соседних строк.

use super::Grid;
use super::borders::trimmed;
use super::lines::{Row, Word};

/// Просвет шире обычного пробела, в долях высоты строки.
const WIDE: f64 = 0.6;
/// Из стольких строк узкий просвет уже не случайность.
const MANY: usize = 4;

fn gaps(row: &Row) -> impl Iterator<Item = (&Word, &Word)> {
    row.words.iter().zip(row.words.iter().skip(1))
}

/// Похожа ли строка на строку таблицы: между словами есть большой просвет.
fn is_split(row: &Row) -> bool {
    gaps(row).any(|(a, b)| b.left - a.right >= row.size())
}

/// Таблицы среди строк страницы.
pub(super) fn grids(rows: &[Row]) -> Vec<Grid> {
    let mut output = Vec::new();
    let mut start: Option<usize> = None;
    let mut last = 0;
    for (at, row) in rows.iter().enumerate() {
        let is_near = at > 0 && row.top - rows[at - 1].bottom < row.size() * 1.5;
        if let Some(from) = start
            && (!is_near || at - last > 2)
        {
            output.extend(grid(&rows[from..=last]));
            start = None;
        }
        if is_split(row) {
            start.get_or_insert(at);
            last = at;
        }
    }
    if let Some(from) = start {
        output.extend(grid(&rows[from..=last]));
    }
    output
}

fn grid(rows: &[Row]) -> Option<Grid> {
    let edges = edges(rows);
    if edges.is_empty() || rows.len() < 2 {
        return None;
    }
    let cells = placed(rows, &edges);
    if is_prose(&cells) {
        return None;
    }
    let cells = trimmed(cells);
    let is_table = cells.first().is_some_and(|row| row.len() > 1);
    is_table.then(|| Grid {
        top: rows[0].top,
        bottom: rows[rows.len() - 1].bottom,
        edges,
        rows: cells,
    })
}

/// Весь текст страницы. Без общих просветов столбец один.
pub(super) fn whole(rows: &[Row]) -> Vec<Vec<String>> {
    trimmed(placed(rows, &edges(rows)))
}

/// Две колонки обычного текста: в каждой клетке по несколько слов.
fn is_prose(cells: &[Vec<String>]) -> bool {
    let width = cells.first().map_or(0, Vec::len);
    width == 2
        && (0..width).all(|at| {
            let filled = cells.iter().map(|row| &row[at]);
            let filled: Vec<&String> = filled.filter(|own| !own.is_empty()).collect();
            let words: usize = filled.iter().map(|own| own.split(' ').count()).sum();
            words >= filled.len() * 4
        })
}

fn placed(rows: &[Row], edges: &[f64]) -> Vec<Vec<String>> {
    rows.iter()
        .map(|row| {
            let mut cells = vec![String::new(); edges.len() + 1];
            for word in &row.words {
                let center = (word.left + word.right) / 2.0;
                let cell = &mut cells[edges.partition_point(|edge| *edge < center)];
                if !cell.is_empty() {
                    cell.push(' ');
                }
                cell.push_str(&word.text);
            }
            cells
        })
        .collect()
}

/// Середины просветов между столбцами. Одной строке из десяти можно стоять
/// поперёк: это подзаголовок.
fn edges(rows: &[Row]) -> Vec<f64> {
    let rows: Vec<&Row> = rows.iter().filter(|row| is_split(row)).collect();
    let mut events: Vec<(f64, i32)> = Vec::new();
    for word in rows.iter().flat_map(|row| &row.words) {
        events.extend([(word.left, 1), (word.right, -1)]);
    }
    // Слово, которое начинается там же, где кончилось другое, просвета не даёт.
    events.sort_by(|a, b| a.0.total_cmp(&b.0).then(b.1.cmp(&a.1)));
    let allowed = (rows.len() / 10) as i32;
    let size = rows
        .iter()
        .map(|row| row.size())
        .fold(f64::INFINITY, f64::min);
    let mut output = Vec::new();
    let mut depth = 0;
    // Просвет начинается только после занятого места.
    let mut free: Option<f64> = None;
    for (place, step) in events {
        let before = depth;
        depth += step;
        if before > allowed && depth <= allowed {
            free = Some(place);
        } else if before <= allowed
            && depth > allowed
            && let Some(from) = free.take()
            && is_gutter(&rows, from, place, size)
        {
            output.push((from + place) / 2.0);
        }
    }
    output
}

fn is_gutter(rows: &[&Row], from: f64, to: f64, size: f64) -> bool {
    if to - from >= size * WIDE {
        return true;
    }
    // Узкий просвет разделяет столбцы, когда левый прижат вправо: начала слов
    // разные, а концы общие. У одинаковых первых слов общие и начала.
    let middle = (from + to) / 2.0;
    let pairs: Vec<&Word> = rows
        .iter()
        .flat_map(|row| gaps(row))
        .filter(|(a, b)| a.right <= middle && b.left >= middle)
        .map(|(a, _)| a)
        .collect();
    if to - from < size * 0.1 || pairs.len() < MANY {
        return false;
    }
    // Заголовок столбца бывает прижат влево, поэтому концы сверяем у
    // большинства строк.
    let mut ends: Vec<f64> = pairs.iter().map(|own| own.right).collect();
    ends.sort_by(f64::total_cmp);
    let common = ends[ends.len() / 2];
    let level: Vec<&&Word> = pairs
        .iter()
        .filter(|own| (own.right - common).abs() < size * 0.15)
        .collect();
    let starts = level.iter().map(|own| own.left);
    let first = starts.clone().fold(f64::INFINITY, f64::min);
    let last = starts.fold(f64::NEG_INFINITY, f64::max);
    level.len() * 5 >= pairs.len() * 4 && last - first > size * 0.3
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Слова строки: текст, начало и конец.
    fn row(at: usize, words: &[(&str, f64, f64)]) -> Row {
        let words = words.iter().map(|(text, left, right)| Word {
            text: (*text).to_owned(),
            left: *left,
            right: *right,
        });
        let top = at as f64 * 14.0;
        Row {
            words: words.collect(),
            top,
            bottom: top + 10.0,
        }
    }

    #[test]
    fn a_right_aligned_column_is_cut_from_its_neighbour() {
        let days = [
            ("1/2", 20.0),
            ("10/2", 15.0),
            ("10/12", 10.0),
            ("3/12", 15.0),
        ];
        let header = row(
            0,
            &[
                ("Дата", 5.0, 30.0),
                ("Город", 42.5, 70.0),
                ("N", 95.0, 100.0),
            ],
        );
        let body = days.iter().enumerate().map(|(at, (day, left))| {
            let words = [
                (*day, *left, 40.0),
                ("Омск", 42.5, 62.0),
                ("7", 95.0, 100.0),
            ];
            row(at + 1, &words)
        });
        let rows: Vec<Row> = std::iter::once(header).chain(body).collect();
        let found = grids(&rows);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].rows[0], ["Дата", "Город", "N"]);
        assert_eq!(found[0].rows[3], ["10/12", "Омск", "7"]);
    }

    #[test]
    fn a_common_first_word_stays_in_its_cell() {
        let rows: Vec<Row> = (0..5)
            .map(|at| {
                row(
                    at,
                    &[
                        ("ООО", 10.0, 30.0),
                        ("Рога", 32.5, 55.0),
                        ("7", 95.0, 100.0),
                    ],
                )
            })
            .collect();
        assert_eq!(grids(&rows)[0].rows[0], ["ООО Рога", "7"]);
    }

    #[test]
    fn text_in_two_columns_is_not_a_table() {
        let words = |left: f64| {
            (0..5).map(move |at| {
                let left = left + f64::from(at) * 20.0;
                ("слово", left, left + 17.0)
            })
        };
        let rows: Vec<Row> = (0..6)
            .map(|at| row(at, &words(0.0).chain(words(150.0)).collect::<Vec<_>>()))
            .collect();
        assert!(grids(&rows).is_empty());
        assert_eq!(whole(&rows)[0].len(), 2);
    }
}
