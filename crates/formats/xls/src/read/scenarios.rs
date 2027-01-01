//! В BIFF8 за списком сценариев идут отдельные записи для каждого из них.
//! Изменяемые ячейки, их значения и числовые форматы идут тремя массивами.

use std::collections::HashSet;

use ro_calc::Value;
use ro_codecs::bytes::Bytes;
use ro_sheets::Scenario;

use crate::lost::{Loss, Lost};
use crate::record::Record;
use crate::{ids, text};

#[derive(Default)]
pub(super) struct Scenarios {
    expected: Option<usize>,
    names: HashSet<String>,
    items: Vec<Scenario>,
}

impl Scenarios {
    pub fn record(&mut self, record: &Record, country: u16, lost: &mut Lost) -> bool {
        let mut input = record.input();
        match record.id {
            ids::SCENARIO_LIST if self.expected.is_none() => {
                let count = input.u16();
                // За номерами текущего и показанного сценария идёт список
                // диапазонов, выбранных в Excel для сводного отчёта.
                let ranges = input.skip(4).and_then(|_| input.u16());
                self.expected = match (count, ranges) {
                    (Some(count), Some(ranges)) => {
                        if ranges > 0 {
                            lost.add(Loss::ScenarioLayout);
                        }
                        Some(usize::from(count))
                    }
                    _ => {
                        lost.add(Loss::Scenario);
                        Some(0)
                    }
                };
            }
            ids::SCENARIO
                if self.items.len() < self.expected.unwrap_or(0).min(250)
                    && record.breaks.is_empty() =>
            {
                if let Some(item) = scenario(input, country, lost)
                    && self.names.insert(item.name.to_lowercase())
                {
                    self.items.push(item);
                } else {
                    lost.add(Loss::Scenario);
                }
            }
            ids::SCENARIO_LIST | ids::SCENARIO => lost.add(Loss::Scenario),
            _ => return false,
        }
        true
    }

    pub fn finish(self, lost: &mut Lost) -> Vec<Scenario> {
        if self.items.len() != self.expected.unwrap_or(0) {
            lost.add(Loss::Scenario);
        }
        self.items
    }
}

fn scenario(mut input: Bytes, country: u16, lost: &mut Lost) -> Option<Scenario> {
    let count = usize::from(input.u16()?);
    if !(1..=32).contains(&count) {
        return None;
    }
    let [locked, hidden, name, comment, user] = input.array()?;
    let name = text::plain(&mut input, usize::from(name))?;
    if name.trim().is_empty() {
        return None;
    }
    let mut field = |size| {
        if size == 0 {
            return Some(String::new());
        }
        let text = text::long(&mut input)?;
        (text.encode_utf16().count() == usize::from(size)).then_some(text)
    };
    let user = field(user)?;
    let comment = field(comment)?;
    let mut cells = Vec::with_capacity(count);
    for _ in 0..count {
        let cell = super::cells::cell(&mut input)?;
        // Адрес с дополнительными признаками нельзя считать обычной ячейкой.
        if cell.column > 255 || cells.iter().any(|(own, _)| *own == cell) {
            return None;
        }
        cells.push((cell, Value::Blank));
    }
    for (_, value) in &mut cells {
        let text = text::long(&mut input)?;
        *value = ro_xlsx::scenario_value(&text);
        // Calc для русского региона записывает десятичные числа с запятой.
        if country == 7
            && text.contains(',')
            && !text.contains('.')
            && let Value::Number(number) = ro_xlsx::scenario_value(&text.replace(',', "."))
        {
            *value = Value::Number(number);
        }
    }
    let formats = input.take(count * 2)?;
    if formats.iter().any(|byte| *byte != 0) {
        lost.add(Loss::ScenarioLayout);
    }
    input.is_empty().then_some(Scenario {
        name,
        comment,
        user,
        cells,
        is_locked: locked != 0,
        is_hidden: hidden != 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ro_calc::Cell;

    #[test]
    fn custom_input_format_and_report_range_are_not_silently_discarded() {
        let record = |id, data: Vec<u8>| Record {
            id,
            data: data.into(),
            breaks: Vec::new(),
        };
        for (report, format) in [(0, 0), (0, 14), (1, 0)] {
            let mut list = vec![1, 0, 0, 0, 0, 0, report, 0];
            if report > 0 {
                list.extend([1, 0, 1, 0, 2, 0, 2, 0]);
            }
            let item = vec![
                1, 0, 1, 0, 1, 0, 0, 0, b'X', 1, 0, 1, 0, 1, 0, 0, b'7', format, 0,
            ];
            let mut reader = Scenarios::default();
            let mut lost = Lost::default();
            reader.record(&record(ids::SCENARIO_LIST, list), 1, &mut lost);
            reader.record(&record(ids::SCENARIO, item), 1, &mut lost);
            let items = reader.finish(&mut lost);
            assert_eq!(items[0].cells, [(Cell::new(1, 1), Value::Number(7.))]);
            assert_eq!(lost.phrases().is_empty(), report == 0 && format == 0);
        }
    }

    #[test]
    fn russian_calc_decimals_and_no_comment() {
        // Один ввод B2, автор Calc, без примечания.
        let data = [
            1, 0, 1, 0, 1, 0, 4, 0, b'X', 4, 0, 0, b'C', b'a', b'l', b'c', 1, 0, 1, 0, 4, 0, 0,
            b'1', b'0', b',', b'5', 0, 0,
        ];
        let own = scenario(Bytes::new(&data), 7, &mut Lost::default()).unwrap();
        assert_eq!(own.cells, [(Cell::new(1, 1), Value::Number(10.5))]);
        assert_eq!(
            scenario(Bytes::new(&data), 1, &mut Lost::default())
                .unwrap()
                .cells[0]
                .1,
            Value::text("10,5")
        );
        for size in 0..data.len() {
            assert!(scenario(Bytes::new(&data[..size]), 7, &mut Lost::default()).is_none());
        }
    }
}
