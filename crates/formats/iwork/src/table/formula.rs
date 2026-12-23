//! Формулы: Numbers хранит их в обратной польской записи, здесь она
//! становится текстом в языке Excel.

use ro_calc::datetime::to_serial;
use ro_calc::syntax::quote_sheet;
use ro_calc::{column_name, general_text};

use super::functions;
use crate::file::Message;

/// Ряд без края: вся строка или весь столбец.
const ALL_ROWS: i64 = 0x7FFF_FFFF;
const ALL_COLUMNS: i64 = 0x7FFF;
/// Длиннее формулу Excel не примет.
const MAX_LENGTH: usize = 8_192;

/// Размеры таблицы, на которую ссылается формула.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Grid {
    /// Номер владельца формул таблицы. По нему на неё ссылаются.
    pub owner: Option<u128>,
    /// Лист, на котором таблица стоит в книге.
    pub sheet: String,
    pub rows: u32,
    pub columns: u32,
    pub header_rows: u32,
    pub header_columns: u32,
    pub footer_rows: u32,
}

/// Кусок формулы. У ссылки отдельно известны лист и углы.
struct Item {
    text: String,
    area: Option<Area>,
}

#[derive(Clone)]
struct Area {
    sheet: Option<String>,
    from: String,
    to: String,
}

impl From<String> for Item {
    fn from(text: String) -> Self {
        Self { text, area: None }
    }
}

impl From<Area> for Item {
    fn from(area: Area) -> Self {
        let mut text = String::new();
        if let Some(sheet) = &area.sheet {
            text = format!("{}!", quote_sheet(sheet));
        }
        text.push_str(&area.from);
        if area.from != area.to {
            text.push(':');
            text.push_str(&area.to);
        }
        Self {
            text,
            area: Some(area),
        }
    }
}

/// Место одной координаты: закреплена она или отсчитана от ячейки.
#[derive(Clone, Copy)]
struct Axis {
    index: i64,
    is_fixed: bool,
}

/// Текст формулы ячейки `row`, `column` таблицы `own`. `None` — в ней есть то,
/// чего у Excel нет.
pub fn text(
    formula: Message,
    grids: &[Grid],
    own: usize,
    (row, column): (u32, u32),
) -> Option<String> {
    let mut stack: Vec<Item> = Vec::new();
    let nodes = formula.message(1)?;
    for node in nodes.messages(1) {
        let kind = node.number(1)?;
        let sign = match kind {
            1 => "+",
            2 => "-",
            3 => "*",
            4 => "/",
            5 => "^",
            6 => "&",
            7 => ">",
            8 => ">=",
            9 => "<",
            10 => "<=",
            11 => "=",
            12 => "<>",
            // Пересечение областей у Excel — пробел.
            69 => " ",
            _ => "",
        };
        if !sign.is_empty() {
            let right = stack.pop()?.text;
            let left = stack.pop()?.text;
            stack.push(format!("{left}{sign}{right}").into());
            continue;
        }
        let item: Item = match kind {
            13 => format!("-{}", stack.pop()?.text).into(),
            14 => format!("+{}", stack.pop()?.text).into(),
            15 => format!("{}%", stack.pop()?.text).into(),
            16 => {
                let name = functions::name(node.number(2)?)?;
                let own = arguments(&mut stack, node.size(3).unwrap_or(0))?;
                format!("{name}({})", own.join(",")).into()
            }
            17 => number(node)?.into(),
            18 => boolean(node.flag(5)?).into(),
            23 => boolean(node.flag(10)?).into(),
            19 => {
                let own = node.text(6).unwrap_or_default();
                format!("\"{}\"", own.replace('"', "\"\"")).into()
            }
            20 => date(node.float(7)?)?.into(),
            22 => String::new().into(),
            24 => array(&mut stack, node)?.into(),
            25 => {
                let own = arguments(&mut stack, node.size(13).unwrap_or(1))?;
                format!("({})", own.join(",")).into()
            }
            29 | 45 => {
                let right = stack.pop()?;
                span(stack.pop()?, right)
            }
            30 | 46 => "#REF!".to_owned().into(),
            36 | 67 => {
                let extra = node.path(&[28, 1]);
                let (target, sheet) = match extra {
                    Some(id) => {
                        let id = owner(id)?;
                        let index = grids.iter().position(|own| own.owner == Some(id))?;
                        let name = (index != own).then(|| grids[index].sheet.clone());
                        (grids.get(index)?, name)
                    }
                    None => (grids.get(own)?, None),
                };
                let cell = (i64::from(row), i64::from(column));
                let mut area = match kind {
                    36 => single(node, target, cell)?,
                    _ => tract(node, target, cell)?,
                };
                area.sheet = sheet;
                area.into()
            }
            70 => format!("{}#", stack.pop()?.text).into(),
            // Пробелы для красоты и границы отложенных вычислений.
            32..=35 => continue,
            _ => return None,
        };
        if item.text.len() > MAX_LENGTH {
            return None;
        }
        stack.push(item);
    }
    let output = stack.pop()?.text;
    (stack.is_empty() && !output.is_empty() && output.len() <= MAX_LENGTH).then_some(output)
}

fn arguments(stack: &mut Vec<Item>, count: usize) -> Option<Vec<String>> {
    let start = stack.len().checked_sub(count)?;
    Some(stack.drain(start..).map(|own| own.text).collect())
}

fn boolean(own: bool) -> String {
    match own {
        true => "TRUE".to_owned(),
        false => "FALSE".to_owned(),
    }
}

fn number(node: Message) -> Option<String> {
    /// Порядок ноль: число целое и записано как есть.
    const WHOLE: u64 = 0x3040_0000_0000_0000;
    if node.number(43) == Some(WHOLE) {
        return Some(node.number(42).unwrap_or(0).to_string());
    }
    let own = node.float(4)?;
    own.is_finite().then(|| general_text(own))
}

/// Дата из секунд от начала 2001 года.
fn date(seconds: f64) -> Option<String> {
    let serial = super::moment(seconds);
    let date = ro_calc::datetime::from_serial(serial.floor())?;
    let mut output = format!("DATE({},{},{})", date.year, date.month, date.day);
    // Проверка заодно отсекает годы, которых у Excel нет.
    if (to_serial(date) - serial.floor()).abs() > 0.5 {
        return None;
    }
    let rest = ((serial - serial.floor()) * 86_400.0).round() as u32;
    if rest > 0 {
        let (hours, minutes) = (rest / 3600, rest / 60 % 60);
        output = format!("({output}+TIME({hours},{minutes},{}))", rest % 60);
    }
    Some(output)
}

fn array(stack: &mut Vec<Item>, node: Message) -> Option<String> {
    let columns = node.size(11).filter(|own| *own > 0)?;
    let rows = node.size(12).filter(|own| *own > 0)?;
    let own = arguments(stack, columns.checked_mul(rows)?)?;
    let rows = own.chunks(columns).map(|own| own.join(","));
    let rows: Vec<String> = rows.collect();
    Some(format!("{{{}}}", rows.join(";")))
}

/// Область от одной ссылки до другой. Лист назван один раз.
fn span(left: Item, right: Item) -> Item {
    match (left.area, right.area) {
        (Some(from), Some(to)) => Area { to: to.to, ..from }.into(),
        _ => format!("{}:{}", left.text, right.text).into(),
    }
}

/// Номер таблицы из четырёх частей, младшая первой.
pub fn owner(own: Message) -> Option<u128> {
    let part = |field: u64| own.number(field).map(|own| u128::from(own as u32));
    Some(part(5)? << 96 | part(4)? << 64 | part(3)? << 32 | part(2)?)
}

/// Номер из двух частей по восемь байт.
pub fn unique(own: Message) -> Option<u128> {
    Some(u128::from(own.number(2)?) << 64 | u128::from(own.number(1)?))
}

fn corner(column: Axis, row: Axis) -> Option<String> {
    let mark = |own: Axis| if own.is_fixed { "$" } else { "" };
    let place = |own: Axis, count: u32| u32::try_from(own.index).ok().filter(|own| *own < count);
    Some(format!(
        "{}{}{}{}",
        mark(column),
        column_name(place(column, ro_calc::MAX_COLUMNS)?),
        mark(row),
        place(row, ro_calc::MAX_ROWS)? + 1,
    ))
}

/// Строки данных: весь столбец в Numbers не включает заголовки и итоги.
fn body_rows(grid: &Grid) -> Option<(Axis, Axis)> {
    let end = grid.rows.checked_sub(grid.footer_rows)?;
    ends(grid.header_rows, end)
}

fn body_columns(grid: &Grid) -> Option<(Axis, Axis)> {
    ends(grid.header_columns, grid.columns)
}

fn ends(start: u32, end: u32) -> Option<(Axis, Axis)> {
    let fixed = |index: u32| Axis {
        index: i64::from(index),
        is_fixed: true,
    };
    (start < end).then(|| (fixed(start), fixed(end - 1)))
}

fn single(node: Message, grid: &Grid, cell: (i64, i64)) -> Option<Area> {
    let axis = |field: u64, base: i64| {
        let own = node.message(field)?;
        let is_fixed = own.flag(2).unwrap_or(false);
        let index = own.zigzag(1)? + if is_fixed { 0 } else { base };
        Some(Axis { index, is_fixed })
    };
    let (rows, columns) = match (axis(27, cell.0), axis(26, cell.1)) {
        (Some(row), Some(column)) => ((row, row), (column, column)),
        (None, Some(column)) => (body_rows(grid)?, (column, column)),
        (Some(row), None) => ((row, row), body_columns(grid)?),
        (None, None) => return None,
    };
    Some(Area {
        sheet: None,
        from: corner(columns.0, rows.0)?,
        to: corner(columns.1, rows.1)?,
    })
}

fn tract(node: Message, grid: &Grid, cell: (i64, i64)) -> Option<Area> {
    let own = node.message(40)?;
    let sticky = node.message(33).unwrap_or_default();
    let is_fixed = |field: u64| sticky.flag(field).unwrap_or(false);
    // Начало и конец. Закреплённое число лежит в своём списке, остальное — в
    // списке смещений.
    let axis = |fixed: u64, moving: u64, marks: [bool; 2], base: i64, all: i64| {
        let ends = |field: u64| {
            let own = own.messages(field).next()?;
            let from = own.int(1)?;
            Some([from, own.int(2).unwrap_or(from)])
        };
        let (fixed, moving) = (ends(fixed), ends(moving));
        if moving.is_none() && fixed.is_some_and(|own| own[0] == all) {
            return Some(None);
        }
        let place = |side: usize| {
            let index = match marks[side] {
                true => fixed?[side],
                false => moving?[side].checked_add(base)?,
            };
            Some(Axis {
                index,
                is_fixed: marks[side],
            })
        };
        Some(Some((place(0)?, place(1)?)))
    };
    let rows = axis(4, 2, [is_fixed(1), is_fixed(3)], cell.0, ALL_ROWS)?;
    let columns = axis(3, 1, [is_fixed(2), is_fixed(4)], cell.1, ALL_COLUMNS)?;
    let rows = rows.or_else(|| body_rows(grid))?;
    let columns = columns.or_else(|| body_columns(grid))?;
    Some(Area {
        sheet: None,
        from: corner(columns.0, rows.0)?,
        to: corner(columns.1, rows.1)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Поле с вложенным сообщением.
    fn nested(field: u8, own: &[u8]) -> Vec<u8> {
        let mut output = vec![(field << 3) | 2, own.len() as u8];
        output.extend(own);
        output
    }

    fn formula(nodes: &[Vec<u8>]) -> Vec<u8> {
        let nodes: Vec<u8> = nodes.iter().flat_map(|own| nested(1, own)).collect();
        nested(1, &nodes)
    }

    #[test]
    fn a_column_reference_skips_headers_and_totals() {
        let grid = Grid {
            rows: 10,
            columns: 4,
            header_rows: 1,
            footer_rows: 1,
            ..Grid::default()
        };
        // Столбец со смещением ноль, затем SUM от одного аргумента.
        let column = [vec![0x08, 36, 0xD2, 0x01, 2, 0x08, 0]].concat();
        let sum = vec![0x08, 16, 0x10, 0xA8, 0x01, 0x18, 1];
        let data = formula(&[column, sum]);
        let own = text(Message::new(&data), &[grid], 0, (9, 1));
        assert_eq!(own.as_deref(), Some("SUM(B$2:B$9)"));
    }

    #[test]
    fn unknown_parts_reject_the_formula() {
        let data = formula(&[vec![0x08, 55]]);
        assert_eq!(
            text(Message::new(&data), &[Grid::default()], 0, (0, 0)),
            None
        );
    }
}
