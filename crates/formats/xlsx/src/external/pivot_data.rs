//! Данные Power Pivot для модели книги. Разбираются при первом обращении.

use std::sync::{Arc, OnceLock};

use ro_codecs::Limits;
use ro_model::{
    Fault, Kind, Kpi, Measure, Model, ModelTable, Relation, Scalar, SortedColumn, SourceColumn,
    TableSource,
};
use ro_opc::Package;
use ro_sheets::{StoredModel, StoredTables};
use ro_vertipaq::{PowerPivot, Value};

/// Служебный столбец, который Excel добавляет связанной таблице.
const SERVICE: &str = "__XL_RowNumber";

#[derive(Debug)]
struct Stored {
    data: Arc<[u8]>,
    limits: Limits,
    opened: OnceLock<Result<PowerPivot, ro_vertipaq::Fault>>,
}

/// Часть с моделью, если она есть в книге.
pub(super) fn read(package: &Package, main: &str) -> Option<StoredModel> {
    let part = package.related(main, "powerPivotData").ok()??;
    let data = package.part(&part).ok()?;
    Some(StoredModel(Arc::new(Stored {
        data: data.into(),
        limits: *package.limits(),
        opened: OnceLock::new(),
    })))
}

fn explained(fault: &ro_vertipaq::Fault) -> Fault {
    use ro_vertipaq::Fault as F;
    let russian = match fault {
        F::Broken(_) => "модель Power Pivot повреждена или записана незнакомым способом".to_owned(),
        F::Unsupported(what) => format!("модель Power Pivot не читается: {what}"),
        F::TooLarge => "модель Power Pivot слишком велика".to_owned(),
        F::Unknown(name) => format!("в модели Power Pivot нет таблицы {name}"),
    };
    Fault::new(russian, fault.to_string())
}

impl Stored {
    fn open(&self) -> Result<&PowerPivot, Fault> {
        self.opened
            .get_or_init(|| PowerPivot::open(Arc::clone(&self.data), self.limits))
            .as_ref()
            .map_err(explained)
    }
}

impl StoredTables for Stored {
    fn model(&self) -> Result<Model, Fault> {
        let own = self.open()?;
        let quoted = |name: &str| format!("[{}]", name.replace(']', "]]"));
        let tables = own.tables.iter().map(|own| ModelTable {
            name: own.name.clone(),
            source: TableSource::Stored(own.name.clone()),
            // Значения вычисляемых столбцов Power Pivot уже хранит.
            columns: Vec::new(),
            date_column: None,
            sorted: own
                .columns
                .iter()
                .filter_map(|column| {
                    Some(SortedColumn {
                        column: column.name.clone(),
                        by: column.sort_by.clone()?,
                    })
                })
                .collect(),
        });
        Ok(Model {
            tables: tables.collect(),
            relations: own
                .relations
                .iter()
                .map(|own| Relation {
                    from: own.from.clone(),
                    to: own.to.clone(),
                    is_active: own.is_active,
                    both_ways: false,
                })
                .collect(),
            measures: own
                .measures
                .iter()
                .map(|own| Measure {
                    name: own.name.clone(),
                    table: own.table.clone(),
                    formula: own.formula.clone(),
                    format: own.format.clone(),
                })
                .collect(),
            kpis: own
                .kpis
                .iter()
                .filter(|own| !own.goal.is_empty())
                .map(|own| Kpi {
                    measure: own.measure.clone(),
                    goal: quoted(&own.goal),
                    low: 0,
                    high: 0,
                    is_lower_better: false,
                    status: Some(if own.status.is_empty() {
                        "BLANK()".to_owned()
                    } else {
                        quoted(&own.status)
                    }),
                })
                .collect(),
            reports: Vec::new(),
        })
    }

    fn read(&self, table: &str) -> Result<Vec<SourceColumn>, Fault> {
        let model = self.open()?;
        let own = model.tables.iter().find(|own| own.name == table);
        let own = own.ok_or_else(|| explained(&ro_vertipaq::Fault::Unknown(table.to_owned())))?;
        let values = model.read(table).map_err(|fault| explained(&fault))?;
        let columns = own.columns.iter().zip(values);
        Ok(columns
            .filter(|(own, _)| !own.name.starts_with(SERVICE))
            .map(|(own, values)| SourceColumn {
                name: own.name.clone(),
                kind: match own.kind {
                    ro_vertipaq::Kind::Text => Kind::Text,
                    ro_vertipaq::Kind::Date => Kind::Date,
                    ro_vertipaq::Kind::Logical => Kind::Logical,
                    _ => Kind::Number,
                },
                values: values
                    .into_iter()
                    .map(|own| match own {
                        Value::Blank => Scalar::Blank,
                        Value::Text(text) => Scalar::Text(text),
                        Value::Number(number) => Scalar::Number(number),
                        Value::Logical(value) => Scalar::Logical(value),
                        Value::Date(serial) => Scalar::Date(serial),
                    })
                    .collect(),
            })
            .collect())
    }
}
