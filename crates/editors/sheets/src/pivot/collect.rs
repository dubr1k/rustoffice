//! Группы, собранные вручную из отдельных значений поля.

use std::collections::HashSet;

use ro_calc::{Cell, Range, Value};
use ro_i18n::{Language, Phrase};

use super::records::Key;
use super::steps::GroupBy;
use super::{LineKind, PivotField, PivotForm, PivotGroup, PivotSource, PivotTable};
use crate::EditError;

const NOT_ITEMS: Phrase = Phrase::new(
    "значения этого поля нельзя собрать в группу: даты и диапазоны группируются отдельно",
    "the items of this field cannot be grouped: dates and ranges are grouped separately",
);
const TOO_FEW: Phrase = Phrase::new(
    "для группы нужны хотя бы два значения поля",
    "a group needs at least two items of the field",
);
const NO_ITEM: Phrase = Phrase::new(
    "в поле сводной нет такого значения",
    "the pivot field has no such item",
);
const TAKEN: Phrase = Phrase::new(
    "группа или значение с таким именем уже есть",
    "a group or an item with this name already exists",
);
const NO_GROUP: Phrase = Phrase::new(
    "у поля нет собранных групп",
    "the field has no manual groups",
);

/// Группы поля и значения, которые в них входят.
#[derive(Default)]
struct Sets {
    groups: Vec<Value>,
    places: Vec<(Value, usize)>,
}

impl Sets {
    fn of(group: Option<&PivotGroup>) -> Self {
        match group.map(|own| &own.by) {
            Some(GroupBy::Items { groups, places }) => Self {
                groups: groups.clone(),
                places: places.clone(),
            },
            _ => Self::default(),
        }
    }

    /// Значения столбца за выбранными подписями: группа отдаёт все свои.
    fn members(&self, items: &[Value]) -> Vec<Value> {
        let mut output = Vec::new();
        for item in items {
            let key = Key::new(item);
            let before = output.len();
            let own = self.places.iter();
            let own = own.filter(|(_, place)| Key::new(&self.groups[*place]) == key);
            output.extend(own.map(|(value, _)| value.clone()));
            if output.len() == before {
                output.push(item.clone());
            }
        }
        let mut known = HashSet::new();
        output.retain(|own| known.insert(Key::new(own)));
        output
    }

    fn release(&mut self, values: &[Value]) {
        let values: HashSet<Key> = values.iter().map(Key::new).collect();
        self.places
            .retain(|(value, _)| !values.contains(&Key::new(value)));
        // Пустые группы уходят, номера остальных сдвигаются.
        let mut groups = Vec::new();
        let mut moved = vec![None; self.groups.len()];
        for (_, place) in &mut self.places {
            let new = *moved[*place].get_or_insert_with(|| {
                groups.push(self.groups[*place].clone());
                groups.len() - 1
            });
            *place = new;
        }
        self.groups = groups;
    }

    fn join(&mut self, values: Vec<Value>, name: String) {
        self.release(&values);
        let place = self.groups.len();
        self.groups.push(Value::text(name));
        self.places
            .extend(values.into_iter().map(|value| (value, place)));
    }

    /// Каждое значение осталось само по себе.
    fn is_idle(&self) -> bool {
        let mut places = self.places.iter();
        places.all(|(value, place)| Key::new(value) == Key::new(&self.groups[*place]))
    }

    fn into_group(self, base: &str) -> PivotGroup {
        PivotGroup {
            base: base.to_owned(),
            by: GroupBy::Items {
                groups: self.groups,
                places: self.places,
            },
        }
    }
}

impl PivotGroup {
    /// Ручные группы в едином виде: без одиночных значений и по порядку. Файл
    /// перечисляет и те значения, которые остались сами по себе.
    pub fn tidy(&self) -> Self {
        let mut sets = Sets::of(Some(self));
        if !self.is_manual() {
            return self.clone();
        }
        let groups = sets.groups.clone();
        let is_alone = |own: &(Value, usize)| Key::new(&own.0) == Key::new(&groups[own.1]);
        sets.places.retain(|own| !is_alone(own));
        sets.places
            .sort_by_cached_key(|own| format!("{:?}", Key::new(&own.0)));
        sets.release(&[]);
        sets.into_group(&self.base)
    }

    /// Собраны ли под этой подписью другие значения.
    pub fn gathers(&self, label: &Value) -> bool {
        let sets = Sets::of(Some(self));
        let key = Key::new(label);
        sets.places
            .iter()
            .any(|(value, place)| Key::new(&sets.groups[*place]) == key && Key::new(value) != key)
    }

    /// Собрана ли группа вручную.
    pub fn is_manual(&self) -> bool {
        matches!(self.by, GroupBy::Items { .. })
    }
}

impl PivotTable {
    /// Поле и номера его значений, подписи которых стоят в этих ячейках. Если
    /// задеты подписи разных полей, берётся внешнее: между его группами стоят
    /// их собственные строки.
    pub fn labels_in(&self, area: Range) -> Option<(usize, Vec<usize>)> {
        let mut found: Vec<(usize, Vec<usize>)> = Vec::new();
        let (start, end) = (self.range.start, self.range.end);
        let rows = area.start.row.max(start.row)..=area.end.row.min(end.row);
        let columns = area.start.column.max(start.column)..=area.end.column.min(end.column);
        for row in rows {
            for column in columns.clone() {
                let cell = Cell::new(row - start.row, column - start.column);
                let Some((field, item)) = self.label_at(cell) else {
                    continue;
                };
                match found.iter_mut().find(|own| own.0 == field) {
                    Some((_, items)) if items.contains(&item) => {}
                    Some((_, items)) => items.push(item),
                    None => found.push((field, vec![item])),
                }
            }
        }
        let level = |field: usize| {
            let axes = [&self.rows, &self.columns].into_iter();
            let mut places = axes.filter_map(|axis| axis.iter().position(|own| *own == field));
            places.next()
        };
        found.into_iter().min_by_key(|own| level(own.0))
    }

    /// Поле и значение подписи. Ячейка считается от угла сводной.
    fn label_at(&self, cell: Cell) -> Option<(usize, usize)> {
        if cell.row < self.header_rows {
            let line = cell.column.checked_sub(self.label_columns)?;
            let line = self.column_lines.get(line as usize)?;
            let level = cell.row.checked_sub(1)? as usize;
            let is_item = line.kind == LineKind::Item;
            let item = line.path.get(level).filter(|_| is_item)?;
            return Some((*self.columns.get(level)?, *item));
        }
        if cell.column >= self.label_columns {
            return None;
        }
        let line = self.row_lines.get((cell.row - self.header_rows) as usize)?;
        let level = match self.form {
            PivotForm::Compact => {
                let is_value = self.splits_rows() && !line.is_title;
                line.path.len().checked_sub(1).filter(|_| !is_value)?
            }
            _ => cell.column as usize,
        };
        let item = line.path.get(level);
        let item = item.filter(|_| line.kind == LineKind::Item)?;
        Some((*self.rows.get(level)?, *item))
    }

    /// Столбец, значения которого собирают, и готовое поле с группами.
    fn manual(&self, field: usize) -> Result<(usize, Option<usize>), EditError> {
        let own = &self.fields[field];
        let same = |a: &str, b: &str| a.to_lowercase() == b.to_lowercase();
        let base = match &own.group {
            None => own.name.as_str(),
            Some(group) if group.is_manual() => group.base.as_str(),
            Some(_) => return Err(EditError::Rule(NOT_ITEMS)),
        };
        let mut fields = self.fields.iter();
        let at = fields.position(|own| same(&own.name, base));
        let at = at.ok_or(EditError::Rule(NOT_ITEMS))?;
        let column = &self.fields[at];
        let is_wrong = column.is_date || column.formula.is_some() || column.is_measure;
        if is_wrong || self.source == PivotSource::Model {
            return Err(EditError::Rule(NOT_ITEMS));
        }
        let known = self.fields.iter().position(|own| {
            let group = own.group.as_ref();
            group.is_some_and(|group| group.is_manual() && same(&group.base, base))
        });
        Ok((at, known))
    }

    /// Собирает значения поля в группу. Без имени группа получает номер.
    /// Выбранная группа отдаёт новой все свои значения.
    pub(super) fn join(
        &mut self,
        field: usize,
        items: &[Value],
        name: Option<&str>,
        language: Language,
    ) -> Result<(), EditError> {
        let (base, known) = self.manual(field)?;
        let title = self.fields[base].name.clone();
        let mut sets = Sets::of(known.and_then(|at| self.fields[at].group.as_ref()));
        let values = match known == Some(field) {
            true => sets.members(items),
            false => items.to_vec(),
        };
        let all: HashSet<Key> = self.fields[base]
            .items
            .iter()
            .map(|own| Key::new(&own.value))
            .collect();
        if !all.is_empty() && !values.iter().all(|own| all.contains(&Key::new(own))) {
            return Err(EditError::Rule(NO_ITEM));
        }
        let chosen: HashSet<Key> = values.iter().map(Key::new).collect();
        if chosen.len() < 2 {
            return Err(EditError::Rule(TOO_FEW));
        }
        sets.release(&values);
        // Подписи, которые останутся рядом с новой группой.
        let grouped: HashSet<Key> = sets.places.iter().map(|(own, _)| Key::new(own)).collect();
        let alone = all
            .iter()
            .filter(|own| !chosen.contains(own) && !grouped.contains(own));
        let taken: HashSet<Key> = sets
            .groups
            .iter()
            .map(Key::new)
            .chain(alone.cloned())
            .collect();
        let is_free = |name: &str| !taken.contains(&Key::new(&Value::text(name)));
        let name = match name.map(str::trim).filter(|own| !own.is_empty()) {
            Some(name) if is_free(name) => name.to_owned(),
            Some(_) => return Err(EditError::Rule(TAKEN)),
            None => {
                let word = language.pick("Группа", "Group");
                let mut names = (1..).map(|number: u32| format!("{word}{number}"));
                names.find(|own| is_free(own)).unwrap_or_default()
            }
        };
        sets.join(values, name);
        let group = Some(sets.into_group(&title));
        let place = match known {
            Some(at) => {
                self.fields[at].group = group;
                at
            }
            None => {
                let free = |name: &String| {
                    let wanted = name.to_lowercase();
                    self.fields
                        .iter()
                        .all(|own| own.name.to_lowercase() != wanted)
                };
                let mut names = (2..).map(|number: u32| format!("{title}{number}"));
                let name = names.find(free).unwrap_or_default();
                self.fields.push(PivotField {
                    group,
                    ..PivotField::new(&name)
                });
                self.fields.len() - 1
            }
        };
        // Группы стоят снаружи своих значений.
        let mut axes = [&mut self.rows, &mut self.columns, &mut self.pages];
        if !axes.iter().any(|axis| axis.contains(&place)) {
            for axis in &mut axes {
                if let Some(at) = axis.iter().position(|own| *own == base) {
                    axis.insert(at, place);
                }
            }
        }
        Ok(())
    }

    /// Разбирает группы, в которых стоят эти подписи. Без подписей — все.
    /// Поле без групп уходит из сводной.
    pub(super) fn release(&mut self, field: usize, items: &[Value]) -> Result<(), EditError> {
        let (base, known) = self.manual(field)?;
        let at = known.ok_or(EditError::Rule(NO_GROUP))?;
        let mut sets = Sets::of(self.fields[at].group.as_ref());
        let values = match items.is_empty() {
            true => sets.places.iter().map(|(own, _)| own.clone()).collect(),
            false if field == at => sets.members(items),
            false => items.to_vec(),
        };
        sets.release(&values);
        if !sets.is_idle() {
            let base = self.fields[base].name.clone();
            self.fields[at].group = Some(sets.into_group(&base));
        } else if self.fields[at].is_derived() {
            let mut index = 0;
            self.keep_fields(|_| {
                index += 1;
                index - 1 != at
            });
        } else {
            self.fields[at].group = None;
            self.fields[at].items.clear();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(all: &[&str]) -> Vec<Value> {
        all.iter().map(|own| Value::text(*own)).collect()
    }

    #[test]
    fn groups_gather_and_release_their_values() {
        let mut sets = Sets::default();
        sets.join(texts(&["Омск", "Тверь"]), "Юг".to_owned());
        sets.join(texts(&["Тула", "Псков"]), "Север".to_owned());
        // Группа отдаёт свои значения, одиночное значение остаётся собой.
        let members = sets.members(&texts(&["юг", "Курск"]));
        assert_eq!(members, texts(&["Омск", "Тверь", "Курск"]));
        sets.join(members, "Все".to_owned());
        assert_eq!(sets.groups, texts(&["Север", "Все"]));
        sets.release(&texts(&["Тула", "Псков"]));
        assert_eq!(sets.groups, texts(&["Все"]));
        assert!(sets.places.iter().all(|(_, place)| *place == 0) && !sets.is_idle());
        sets.release(&texts(&["Омск", "Тверь", "Курск"]));
        assert!(sets.is_idle() && sets.groups.is_empty());
    }
}
