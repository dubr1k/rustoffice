//! Сводные, которые Excel построил по модели Power Pivot. Менять их умеет
//! только Excel, а такую же по модели RustOffice можно построить рядом.

use ro_calc::Value;
use ro_i18n::Phrase;
use ro_session::Model as _;

use super::{
    PivotEdit, PivotField, PivotId, PivotOrder, PivotPlace, PivotRule, PivotSource, PivotSpec,
    PivotTable, PivotValueSpec,
};
use crate::{EditError, SheetsTransaction, Workbook};

const NOT_CUBE: Phrase = Phrase::new(
    "это не сводная Excel по модели Power Pivot",
    "this is not an Excel pivot table on the Power Pivot model",
);
const HIERARCHY: Phrase = Phrase::new(
    "в сводной есть иерархия или набор, построить такую же нельзя",
    "the pivot table uses a hierarchy or a set, it cannot be rebuilt",
);
const RULES: Phrase = Phrase::new(
    "в сводной есть отбор, который RustOffice не знает: числа вышли бы другими",
    "the pivot table has a filter RustOffice does not know: the numbers would differ",
);
const LOST: Phrase = Phrase::new(
    "в модели нет значений, по которым отобрана сводная: обновите модель",
    "the model has no values this pivot table is filtered by: refresh the model",
);

/// Что известно о сводной Excel по модели сверх обычных полей.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct PivotCube {
    /// Выбранные значения полей: из фильтра, срезов и самих осей.
    pub members: Vec<(usize, Vec<String>)>,
    /// Условия отбора групп и поля, к которым они относятся.
    #[serde(default)]
    pub rules: Vec<(usize, PivotRule)>,
    /// Среди условий есть такое, которого RustOffice не знает.
    #[serde(default)]
    pub has_unknown: bool,
}

/// Имена в квадратных скобках через точку: `[Продажи].[Город].[Город]`.
fn parts(name: &str) -> Option<Vec<String>> {
    let mut output = Vec::new();
    let mut rest = name.trim();
    loop {
        rest = rest.strip_prefix('[')?;
        let mut own = String::new();
        loop {
            let end = rest.find(']')?;
            own.push_str(&rest[..end]);
            rest = &rest[end + 1..];
            match rest.strip_prefix(']') {
                Some(next) => {
                    own.push(']');
                    rest = next;
                }
                None => break,
            }
        }
        output.push(own);
        match rest.strip_prefix('.') {
            Some(next) => rest = next,
            None => return rest.is_empty().then_some(output),
        }
    }
}

/// Имя поля модели RustOffice: `Продажи[Город]` или `[Мера]`.
fn plain(name: &str) -> Option<String> {
    match parts(name)?.as_slice() {
        [kind, measure] if kind == "Measures" => Some(format!("[{measure}]")),
        [table, column, level] if column == level => Some(format!("{table}[{column}]")),
        _ => None,
    }
}

/// Ключ значения так, как его пишет Excel в `&[…]`.
fn key(value: &Value) -> String {
    match value {
        Value::Number(number) => number.to_string(),
        Value::Text(text) => text.to_lowercase(),
        Value::Bool(flag) => flag.to_string(),
        _ => String::new(),
    }
}

impl Workbook {
    /// Строит по модели RustOffice такую же сводную на новом листе. Исходная не
    /// меняется.
    pub fn copy_cube_pivot(
        &self,
        id: PivotId,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Result<SheetsTransaction, EditError> {
        let own = self.pivot(id).map(|(_, own)| own);
        let own = own.ok_or(EditError::Rule(NOT_CUBE))?;
        let cube = own.cube.as_ref().ok_or(EditError::Rule(NOT_CUBE))?;
        if cube.has_unknown {
            return Err(EditError::Rule(RULES));
        }
        let name = |field: usize| {
            let own = own.fields.get(field);
            own.and_then(|own| plain(&own.name))
                .ok_or(EditError::Rule(HIERARCHY))
        };
        let names = |axis: &[usize]| axis.iter().map(|own| name(*own)).collect::<Result<_, _>>();
        // Поле среза стоит вне осей, в копии его отбор переходит в фильтр.
        let mut pages = own.pages.clone();
        let chosen = cube.members.iter().map(|(field, _)| field);
        for field in chosen.chain(cube.rules.iter().map(|(field, _)| field)) {
            let axes = [&own.rows, &own.columns, &pages];
            if !axes.iter().any(|axis| axis.contains(field)) {
                pages.push(*field);
            }
        }
        let values = own.values.iter().map(|value| {
            Ok(PivotValueSpec {
                field: name(value.field)?,
                show: value.show,
                name: Some(value.name.clone()),
                number: value.number.clone(),
                ..PivotValueSpec::default()
            })
        });
        let spec = PivotSpec {
            name: None,
            rows: names(&own.rows)?,
            columns: names(&own.columns)?,
            pages: names(&pages)?,
            values: values.collect::<Result<_, EditError>>()?,
            values_on_rows: own.values_on_rows,
            form: own.form,
        };
        let mut edit =
            self.add_pivot_until(PivotSource::Model, PivotPlace::NewSheet, &spec, stop)?;
        let mut draft = self.clone();
        for operation in &edit.operations {
            draft.apply(operation)?;
        }
        let mut made = draft.pivots().map(|(_, own)| own);
        let made = made.find(|own| self.pivot(own.id).is_none());
        let made = made.ok_or(EditError::Rule(NOT_CUBE))?;
        let edits = draft.likeness(own, cube, made, &name)?;
        let second = draft.edit_pivot_until(made.id, &edits, stop)?;
        edit.operations.extend(second.operations);
        Ok(edit)
    }
}

impl Workbook {
    /// Правки, после которых копия выглядит и отобрана так же.
    fn likeness(
        &self,
        old: &PivotTable,
        cube: &PivotCube,
        new: &PivotTable,
        name: &impl Fn(usize) -> Result<String, EditError>,
    ) -> Result<Vec<PivotEdit>, EditError> {
        let place = |field: usize| -> Result<usize, EditError> {
            let wanted = name(field)?;
            let found = new.fields.iter().position(|own| own.name == wanted);
            found.ok_or(EditError::Rule(HIERARCHY))
        };
        let mut output = vec![
            PivotEdit::RowTotals(old.row_totals),
            PivotEdit::ColumnTotals(old.column_totals),
            PivotEdit::Style(old.style.clone()),
            PivotEdit::Captions(old.captions.clone()),
        ];
        for (field, members) in &cube.members {
            let at = place(*field)?;
            let wanted: Vec<String> = members.iter().map(|own| own.to_lowercase()).collect();
            let items = new.fields[at].items.iter().enumerate();
            let hidden: Vec<usize> = items
                .filter(|(_, item)| !wanted.contains(&key(&item.value)))
                .map(|(at, _)| at)
                .collect();
            if new.fields[at].items.len() - hidden.len() != wanted.len() {
                return Err(EditError::Rule(LOST));
            }
            output.push(PivotEdit::Hide { field: at, hidden });
        }
        for field in old.rows.iter().chain(&old.columns) {
            let (own, at): (&PivotField, usize) = (&old.fields[*field], place(*field)?);
            if own.order != PivotOrder::Manual && own.order != new.fields[at].order {
                output.push(PivotEdit::Order {
                    field: at,
                    order: own.order,
                });
            }
            if own.has_subtotal != new.fields[at].has_subtotal {
                output.push(PivotEdit::Subtotal(at, own.has_subtotal));
            }
        }
        for (field, rule) in &cube.rules {
            let at = place(*field)?;
            if old.rows.contains(field) || old.columns.contains(field) {
                let rule = Some(rule.clone());
                output.push(PivotEdit::Rule { field: at, rule });
                continue;
            }
            // В фильтре условий нет: остаются значения, которые ему подходят.
            if rule.value().is_some() {
                return Err(EditError::Rule(RULES));
            }
            let own = &new.fields[at];
            let hidden = (0..).zip(&own.items).filter(|(_, item)| {
                !rule.keeps(item, &self.pivot_item(own, item), self.pivot_words())
            });
            let hidden = hidden.map(|(at, _)| at).collect();
            output.push(PivotEdit::Hide { field: at, hidden });
        }
        // Если ни одна группа не раскрыта, не раскрываются они и в копии.
        let depth = old.row_lines.iter().map(|own| own.path.len()).max();
        let depth = depth.filter(|own| (1..old.rows.len()).contains(own));
        if let Some(depth) = depth {
            let field = place(old.rows[depth - 1])?;
            let items = 0..new.fields[field].items.len();
            output.extend(items.map(|item| PivotEdit::Collapse {
                field,
                item,
                is_collapsed: true,
            }));
        }
        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unique_names_become_model_fields() {
        for (name, wanted) in [
            ("[Продажи].[Город].[Город]", Some("Продажи[Город]")),
            ("[Measures].[Sum of a]]b]", Some("[Sum of a]b]")),
            ("[T].[Календарь].[Год]", None),
            ("Город", None),
        ] {
            assert_eq!(plain(name).as_deref(), wanted, "{name}");
        }
    }
}
