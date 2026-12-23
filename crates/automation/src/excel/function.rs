//! Функции листа: `WorksheetFunction.Sum`, `Application.VLookup`.

use ro_basic::value::Value;
use ro_basic::{Fault, Given};
use ro_calc::syntax::{ArrayLiteral, Axis, BinaryOp, Corner, Expr, RangeRef, SheetSpec};
use ro_calc::{Cell, CellKey, Formula, FormulaKind, MAX_COLUMNS, MAX_ROWS, Range, is_implemented};
use ro_i18n::tr;

use super::Excel;
use super::cells::{from_cell, to_cell};
use super::thing::{Thing, Zone};

/// Больше аргументов функция листа не принимает.
const MAX_ARGUMENTS: usize = 255;

/// Имя функции движка: `Norm_S_Dist` — это NORM.S.DIST.
fn title(member: &str) -> Option<String> {
    let own = member.to_uppercase().replace('_', ".");
    is_implemented(&own).then_some(own)
}

fn reference(sheet: &str, range: Range) -> Expr {
    let corner = |cell: Cell| {
        let axis = |index| Axis {
            index,
            absolute: true,
        };
        Corner {
            row: (range.rows() != MAX_ROWS).then(|| axis(cell.row)),
            column: (range.columns() != MAX_COLUMNS).then(|| axis(cell.column)),
        }
    };
    Expr::Reference(RangeRef {
        sheets: Some(SheetSpec {
            book: None,
            first: sheet.to_owned(),
            last: None,
        }),
        start: corner(range.start),
        end: (!range.is_single()).then(|| corner(range.end)),
    })
}

impl Excel {
    fn area(&self, zone: &Zone) -> Expr {
        let sheet = self.sheet_name(zone.sheet);
        let own = zone.ranges.iter().map(|own| reference(sheet, *own));
        let own =
            own.reduce(|one, two| Expr::Binary(BinaryOp::Union, Box::new(one), Box::new(two)));
        match own {
            Some(own) if zone.ranges.len() > 1 => Expr::Paren(Box::new(own)),
            Some(own) => own,
            None => Expr::Missing,
        }
    }

    fn argument(&self, value: &Value) -> Result<Expr, Fault> {
        if let Some(Thing::Range(zone)) = value.foreign() {
            return Ok(self.area(&self.current(zone)?));
        }
        Ok(match self.plain(value)? {
            Value::Missing => Expr::Missing,
            Value::Array(own) => {
                let (rows, columns) = match *own.bounds() {
                    [(first, last)] => (1, i64::from(last) - i64::from(first) + 1),
                    [(top, bottom), (left, right)] => (
                        i64::from(bottom) - i64::from(top) + 1,
                        i64::from(right) - i64::from(left) + 1,
                    ),
                    _ => return Err(Fault::TYPE),
                };
                let (rows, columns) = (rows.max(0) as usize, columns.max(0) as usize);
                // Элементы лежат по столбцам, а движок читает по строкам.
                let items = own.items();
                let mut cells = Vec::with_capacity(items.len());
                for row in 0..rows {
                    for column in 0..columns {
                        let own = items.get(column * rows + row).ok_or(Fault::SUBSCRIPT)?;
                        cells.push(to_cell(own)?);
                    }
                }
                Expr::Array(ArrayLiteral {
                    rows,
                    columns,
                    cells,
                })
            }
            own => match to_cell(&own)? {
                ro_calc::Value::Number(own) => Expr::Number(own),
                ro_calc::Value::Text(own) => Expr::Text(own.to_string()),
                ro_calc::Value::Bool(own) => Expr::Bool(own),
                ro_calc::Value::Error(own) => Expr::Error(own),
                _ => Expr::Missing,
            },
        })
    }

    /// Вызывает функцию листа. `is_strict` — ошибка останавливает макрос, как
    /// у `WorksheetFunction`, иначе она становится значением.
    pub(super) fn of_function(
        &mut self,
        member: &str,
        given: &[Given],
        is_strict: bool,
    ) -> Result<Value, Fault> {
        let name = title(member).ok_or_else(|| Fault::MEMBER.about(member))?;
        if given.len() > MAX_ARGUMENTS {
            return Err(Fault::COUNT);
        }
        let mut arguments = Vec::with_capacity(given.len());
        for own in given {
            // `Arg1:=…` повторяет порядок, другие имена функциям неизвестны.
            if let Some(name) = &own.name
                && !name.starts_with("arg")
            {
                return Err(Fault::NAMED.about(&**name));
            }
            arguments.push(self.argument(&own.value)?);
        }
        let formula = Formula::from_expr(Expr::Call(name.clone(), arguments), FormulaKind::Dynamic);
        let home = CellKey::new(self.active, Cell::default());
        let value = from_cell(&self.book().book.calculate(&formula, home));
        match value {
            Value::Error(_) if is_strict => Err(Fault::host(tr!(
                self.language,
                "функция {name} не дала результата",
                "the function {name} gave no result"
            ))),
            value => Ok(value),
        }
    }
}
