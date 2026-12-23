//! Автофильтр: условия столбцов. Область хранит служебное имя.

use std::collections::{BTreeMap, BTreeSet};

use ro_calc::Relation;
use ro_codecs::bytes::Bytes;
use ro_sheets::{ColumnFilter, Join, RowFilter, Test, Top};

use super::cells::packed;
use super::globals::{Globals, Service};
use crate::record::Record;
use crate::{ids, text};

#[derive(Default)]
pub(super) struct Filters {
    has_buttons: bool,
    columns: BTreeMap<u32, ColumnFilter>,
}

/// Одна сторона условия. Текст записан после обеих.
enum Side {
    None,
    Known(Relation, String),
    Text(Relation, usize),
    Blank,
    Filled,
}

impl Filters {
    pub fn record(&mut self, record: &Record) -> bool {
        match record.id {
            ids::FILTER_INFO => self.has_buttons = true,
            ids::FILTER => {
                if let Some((column, filter)) = column(record.input()) {
                    self.columns.insert(column, filter);
                }
            }
            _ => return false,
        }
        true
    }

    pub fn finish(self, globals: &Globals, sheet: usize) -> Option<RowFilter> {
        let range = globals.service(Service::Filter, sheet).into_iter().next()?;
        if !self.has_buttons || range.rows() < 2 {
            return None;
        }
        let columns = self.columns.into_iter();
        let columns = columns.map(|(column, filter)| (range.start.column + column, filter));
        Some(RowFilter {
            range,
            columns: columns
                .filter(|(column, _)| *column <= range.end.column)
                .collect(),
        })
    }
}

fn side(input: &mut Bytes) -> Option<Side> {
    let [kind, sign] = input.array()?;
    let data = input.array::<8>()?;
    let mut value = Bytes::new(&data);
    let relation = match sign {
        1 => Relation::Less,
        3 => Relation::LessEqual,
        4 => Relation::Greater,
        5 => Relation::NotEqual,
        6 => Relation::GreaterEqual,
        _ => Relation::Equal,
    };
    Some(match kind {
        0x02 => Side::Known(relation, packed(value.u32()?).to_string()),
        0x04 => Side::Known(relation, value.f64()?.to_string()),
        0x06 => Side::Text(relation, usize::from(data[4])),
        0x08 => {
            let text = match (data[1], data[0]) {
                (0, 0) => "FALSE",
                (0, _) => "TRUE",
                (_, code) => ro_ptg::error_of(code)?.code(),
            };
            Side::Known(relation, text.to_owned())
        }
        0x0C => Side::Blank,
        0x0E => Side::Filled,
        _ => Side::None,
    })
}

fn column(mut input: Bytes) -> Option<(u32, ColumnFilter)> {
    let column = u32::from(input.u16()?);
    let flags = input.u16()?;
    if flags & 0x10 != 0 {
        return Some((
            column,
            ColumnFilter::Top(Top {
                count: u32::from(flags >> 7).clamp(1, 500),
                is_percent: flags & 0x40 != 0,
                is_bottom: flags & 0x20 == 0,
            }),
        ));
    }
    let sides = [side(&mut input)?, side(&mut input)?];
    let mut tests = Vec::new();
    for side in sides {
        let (relation, operand) = match side {
            Side::None => continue,
            Side::Known(relation, operand) => (relation, operand),
            Side::Text(relation, count) => (relation, text::plain(&mut input, count)?),
            Side::Blank => (Relation::Equal, " ".to_owned()),
            Side::Filled => (Relation::NotEqual, " ".to_owned()),
        };
        tests.push(Test { relation, operand });
    }
    let mut tests = tests.into_iter();
    let first = tests.next()?;
    let second = tests.next();
    let is_plain =
        |test: &Test| test.relation == Relation::Equal && !test.operand.contains(['*', '?', '~']);
    let filter = match second {
        None if is_plain(&first) && first.operand == " " => ColumnFilter::Blank,
        None if is_plain(&first) => ColumnFilter::values(BTreeSet::from([first.operand])),
        second => ColumnFilter::Tests {
            first,
            second: second.map(|test| {
                let join = if flags & 3 == 1 { Join::Or } else { Join::And };
                (join, test)
            }),
        },
    };
    Some((column, filter))
}
