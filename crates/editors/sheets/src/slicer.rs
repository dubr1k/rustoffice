//! Срезы: кнопки со значениями поля сводной. Отбор хранит сама сводная, срез
//! только показывает его и меняет.

use ro_calc::{Cell, CellKey, SheetId, Value};
use ro_i18n::Phrase;

use crate::anchors::{check_anchor, moved, resized};
use crate::{
    ChartAnchor, Corner, EditError, Operation, PivotEdit, PivotField, PivotId, PivotTable,
    Placement, SheetsTransaction, Workbook,
};

/// Размер нового среза в пунктах, как в Excel.
const SIZE: (f64, f64) = (144.0, 187.2);
/// Больше столбцов Excel на срезе не показывает.
const MAX_COLUMNS: u32 = 20_000;

const UNKNOWN: Phrase = Phrase::new("такого среза нет", "no such slicer");
const MODEL: Phrase = Phrase::new(
    "срез работает со сводной по листу, в сводной по модели поставьте поле в фильтр",
    "slicers work with sheet pivot tables, put the field in the filter of a model pivot table",
);
const GROUP: Phrase = Phrase::new(
    "срез по группе дат не ставится, отберите значения в самом поле",
    "a slicer cannot use a date group, choose the items in the field itself",
);
const NO_FIELD: Phrase = Phrase::new(
    "в сводной нет такого поля",
    "the pivot table has no such field",
);
const OTHER_DATA: Phrase = Phrase::new(
    "срез связывает только сводные с общими данными",
    "a slicer connects only pivot tables that share their data",
);
const LAST: Phrase = Phrase::new(
    "срезу нужна хотя бы одна сводная",
    "a slicer needs at least one pivot table",
);
const COLUMNS: Phrase = Phrase::new(
    "у среза от 1 до 20 000 столбцов",
    "a slicer has 1 to 20,000 columns",
);
const NO_VALUE: Phrase = Phrase::new(
    "в срезе нет такого значения",
    "the slicer has no such value",
);

/// Почему лист не копируется и не удаляется.
pub(crate) const SLICER: Phrase = Phrase::new(
    "срез на листе. Сначала удалите его",
    "a slicer on the sheet. Delete it first",
);

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    Default,
    serde::Serialize,
    serde::Deserialize,
)]
pub struct SlicerId(pub u32);

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Slicer {
    pub id: SlicerId,
    /// Имя объекта на листе. В книге не повторяется.
    pub name: String,
    pub caption: String,
    /// Имя общего отбора. Срезы с одним именем показывают одно и то же.
    pub cache: String,
    pub pivots: Vec<PivotId>,
    /// Имя столбца источника.
    pub field: String,
    pub anchor: ChartAnchor,
    pub placement: Placement,
    /// Во сколько столбцов стоят кнопки.
    pub columns: u32,
    pub has_header: bool,
    pub style: Option<String>,
    /// Высота кнопки в пунктах.
    pub row_height: f64,
    /// Номер привязки в исходном файле.
    pub origin: Option<usize>,
}

impl Slicer {
    pub const STYLE: &str = "SlicerStyleLight1";
    pub const ROW_HEIGHT: f64 = 19.0;

    /// Ячейка под левым верхним углом.
    pub fn cell(&self) -> Cell {
        let (ChartAnchor::Cells { from, .. } | ChartAnchor::Sized { from, .. }) = &self.anchor;
        from.cell
    }
}

/// Кнопка среза.
#[derive(Debug, Clone, PartialEq)]
pub struct SlicerItem {
    pub label: String,
    pub value: Value,
    pub is_on: bool,
    /// Остальной отбор не оставил записей с этим значением.
    pub is_empty: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum SlicerEdit {
    /// Показанные значения. Пустой список показывает все.
    Pick(Vec<Value>),
    /// Новое место, посчитанное по экрану.
    Place(ChartAnchor),
    Move(Cell),
    /// Размер в пунктах.
    Size(f64, f64),
    Caption(String),
    Columns(u32),
    Header(bool),
    Style(Option<String>),
    /// Подключает сводную с теми же данными или отключает её.
    Connect(PivotId, bool),
    Remove,
}

fn field_in(pivot: &PivotTable, name: &str) -> Option<usize> {
    let name = name.to_lowercase();
    let mut fields = pivot.fields.iter();
    fields.position(|field| field.name.to_lowercase() == name)
}

impl Workbook {
    pub fn slicers(&self) -> impl Iterator<Item = (SheetId, &Slicer)> {
        let layouts = self.layouts.iter();
        layouts.flat_map(|layout| layout.slicers.iter().map(|own| (layout.id, own)))
    }

    pub fn slicer(&self, id: SlicerId) -> Option<(SheetId, &Slicer)> {
        self.slicers().find(|(_, own)| own.id == id)
    }

    fn slicer_field(&self, own: &Slicer) -> Option<(&PivotTable, &PivotField)> {
        let (_, pivot) = self.pivot(*own.pivots.first()?)?;
        Some((pivot, &pivot.fields[field_in(pivot, &own.field)?]))
    }

    /// Кнопки среза. Значения без записей стоят в конце, как в Excel.
    pub fn slicer_items(&self, own: &Slicer) -> Vec<SlicerItem> {
        let Some((_, field)) = self.slicer_field(own) else {
            return Vec::new();
        };
        let items = field.items.iter().map(|item| SlicerItem {
            label: self.pivot_item(field, item),
            value: item.value.clone(),
            is_on: !item.is_hidden,
            is_empty: item.is_empty,
        });
        let (mut full, empty): (Vec<_>, Vec<_>) = items.partition(|item| !item.is_empty);
        full.extend(empty);
        full
    }

    /// Показаны ли не все значения.
    pub fn is_slicing(&self, own: &Slicer) -> bool {
        let field = self.slicer_field(own);
        field.is_some_and(|(_, field)| field.is_filtered())
    }

    /// Ставит срез по полю сводной. Без `at` он встаёт справа от неё.
    pub fn add_slicer(
        &self,
        pivot: PivotId,
        field: usize,
        at: Option<CellKey>,
    ) -> Result<SheetsTransaction, EditError> {
        let (home, own) = self.pivot(pivot).ok_or(EditError::Rule(NO_FIELD))?;
        let known = own.fields.get(field).ok_or(EditError::Rule(NO_FIELD))?;
        if own.source == crate::PivotSource::Model {
            return Err(EditError::Rule(MODEL));
        }
        if known.group.is_some() {
            return Err(EditError::Rule(GROUP));
        }
        let edits = [PivotEdit::Slicer(field, true)];
        let mut operations = self.edit_pivot(pivot, &edits)?.operations;
        let at = at.unwrap_or_else(|| {
            let column = own.range.end.column.saturating_add(2);
            let is_inside = column + 6 < ro_calc::MAX_COLUMNS;
            let row = own.range.start.row;
            let column = if is_inside {
                column
            } else {
                own.range.start.column
            };
            CellKey::new(home, Cell::new(row, column))
        });
        // Второй срез по тому же полю показывает тот же отбор.
        let same = self.slicers().map(|(_, own)| own).find(|own| {
            own.pivots.contains(&pivot) && own.field.to_lowercase() == known.name.to_lowercase()
        });
        let cache = match same {
            Some(own) => own.cache.clone(),
            None => {
                let name = self.free_cache_name(&known.name);
                operations.push(Operation::SetName {
                    name: name.clone(),
                    scope: None,
                    // Имя без значения показывает прежним версиям Excel,
                    // что оно занято.
                    formula: Some("#N/A".into()),
                });
                name
            }
        };
        let title = known.title().to_owned();
        let is_free = |name: &String| self.slicers().all(|(_, own)| own.name != *name);
        let mut names = std::iter::once(title.clone())
            .chain((1..).map(|number: u32| format!("{title} {number}")));
        let ids = self.slicers().map(|(_, own)| own.id.0);
        let mut slicers = self.slicers_on(at.sheet).to_vec();
        slicers.push(Slicer {
            id: SlicerId(self.lane.next(ids.chain([0]))),
            name: names.find(is_free).unwrap_or_default(),
            caption: title,
            cache,
            pivots: same.map_or(vec![pivot], |own| own.pivots.clone()),
            field: known.name.clone(),
            anchor: check_anchor(ChartAnchor::Sized {
                from: Corner {
                    cell: at.cell,
                    ..Corner::default()
                },
                width: SIZE.0,
                height: SIZE.1,
            })?,
            placement: Placement::Move,
            columns: 1,
            has_header: true,
            style: Some(Slicer::STYLE.to_owned()),
            row_height: Slicer::ROW_HEIGHT,
            origin: None,
        });
        operations.push(Operation::SetSlicers {
            sheet: at.sheet,
            slicers,
        });
        let label = Phrase::new("Вставка среза", "Insert slicer");
        Ok(SheetsTransaction::new(label, operations))
    }

    pub fn slicers_on(&self, sheet: SheetId) -> &[Slicer] {
        self.layout(sheet)
            .map_or(&[], |layout| layout.slicers.as_slice())
    }

    /// Имя общего отбора: `Slicer_Город`.
    fn free_cache_name(&self, field: &str) -> String {
        let plain = |symbol: char| match symbol.is_alphanumeric() {
            true => symbol,
            false => '_',
        };
        let stem: String = field.chars().take(100).map(plain).collect();
        let is_free = |name: &String| {
            let name = name.to_lowercase();
            let names = self.book.names().iter();
            let mut names = names.map(|own| own.name.to_lowercase());
            let tables = self.book.tables().iter();
            let mut tables = tables.map(|own| own.name.to_lowercase());
            names.all(|own| own != name)
                && tables.all(|own| own != name)
                && self
                    .slicers()
                    .all(|(_, own)| own.cache.to_lowercase() != name)
        };
        let mut names = std::iter::once(format!("Slicer_{stem}"))
            .chain((1..).map(|number: u32| format!("Slicer_{stem}{number}")));
        names.find(is_free).unwrap_or_default()
    }

    pub fn edit_slicer(
        &self,
        id: SlicerId,
        edit: &SlicerEdit,
    ) -> Result<SheetsTransaction, EditError> {
        let (sheet, own) = self.slicer(id).ok_or(EditError::Rule(UNKNOWN))?;
        let mut new = own.clone();
        match edit {
            SlicerEdit::Pick(values) => return self.pick(own, values),
            SlicerEdit::Connect(pivot, is_on) => return self.connect(own, *pivot, *is_on),
            SlicerEdit::Remove => return self.remove_slicer(sheet, own),
            SlicerEdit::Place(anchor) => new.anchor = check_anchor(*anchor)?,
            SlicerEdit::Move(cell) => new.anchor = check_anchor(moved(own.anchor, *cell))?,
            SlicerEdit::Size(width, height) => {
                new.anchor = check_anchor(resized(own.anchor, *width, *height))?;
            }
            SlicerEdit::Caption(text) => new.caption = crate::picture::description(text)?,
            SlicerEdit::Columns(count) if !(1..=MAX_COLUMNS).contains(count) => {
                return Err(EditError::Rule(COLUMNS));
            }
            SlicerEdit::Columns(count) => new.columns = *count,
            SlicerEdit::Header(shown) => new.has_header = *shown,
            SlicerEdit::Style(style) => new.style.clone_from(style),
        }
        if new.anchor != own.anchor && matches!(new.anchor, ChartAnchor::Sized { .. }) {
            new.placement = Placement::Move;
        }
        let mut operations = Vec::new();
        if new != *own {
            let mut slicers = self.slicers_on(sheet).to_vec();
            slicers.iter_mut().for_each(|known| {
                if known.id == id {
                    known.clone_from(&new);
                }
            });
            operations.push(Operation::SetSlicers { sheet, slicers });
        }
        let label = Phrase::new("Изменение среза", "Change slicer");
        Ok(SheetsTransaction::new(label, operations))
    }

    /// Правка одного поля у всех сводных среза.
    fn slice(
        &self,
        pivots: &[PivotId],
        name: &str,
        edit: &dyn Fn(usize) -> PivotEdit,
    ) -> Result<SheetsTransaction, EditError> {
        let mut changes = Vec::new();
        for id in pivots {
            let (_, pivot) = self.pivot(*id).ok_or(EditError::Rule(NO_FIELD))?;
            let field = field_in(pivot, name).ok_or(EditError::Rule(NO_FIELD))?;
            changes.push((*id, vec![edit(field)]));
        }
        self.edit_pivots(&changes, &|| false)
    }

    fn pick(&self, own: &Slicer, values: &[Value]) -> Result<SheetsTransaction, EditError> {
        let items = self.slicer_items(own);
        let is_known = |value: &Value| items.iter().any(|item| item.value == *value);
        if !values.iter().all(is_known) {
            return Err(EditError::Rule(NO_VALUE));
        }
        let shown = match values.is_empty() {
            true => items.into_iter().map(|item| item.value).collect(),
            false => values.to_vec(),
        };
        self.slice(&own.pivots, &own.field, &|field| PivotEdit::Show {
            field,
            values: shown.clone(),
        })
    }

    fn connect(
        &self,
        own: &Slicer,
        pivot: PivotId,
        is_on: bool,
    ) -> Result<SheetsTransaction, EditError> {
        let mut pivots = own.pivots.clone();
        pivots.retain(|known| *known != pivot);
        let mut output = if is_on {
            let (first, field) = self.slicer_field(own).ok_or(EditError::Rule(UNKNOWN))?;
            let (_, other) = self.pivot(pivot).ok_or(EditError::Rule(NO_FIELD))?;
            if first.cache != other.cache {
                return Err(EditError::Rule(OTHER_DATA));
            }
            pivots.push(pivot);
            let items = field.items.clone();
            let place = field_in(other, &own.field).ok_or(EditError::Rule(NO_FIELD))?;
            let edits = vec![
                PivotEdit::Slicer(place, true),
                PivotEdit::Items {
                    field: place,
                    items,
                },
            ];
            self.edit_pivots(&[(pivot, edits)], &|| false)?
        } else {
            if pivots.is_empty() {
                return Err(EditError::Rule(LAST));
            }
            self.slice(&[pivot], &own.field, &|field| {
                PivotEdit::Slicer(field, false)
            })?
        };
        // Связь общая для всех срезов с этим отбором.
        for layout in &self.layouts {
            let mut slicers = layout.slicers.clone();
            for known in slicers.iter_mut().filter(|known| known.cache == own.cache) {
                known.pivots.clone_from(&pivots);
            }
            if slicers != layout.slicers {
                output.operations.push(Operation::SetSlicers {
                    sheet: layout.id,
                    slicers,
                });
            }
        }
        Ok(output)
    }

    fn remove_slicer(&self, sheet: SheetId, own: &Slicer) -> Result<SheetsTransaction, EditError> {
        let mut slicers = self.slicers_on(sheet).to_vec();
        slicers.retain(|known| known.id != own.id);
        let mut operations = vec![Operation::SetSlicers { sheet, slicers }];
        let mut others = self.slicers().filter(|(_, known)| known.id != own.id);
        if others.all(|(_, known)| known.cache != own.cache) {
            let edit = |field| PivotEdit::Slicer(field, false);
            let released = self.slice(&own.pivots, &own.field, &edit)?;
            operations.extend(released.operations);
            operations.extend(self.forget_cache(&own.cache));
        }
        let label = Phrase::new("Удаление среза", "Delete slicer");
        Ok(SheetsTransaction::new(label, operations))
    }

    /// Имя отбора, у которого больше нет срезов.
    fn forget_cache(&self, cache: &str) -> Option<Operation> {
        let known = |own: &&ro_calc::DefinedName| {
            own.scope.is_none() && own.name.to_lowercase() == cache.to_lowercase()
        };
        let own = self.book.names().iter().find(known)?;
        Some(Operation::SetName {
            name: own.name.clone(),
            scope: None,
            formula: None,
        })
    }

    /// Срезы удаляемой сводной уходят, если других сводных у них нет.
    pub(crate) fn leave_slicers(&self, id: PivotId, operations: &mut Vec<Operation>) {
        let mut gone: Vec<&str> = Vec::new();
        for layout in &self.layouts {
            let mut slicers = layout.slicers.clone();
            release(&mut slicers, &|pivot| pivot != id);
            if slicers == layout.slicers {
                continue;
            }
            let lost = layout.slicers.iter();
            let lost = lost.filter(|own| slicers.iter().all(|new| new.id != own.id));
            for own in lost {
                if !gone.contains(&own.cache.as_str()) {
                    gone.push(&own.cache);
                }
            }
            operations.push(Operation::SetSlicers {
                sheet: layout.id,
                slicers,
            });
        }
        operations.extend(
            gone.into_iter()
                .filter_map(|cache| self.forget_cache(cache)),
        );
    }

    pub(crate) fn apply_slicers(
        &mut self,
        sheet: SheetId,
        slicers: &[Slicer],
    ) -> Result<Operation, EditError> {
        self.check_rules_lock(sheet)?;
        let known = &mut self.sheet_layout(sheet)?.slicers;
        Ok(Operation::SetSlicers {
            sheet,
            slicers: std::mem::replace(known, slicers.to_vec()),
        })
    }
}

/// Оставляет срезам только сводные, которые ещё есть.
pub(crate) fn release(slicers: &mut Vec<Slicer>, stays: &dyn Fn(PivotId) -> bool) {
    slicers.retain_mut(|own| {
        own.pivots.retain(|pivot| stays(*pivot));
        !own.pivots.is_empty()
    });
}
