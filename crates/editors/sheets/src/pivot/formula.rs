//! Вычисляемые поля: формула над суммами других полей. В каждой ячейке сводной
//! имя поля означает его сумму по записям этой ячейки.

use std::sync::LazyLock;

use ro_calc::syntax::Expr;
use ro_calc::{Book, Cell, CellKey, Formula, FormulaKind, SheetId, Value};
use ro_i18n::{Language, Phrase};

use super::{PivotField, PivotOrder, PivotTable};
use crate::EditError;

pub(super) const ONLY_VALUE: Phrase = Phrase::new(
    "вычисляемое поле можно поставить только в значения",
    "a calculated field can only be placed in the values",
);
const WRONG: Phrase = Phrase::new(
    "формула поля не разобрана: в ней можно назвать поля сводной и функции без диапазонов",
    "the field formula was not understood: it can use pivot fields and functions without ranges",
);
const CIRCLE: Phrase = Phrase::new(
    "вычисляемые поля ссылаются друг на друга",
    "the calculated fields refer to each other",
);
const NO_NAME: Phrase = Phrase::new(
    "имя вычисляемого поля пустое или уже занято столбцом",
    "the calculated field name is empty or taken by a column",
);

/// Глубже поля друг на друга не ссылаются.
const MAX_DEPTH: usize = 16;

/// Разобранная формула: номера полей стоят на местах имён.
#[derive(Debug, Clone)]
pub(super) struct Compiled {
    expr: Expr,
    /// Поля, суммы которых нужны.
    pub fields: Vec<usize>,
}

fn mark(field: usize) -> String {
    format!("_ro_field_{field}")
}

fn marked(name: &str) -> Option<usize> {
    let lower = name.to_lowercase();
    lower.strip_prefix("_ro_field_")?.parse().ok()
}

/// Ставит вместо имён полей номера. Имя с пробелом стоит в апострофах, текст в
/// кавычках не меняется.
fn numbered(text: &str, fields: &[PivotField]) -> String {
    let find = |name: &str| {
        let wanted = name.to_lowercase();
        let known = |own: &PivotField| own.name.to_lowercase() == wanted && own.group.is_none();
        fields.iter().position(known)
    };
    let letters: Vec<char> = text.chars().collect();
    let mut output = String::with_capacity(text.len());
    let mut at = 0;
    while at < letters.len() {
        let letter = letters[at];
        if letter == '"' || letter == '\'' {
            // Сдвоенный знак внутри кавычек — сам этот знак.
            let mut inner = String::new();
            let mut end = at + 1;
            while end < letters.len() {
                if letters[end] == letter {
                    if letters.get(end + 1) != Some(&letter) {
                        break;
                    }
                    end += 1;
                }
                inner.push(letters[end]);
                end += 1;
            }
            let end = (end + 1).min(letters.len());
            match find(&inner).filter(|_| letter == '\'') {
                Some(field) => output.push_str(&mark(field)),
                None => output.extend(&letters[at..end]),
            }
            at = end;
        } else if letter.is_alphabetic() || letter == '_' {
            let is_part = |own: &&char| own.is_alphanumeric() || "_.".contains(**own);
            let end = at + letters[at..].iter().take_while(is_part).count();
            let name: String = letters[at..end].iter().collect();
            let is_call = letters[end..].iter().find(|own| !own.is_whitespace()) == Some(&'(');
            match find(&name).filter(|_| !is_call) {
                Some(field) => output.push_str(&mark(field)),
                None => output.push_str(&name),
            }
            at = end;
        } else {
            // Число целиком: в `1E5` буква к имени не относится.
            let is_digit = |own: &&char| own.is_ascii_digit();
            let count = letters[at..].iter().take_while(is_digit).count();
            let mut end = at + count.max(1);
            if count > 0
                && letters
                    .get(end)
                    .is_some_and(|own| own.eq_ignore_ascii_case(&'e'))
            {
                let sign = usize::from(matches!(letters.get(end + 1), Some('+' | '-')));
                if letters
                    .get(end + 1 + sign)
                    .is_some_and(char::is_ascii_digit)
                {
                    end += 1 + sign;
                }
            }
            output.extend(&letters[at..end]);
            at = end;
        }
    }
    output
}

/// Имя поля так, как его пишут в формуле.
fn written(name: &str) -> String {
    let mut letters = name.chars();
    let is_plain = letters.next().is_some_and(char::is_alphabetic)
        && letters.all(|own| own.is_alphanumeric() || own == '_')
        // `A1` без апострофов — адрес ячейки.
        && Cell::parse(name).is_none();
    match is_plain {
        true => name.to_owned(),
        false => format!("'{}'", name.replace('\'', "''")),
    }
}

fn parsed(text: &str, fields: &[PivotField], language: Language) -> Result<Formula, EditError> {
    let text = numbered(text.trim().trim_start_matches('='), fields);
    let text = format!("={text}");
    let origin = Cell::new(0, 0);
    let formula = Formula::parse(&text, language, FormulaKind::Dynamic, origin)
        .map_err(|_| EditError::Rule(WRONG))?;
    let mut is_known = true;
    formula.expr.visit(&mut |own| {
        is_known &= match own {
            Expr::Name { sheets, name } => {
                sheets.is_none() && marked(name).is_some_and(|field| field < fields.len())
            }
            Expr::Reference(_)
            | Expr::BrokenReference(_)
            | Expr::Structured(_)
            | Expr::Spill(_)
            | Expr::Unparsed(_)
            | Expr::Invoke(..) => false,
            _ => true,
        };
    });
    is_known.then_some(formula).ok_or(EditError::Rule(WRONG))
}

/// Текст формулы в записи файла: английские функции и имена полей.
pub(super) fn stored(
    text: &str,
    fields: &[PivotField],
    language: Language,
) -> Result<String, EditError> {
    let output = parsed(text, fields, language)?.for_file();
    Ok(named(&output, fields))
}

/// Ставит имена полей на места номеров.
fn named(text: &str, fields: &[PivotField]) -> String {
    let mut output = text.to_owned();
    // Сначала большие номера: `_ro_field_1` — начало `_ro_field_12`.
    for (index, field) in fields.iter().enumerate().rev() {
        output = output.replace(&mark(index), &written(&field.name));
    }
    output
}

impl Compiled {
    /// Разбирает формулу поля. Ссылки на другие вычисляемые поля
    /// раскрываются.
    pub fn new(field: usize, fields: &[PivotField]) -> Result<Self, EditError> {
        let expr = expanded(field, fields, 0)?;
        let mut used = Vec::new();
        expr.visit(&mut |own| {
            if let Expr::Name { name, .. } = own
                && let Some(field) = marked(name)
                && !used.contains(&field)
            {
                used.push(field);
            }
        });
        Ok(Self { expr, fields: used })
    }

    /// Формула с суммами полей на местах имён.
    fn filled(&self, sums: &[Value]) -> Expr {
        let place = |name: &str| {
            let field = marked(name)?;
            self.fields.iter().position(|own| *own == field)
        };
        self.expr.clone().transform(&mut |own| match &own {
            Expr::Name { name, .. } => match place(name).and_then(|at| sums.get(at)) {
                Some(Value::Number(number)) => Expr::Number(*number),
                Some(Value::Error(kind)) => Expr::Error(*kind),
                _ => Expr::Number(0.0),
            },
            _ => own,
        })
    }

    /// Считает формулу для каждого набора сумм.
    pub fn values(&self, all: &[Vec<Value>]) -> Vec<Value> {
        static EMPTY: LazyLock<Book> = LazyLock::new(Book::new);
        if all.is_empty() {
            return Vec::new();
        }
        let home = CellKey::new(SheetId(0), Cell::new(0, 0));
        EMPTY.calculate_each(|calculate| {
            all.iter()
                .map(|sums| match calculate(&self.filled(sums), home) {
                    Value::Array(own) => own.get(0, 0).clone(),
                    own => own,
                })
                .collect()
        })
    }
}

fn expanded(field: usize, fields: &[PivotField], depth: usize) -> Result<Expr, EditError> {
    if depth > MAX_DEPTH {
        return Err(EditError::Rule(CIRCLE));
    }
    let text = fields[field].formula.as_deref().unwrap_or_default();
    let formula = parsed(text, fields, Language::English)?;
    let mut fault = None;
    let expr = (*formula.expr).clone().transform(&mut |own| {
        let inner = match &own {
            Expr::Name { name, .. } => marked(name),
            _ => None,
        };
        let Some(inner) = inner.filter(|at| fields[*at].formula.is_some()) else {
            return own;
        };
        match expanded(inner, fields, depth + 1) {
            Ok(inner) => Expr::Paren(Box::new(inner)),
            Err(error) => {
                fault = Some(error);
                own
            }
        }
    });
    fault.map_or(Ok(expr), Err)
}

impl PivotTable {
    /// Примет ли сводная такое вычисляемое поле.
    pub fn check_formula(
        &self,
        name: &str,
        formula: &str,
        language: Language,
    ) -> Result<(), EditError> {
        self.clone().calculate(name, Some(formula), language)
    }

    /// Создаёт или меняет вычисляемое поле. Без формулы убирает его.
    pub(super) fn calculate(
        &mut self,
        name: &str,
        formula: Option<&str>,
        language: Language,
    ) -> Result<(), EditError> {
        let name = name.trim();
        let wanted = name.to_lowercase();
        let known = self
            .fields
            .iter()
            .position(|own| own.name.to_lowercase() == wanted);
        let is_own = known.is_some_and(|at| self.fields[at].formula.is_some());
        if name.is_empty() || name.chars().count() > 255 || known.is_some() && !is_own {
            return Err(EditError::Rule(NO_NAME));
        }
        let Some(formula) = formula else {
            let at = known.ok_or(EditError::Rule(NO_NAME))?;
            let mentions = |own: &PivotField| {
                let used = own
                    .formula
                    .as_deref()
                    .map(|own| numbered(own, &self.fields));
                used.is_some_and(|text| text.contains(&mark(at)))
            };
            if self.fields.iter().any(mentions) {
                return Err(EditError::Rule(Phrase::new(
                    "на это поле ссылается другая формула, измените сначала её",
                    "another formula refers to this field, change that one first",
                )));
            }
            self.fields.remove(at);
            self.values.retain(|value| value.field != at);
            let shift = |own: &mut usize| *own -= usize::from(*own > at);
            self.values
                .iter_mut()
                .for_each(|value| shift(&mut value.field));
            for axis in [&mut self.rows, &mut self.columns, &mut self.pages] {
                axis.iter_mut().for_each(shift);
            }
            return Ok(());
        };
        let text = stored(formula, &self.fields, language)?;
        let at = known.unwrap_or_else(|| {
            self.fields.push(PivotField {
                has_subtotal: false,
                order: PivotOrder::Manual,
                ..PivotField::new(name)
            });
            self.fields.len() - 1
        });
        self.fields[at].formula = Some(text);
        Compiled::new(at, &self.fields).map(|_| ())
    }
}

/// Формула поля на языке программы.
pub(super) fn shown(
    field: &PivotField,
    fields: &[PivotField],
    language: Language,
) -> Option<String> {
    let text = field.formula.as_deref()?;
    let Ok(formula) = parsed(text, fields, Language::English) else {
        return Some(format!("={text}"));
    };
    Some(named(&formula.display(language), fields))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(names: &[&str]) -> Vec<PivotField> {
        names.iter().map(|name| PivotField::new(name)).collect()
    }

    #[test]
    fn names_are_found_outside_of_text() {
        let fields = fields(&["Сумма", "Цена за шт", "E", "ROUND"]);
        let text = "ROUND(сумма*1E5,0)&\"Сумма\"+'Цена за шт'-E";
        assert_eq!(
            numbered(text, &fields),
            "ROUND(_ro_field_0*1E5,0)&\"Сумма\"+_ro_field_1-_ro_field_2"
        );
    }

    #[test]
    fn formulas_are_stored_in_english_and_shown_in_russian() {
        let mut all = fields(&["Сумма", "Цена за шт", "Q1"]);
        let text = "=ОКРУГЛ(Сумма*0,2;0)+'Цена за шт'-'Q1'";
        let text = stored(text, &all, Language::Russian).expect("формула");
        assert_eq!(text, "ROUND(Сумма*0.2,0)+'Цена за шт'-'Q1'");
        all.push(PivotField {
            formula: Some(text),
            ..PivotField::new("Налог")
        });
        let shown = shown(&all[3], &all, Language::Russian);
        assert_eq!(
            shown.as_deref(),
            Some("=ОКРУГЛ(Сумма*0,2;0)+'Цена за шт'-'Q1'")
        );
        for wrong in ["Нет*2", "A1+1", "SUM(Сумма", "Лист1!A1", "{1}+#REF!A1"] {
            assert!(stored(wrong, &all, Language::English).is_err(), "{wrong}");
        }
    }
}
