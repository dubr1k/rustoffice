//! Автофильтр: условия столбцов.

use ro_calc::{ErrorKind, Range, Relation};
use ro_codecs::bytes::Put;
use ro_ptg::error_code;
use ro_sheets::{ColumnFilter, Join, RowFilter, Test};

use super::loss::{Loss, Losses};
use super::prepare::clip;
use super::stream::Stream;
use super::text;
use crate::ids;

/// Область фильтра на листе старого размера.
pub fn range(filter: &RowFilter) -> Option<Range> {
    clip(filter.range)
}

/// Одна сторона условия и её текст.
#[derive(Default)]
struct Side {
    data: Vec<u8>,
    text: Vec<u16>,
    /// Текст без знаков подстановки, пустое или непустое.
    is_simple: bool,
}

pub fn put(filter: &RowFilter, losses: &mut Losses, output: &mut Stream) {
    let Some(range) = range(filter) else {
        return;
    };
    if !filter.columns.is_empty() {
        output.put(ids::FILTER_MODE, &[]);
    }
    output.word(ids::FILTER_INFO, range.columns() as u16);
    for (column, own) in &filter.columns {
        let Some(index) = column
            .checked_sub(range.start.column)
            .filter(|index| *index < range.columns())
        else {
            continue;
        };
        match data(own) {
            Some(data) => {
                let mut whole = (index as u16).to_le_bytes().to_vec();
                whole.put(&data);
                output.put(ids::FILTER, &whole);
            }
            None => losses.add(Loss::Filter),
        }
    }
}

fn data(filter: &ColumnFilter) -> Option<Vec<u8>> {
    let equal = |operand: &String| Test {
        relation: Relation::Equal,
        operand: operand.clone(),
    };
    let (first, second) = match filter {
        ColumnFilter::Top(top) => {
            let flags = 0x10
                | u16::from(!top.is_bottom) << 5
                | u16::from(top.is_percent) << 6
                | (top.count.clamp(1, 500) as u16) << 7;
            let mut output = flags.to_le_bytes().to_vec();
            output.put(&[0; 20]);
            return Some(output);
        }
        ColumnFilter::Blank => (equal(&String::new()), None),
        ColumnFilter::Tests { first, second } => (first.clone(), second.clone()),
        ColumnFilter::Values { list, group: None } if (1..=2).contains(&list.len()) => {
            let mut all = list.iter().map(equal);
            let first = all.next()?;
            (first, all.next().map(|test| (Join::Or, test)))
        }
        // Перечни, кварталы и средние появились в Excel 2007.
        _ => return None,
    };
    let left = side(&first);
    let (is_or, right) = match &second {
        Some((join, test)) => (*join == Join::Or, side(test)),
        None => (false, Side::empty()),
    };
    let flags = u16::from(is_or) | u16::from(left.is_simple) << 2 | u16::from(right.is_simple) << 3;
    let mut output = flags.to_le_bytes().to_vec();
    output.put(&left.data);
    output.put(&right.data);
    for side in [&left, &right] {
        if !side.text.is_empty() {
            text::plain(&side.text, &mut output);
        }
    }
    Some(output)
}

impl Side {
    fn empty() -> Self {
        Self {
            data: vec![0; 10],
            ..Self::default()
        }
    }
}

fn side(test: &Test) -> Side {
    let sign = match test.relation {
        Relation::Less => 1,
        Relation::Equal => 2,
        Relation::LessEqual => 3,
        Relation::Greater => 4,
        Relation::NotEqual => 5,
        Relation::GreaterEqual => 6,
    };
    let operand = test.operand.as_str();
    let mut data = Vec::new();
    if operand.trim().is_empty() {
        let kind = match test.relation {
            Relation::NotEqual => 0x0E,
            _ => 0x0C,
        };
        data.put(&[kind, sign]);
        data.put(&[0; 8]);
        return Side {
            data,
            is_simple: true,
            ..Side::default()
        };
    }
    let flag = match operand {
        "TRUE" => Some((1, 0)),
        "FALSE" => Some((0, 0)),
        _ => ErrorKind::parse(operand).map(|kind| (error_code(kind), 1)),
    };
    if let Some((code, is_error)) = flag {
        data.put(&[0x08, sign, code, is_error]);
        data.put(&[0; 6]);
    } else if let Some(number) = operand.parse::<f64>().ok().filter(|own| own.is_finite()) {
        data.put(&[0x04, sign]);
        data.put_f64(number);
    } else {
        let units = text::units(operand, 255);
        let is_simple = !operand.contains(['*', '?']);
        data.put(&[0x06, sign, 0, 0, 0, 0]);
        data.put(&[units.len() as u8, u8::from(is_simple), 0, 0]);
        return Side {
            data,
            text: units,
            is_simple,
        };
    }
    Side {
        data,
        ..Side::default()
    }
}
