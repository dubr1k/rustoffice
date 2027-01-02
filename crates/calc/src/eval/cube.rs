//! Функции CUBE. Они читают не только значение ячейки, но и формулу в ней:
//! ячейка с CUBEMEMBER показывает подпись, а CUBEVALUE нужен адрес члена.

use std::sync::Arc;

use super::{Evaluator, MAX_DEPTH};
use crate::address::CellKey;
use crate::coerce;
use crate::cube::{Cube, CubeArgument, CubeMember, CubeOrder};
use crate::functions;
use crate::syntax::Expr;
use crate::value::{ErrorKind, Value};

/// Имя, под которым Excel знает модель самой книги.
const MODEL: &str = "ThisWorkbookDataModel";
/// Сколько ячеек можно передать одним аргументом.
const MAX_CELLS: u64 = 100_000;

enum Found {
    Members {
        members: Arc<[CubeMember]>,
        shown: Value,
    },
    Value(Value),
}

fn plain(expr: &Expr) -> &Expr {
    match expr {
        Expr::Paren(inner) => plain(inner),
        other => other,
    }
}

/// Функция, результат которой — члены, а не просто текст.
fn gives_members(name: &str) -> bool {
    matches!(
        name,
        "CUBEMEMBER" | "CUBESET" | "CUBERANKEDMEMBER" | "CUBEKPIMEMBER"
    )
}

fn order(number: i64) -> Result<CubeOrder, ErrorKind> {
    let is_descending = number % 2 == 0;
    Ok(match number {
        0 => CubeOrder::Kept,
        1 | 2 => CubeOrder::ByValue { is_descending },
        3 | 4 => CubeOrder::ByCaption { is_descending },
        5 | 6 => CubeOrder::Natural { is_descending },
        _ => return Err(ErrorKind::Value),
    })
}

impl Evaluator<'_> {
    pub(super) fn cube(&mut self, name: &str, arguments: &[Expr]) -> Value {
        if !functions::accepts(name, arguments.len()) {
            return Value::Error(ErrorKind::Value);
        }
        match self.cube_found(name, arguments) {
            Ok(Found::Members { shown, .. }) => shown,
            Ok(Found::Value(value)) => value,
            Err(kind) => Value::Error(kind),
        }
    }

    fn cube_found(&mut self, name: &str, arguments: &[Expr]) -> Result<Found, ErrorKind> {
        let Some(cube) = self.book.cube().cloned() else {
            self.unsupported(name);
            return Err(ErrorKind::Name);
        };
        if name == "CUBESETCOUNT" {
            return match self.cube_arguments(arguments)?.as_slice() {
                [CubeArgument::Members(own)] => Ok(Found::Value(Value::Number(own.len() as f64))),
                _ => Err(ErrorKind::Value),
            };
        }
        // Другое подключение — внешний сервер. Он недоступен, и прежнее
        // значение ячейки остаётся.
        let connection = self.cube_text(&arguments[0])?;
        if !connection.trim().eq_ignore_ascii_case(MODEL) {
            self.unsupported(name);
            return Err(ErrorKind::Name);
        }
        match name {
            "CUBEVALUE" => {
                let parts = self.cube_arguments(&arguments[1..])?;
                Ok(Found::Value(match cube.value(&parts)? {
                    // Пустое пересечение Excel показывает пустым текстом.
                    Value::Blank => Value::text(""),
                    value => value,
                }))
            }
            "CUBEMEMBER" => {
                let parts = self.cube_arguments(&arguments[1..2])?;
                let member = cube.member(&parts)?;
                self.cube_member(member, arguments.get(2))
            }
            "CUBERANKEDMEMBER" => {
                let parts = self.cube_arguments(&arguments[1..2])?;
                let members = match parts.as_slice() {
                    [CubeArgument::Members(own)] => Arc::clone(own),
                    _ => cube.set(&parts, CubeOrder::Kept, None)?,
                };
                let rank = self.cube_number(&arguments[2])?;
                let at = usize::try_from(rank - 1).map_err(|_| ErrorKind::Na)?;
                let member = members.get(at).cloned().ok_or(ErrorKind::Na)?;
                self.cube_member(member, arguments.get(3))
            }
            "CUBESET" => self.cube_set(&*cube, arguments),
            "CUBEMEMBERPROPERTY" => {
                let parts = self.cube_arguments(&arguments[1..2])?;
                let property = self.cube_text(&arguments[2])?;
                let [part] = parts.as_slice() else {
                    return Err(ErrorKind::Na);
                };
                cube.property(part, &property).map(Found::Value)
            }
            "CUBEKPIMEMBER" => {
                let kpi = self.cube_text(&arguments[1])?;
                let part = self.cube_number(&arguments[2])?;
                let member = cube.kpi(&kpi, part)?;
                self.cube_member(member, arguments.get(3))
            }
            _ => Err(ErrorKind::Na),
        }
    }

    fn cube_member(
        &mut self,
        member: CubeMember,
        caption: Option<&Expr>,
    ) -> Result<Found, ErrorKind> {
        let shown = match caption.filter(|own| **own != Expr::Missing) {
            Some(caption) => self.cube_text(caption)?,
            None => Arc::clone(&member.caption),
        };
        Ok(Found::Members {
            members: [member].into(),
            shown: Value::Text(shown),
        })
    }

    fn cube_set(&mut self, cube: &dyn Cube, arguments: &[Expr]) -> Result<Found, ErrorKind> {
        let given = |at: usize| arguments.get(at).filter(|own| **own != Expr::Missing);
        let parts = self.cube_arguments(&arguments[1..2])?;
        let shown = match given(2) {
            Some(caption) => self.cube_text(caption)?,
            None => "".into(),
        };
        let order = match given(3) {
            Some(number) => order(self.cube_number(number)?)?,
            None => CubeOrder::Kept,
        };
        let by = match (order, given(4)) {
            (CubeOrder::ByValue { .. }, Some(by)) => {
                let by = self.cube_arguments(std::slice::from_ref(by))?;
                Some(by.into_iter().next().ok_or(ErrorKind::Value)?)
            }
            (CubeOrder::ByValue { .. }, None) => return Err(ErrorKind::Value),
            _ => None,
        };
        Ok(Found::Members {
            members: cube.set(&parts, order, by.as_ref())?,
            shown: Value::Text(shown),
        })
    }

    fn cube_text(&mut self, expr: &Expr) -> Result<Arc<str>, ErrorKind> {
        let value = self.eval(expr);
        let value = self.first_cell(value);
        self.cube_ready()?;
        coerce::to_text(&value, self.language())
    }

    fn cube_number(&mut self, expr: &Expr) -> Result<i64, ErrorKind> {
        let value = self.eval(expr);
        let value = self.first_cell(value);
        self.cube_ready()?;
        let number = coerce::to_number(&value, self.language())?;
        if number.abs() < 1e15 {
            Ok(number.trunc() as i64)
        } else {
            Err(ErrorKind::Num)
        }
    }

    /// Прочитанная ячейка ещё не вычислена: ответ всё равно выбросят.
    fn cube_ready(&self) -> Result<(), ErrorKind> {
        match self.pending {
            Some(_) => Err(ErrorKind::GettingData),
            None => Ok(()),
        }
    }

    fn cube_arguments(&mut self, expressions: &[Expr]) -> Result<Vec<CubeArgument>, ErrorKind> {
        let mut output = Vec::new();
        for expr in expressions {
            self.cube_argument(plain(expr), &mut output)?;
        }
        Ok(output)
    }

    fn cube_argument(
        &mut self,
        expr: &Expr,
        output: &mut Vec<CubeArgument>,
    ) -> Result<(), ErrorKind> {
        if let Expr::Call(name, arguments) = expr
            && gives_members(name)
        {
            self.depth += 1;
            let found = match self.depth > MAX_DEPTH {
                true => Err(ErrorKind::Num),
                false => self.cube_found(name, arguments),
            };
            self.depth -= 1;
            output.push(members(found?));
            return Ok(());
        }
        let value = self.evaluate_reference(expr);
        self.cube_ready()?;
        let Value::Reference(areas) = &value else {
            return self.cube_value(&value, output);
        };
        for area in areas.iter() {
            let area = self.clip(*area);
            if u64::from(area.range.rows()) * u64::from(area.range.columns()) > MAX_CELLS {
                return Err(ErrorKind::Value);
            }
            for cell in area.range.cells() {
                self.cube_cell(CellKey::new(area.sheet, cell), output)?;
            }
        }
        Ok(())
    }

    fn cube_cell(&mut self, key: CellKey, output: &mut Vec<CubeArgument>) -> Result<(), ErrorKind> {
        let value = self.read(key);
        self.cube_ready()?;
        let formula = self.book.formula(key).cloned();
        let call = formula.as_ref().map(|own| plain(&own.expr));
        let Some(Expr::Call(name, arguments)) = call else {
            return self.cube_value(&value, output);
        };
        if !gives_members(name) {
            return self.cube_value(&value, output);
        }
        let mut inner = Evaluator::new(self.book, key, true);
        inner.depth = self.depth + 1;
        if inner.depth > MAX_DEPTH {
            return Err(ErrorKind::Num);
        }
        let found = inner.cube_found(name, arguments);
        self.pending = self.pending.or(inner.pending);
        self.uncertain |= inner.uncertain;
        if let Some(name) = inner.unsupported {
            self.unsupported(&name);
        }
        self.cube_ready()?;
        output.push(members(found?));
        Ok(())
    }

    fn cube_value(
        &mut self,
        value: &Value,
        output: &mut Vec<CubeArgument>,
    ) -> Result<(), ErrorKind> {
        match value {
            Value::Blank | Value::Missing => Ok(()),
            Value::Array(array) => array
                .cells()
                .iter()
                .try_for_each(|own| self.cube_value(own, output)),
            other => {
                let text = coerce::to_text(other, self.language())?;
                if !text.trim().is_empty() {
                    output.push(CubeArgument::Text(text));
                }
                Ok(())
            }
        }
    }
}

fn members(found: Found) -> CubeArgument {
    match found {
        Found::Members { members, .. } => CubeArgument::Members(members),
        Found::Value(_) => CubeArgument::Members([].into()),
    }
}
