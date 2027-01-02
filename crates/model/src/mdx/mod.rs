//! Члены, наборы и значения модели по адресам MDX. Нужны функциям CUBE.
//!
//! Каждый столбец модели — иерархия из одного уровня: `[Товары].[Группа].&[Чай]`.
//! Меры лежат в `[Measures]`. Иерархий из нескольких уровней в модели нет.

mod parse;
mod sets;

use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;

use ro_i18n::Language;

use crate::context::Filter;
use crate::dataset::{Dataset, Place};
use crate::definition::same;
use crate::eval::{Eval, on_deep_stack};
use crate::fault::Fault;
use crate::scalar::Scalar;

use parse::{Part, Term, parse};

/// Сколько членов может быть в одном наборе.
const MAX_MEMBERS: usize = 200_000;

/// Член модели или сочетание членов.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    /// Полный адрес MDX. По нему член находится снова.
    pub name: Arc<str>,
    /// Подпись для ячейки. У сочетания — подпись последнего члена.
    pub caption: Arc<str>,
}

/// Почему функция CUBE не дала ответа.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MemberFault {
    /// Адрес неверен или такого члена нет.
    Missing(Fault),
    /// Адрес верен, но мера не вычислилась.
    Failed(Fault),
}

impl From<Fault> for MemberFault {
    fn from(fault: Fault) -> Self {
        Self::Missing(fault)
    }
}

/// Порядок членов в CUBESET.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MemberOrder {
    Kept,
    ByValue {
        is_descending: bool,
    },
    ByCaption {
        is_descending: bool,
    },
    /// По самим значениям: числа и даты по возрастанию, затем текст.
    Natural {
        is_descending: bool,
    },
}

/// Часть показателя KPI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KpiPart {
    Value,
    Goal,
    Status,
}

#[derive(Debug, Clone, PartialEq)]
enum Coordinate {
    /// Весь столбец без отбора.
    All(Place),
    Value(Place, Scalar),
    Measure(usize),
}

impl Coordinate {
    /// Столбец или меры. Два члена одной иерархии в сочетание не входят.
    fn hierarchy(&self) -> Option<Place> {
        match self {
            Self::All(place) | Self::Value(place, _) => Some(*place),
            Self::Measure(_) => None,
        }
    }
}

type Tuple = Vec<Coordinate>;

fn unknown(name: &str) -> Fault {
    Fault::new(
        format!("в модели нет члена {name}"),
        format!("the model has no member {name}"),
    )
}

fn mixed() -> Fault {
    Fault::new(
        "члены не сочетаются: они из одного столбца или из разных наборов столбцов",
        "the members cannot be combined: they share a column or come from different columns",
    )
}

fn joined(left: &Tuple, right: &Tuple) -> Result<Tuple, Fault> {
    let is_repeated = right.iter().any(|own| {
        left.iter()
            .any(|other| own.hierarchy() == other.hierarchy())
    });
    if is_repeated {
        return Err(mixed());
    }
    Ok(left.iter().chain(right).cloned().collect())
}

fn escaped(text: &str) -> String {
    text.replace(']', "]]")
}

fn iso(serial: f64) -> Option<String> {
    let date = ro_calc::datetime::from_serial(serial.floor())?;
    let (hour, minute, second, _) = ro_calc::datetime::split_time(serial);
    Some(format!(
        "{:04}-{:02}-{:02}T{hour:02}:{minute:02}:{second:02}",
        date.year, date.month, date.day
    ))
}

fn from_iso(text: &str) -> Option<f64> {
    let (date, time) = text.split_once('T').unwrap_or((text, ""));
    let mut parts = date.splitn(3, '-').map(|own| own.parse::<i64>().ok());
    let (year, month, day) = (parts.next()??, parts.next()??, parts.next()??);
    let serial = ro_calc::datetime::compose(year, month, day)?;
    let time = match time {
        "" => 0.0,
        time => ro_calc::datetime::parse_time(time)?,
    };
    Some(serial + time)
}

impl Dataset {
    /// Член или сочетание членов. Несколько адресов складываются в сочетание.
    pub fn member(&self, texts: &[&str]) -> Result<Member, MemberFault> {
        let mut tuple = Tuple::new();
        for text in texts {
            tuple = joined(&tuple, &self.tuple(&parse(text)?)?)?;
        }
        if tuple.is_empty() {
            return Err(unknown("").into());
        }
        Ok(self.described(&tuple))
    }

    /// Члены набора по порядку. Несколько адресов объединяются.
    pub fn member_set(
        &self,
        texts: &[&str],
        order: MemberOrder,
        by: Option<&str>,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Result<Vec<Member>, MemberFault> {
        let terms: Vec<Term> = texts
            .iter()
            .map(|own| parse(own))
            .collect::<Result<_, _>>()?;
        let by = by.map(parse).transpose()?;
        let tuples = on_deep_stack(|| {
            let stop = || stop();
            let mut eval = Eval::new(self, &stop);
            let mut tuples = Vec::new();
            for term in &terms {
                tuples.extend(self.set(&mut eval, term)?);
                if tuples.len() > MAX_MEMBERS {
                    return Err(sets::too_many());
                }
            }
            sets::check(&tuples)?;
            match order {
                MemberOrder::Kept => {}
                MemberOrder::ByValue { is_descending } => {
                    let by = by.as_ref().ok_or_else(mixed)?;
                    self.sort_by_value(&mut eval, &mut tuples, by, is_descending)?;
                }
                MemberOrder::Natural { is_descending } => {
                    tuples.sort_by(|a, b| {
                        let order = sets::natural(self, a, b);
                        if is_descending {
                            order.reverse()
                        } else {
                            order
                        }
                    });
                }
                MemberOrder::ByCaption { is_descending } => {
                    tuples.sort_by(|a, b| {
                        let order = ro_calc::coerce::compare_text(
                            &self.described(a).caption,
                            &self.described(b).caption,
                        );
                        if is_descending {
                            order.reverse()
                        } else {
                            order
                        }
                    });
                }
            }
            Ok(tuples)
        })?;
        Ok(tuples.iter().map(|own| self.described(own)).collect())
    }

    /// Значение меры на пересечении членов и наборов. `parts` — аргументы
    /// CUBEVALUE, в каждом один адрес или члены набора.
    pub fn member_value(
        &self,
        parts: &[Vec<&str>],
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Result<Scalar, MemberFault> {
        let terms: Vec<Vec<Term>> = parts
            .iter()
            .map(|own| own.iter().map(|text| parse(text)).collect())
            .collect::<Result<_, _>>()?;
        let answer = on_deep_stack(|| {
            let stop = || stop();
            let mut eval = Eval::new(self, &stop);
            let mut common = Tuple::new();
            let mut sets = Vec::new();
            for part in &terms {
                let mut tuples = Vec::new();
                for term in part {
                    match self.set(&mut eval, term) {
                        Ok(found) => tuples.extend(found),
                        Err(fault) if fault.is_final => return Err(fault),
                        Err(fault) => return Ok(Err(MemberFault::Missing(fault))),
                    }
                }
                match tuples.as_slice() {
                    [] => return Ok(Ok(Scalar::Blank)),
                    [own] => match joined(&common, own) {
                        Ok(next) => common = next,
                        Err(fault) => return Ok(Err(fault.into())),
                    },
                    _ => match self.set_filter(&eval, &tuples) {
                        Ok(filter) => sets.extend(filter),
                        Err(fault) => return Ok(Err(fault.into())),
                    },
                }
            }
            if !common
                .iter()
                .any(|own| matches!(own, Coordinate::Measure(_)))
            {
                let fault = Fault::new(
                    "укажите меру: [Measures].[Имя]",
                    "name a measure: [Measures].[Name]",
                );
                return Ok(Err(fault.into()));
            }
            let context = eval.context.with(sets);
            eval.context = Rc::new(context);
            match self.at(&mut eval, &common) {
                Ok(value) => Ok(Ok(value)),
                Err(fault) => Ok(Err(MemberFault::Failed(fault))),
            }
        });
        answer.map_err(MemberFault::Failed)?
    }

    /// Мера показателя KPI: само значение, цель или статус.
    pub fn kpi_member(&self, name: &str, part: KpiPart) -> Result<Member, MemberFault> {
        let own = self.kpis.iter().find(|(own, _)| same(own, name.trim()));
        let (_, measures) = own.ok_or_else(|| unknown(name))?;
        Ok(self.described(&vec![Coordinate::Measure(measures[part as usize])]))
    }

    /// Свойство члена. Своих свойств у столбцов модели нет, есть только общие.
    pub fn member_property(&self, text: &str, name: &str) -> Result<Scalar, MemberFault> {
        let tuple = self.tuple(&parse(text)?)?;
        let member = self.described(&tuple);
        let [own] = tuple.as_slice() else {
            return Err(mixed().into());
        };
        Ok(match name.trim().to_uppercase().as_str() {
            "MEMBER_CAPTION" | "MEMBER_NAME" | "CAPTION" | "NAME" => Scalar::Text(member.caption),
            "MEMBER_UNIQUE_NAME" | "UNIQUE_NAME" | "UNIQUENAME" => Scalar::Text(member.name),
            "MEMBER_KEY" | "MEMBER_VALUE" | "KEY" => match own {
                Coordinate::Value(_, value) => value.clone(),
                _ => Scalar::Text(member.caption),
            },
            _ => return Err(unknown(name).into()),
        })
    }

    /// Значение выражения в точке модели. Без меры — пусто.
    fn at(&self, eval: &mut Eval<'_>, tuple: &Tuple) -> Result<Scalar, Fault> {
        let mut filters = eval.context.filters.clone();
        let mut scope = Vec::new();
        let mut measure = None;
        for own in tuple {
            match own {
                Coordinate::All(_) => {}
                Coordinate::Value(place, value) => {
                    filters.push(eval.value_filter(*place, [value]));
                    scope.push(*place);
                }
                Coordinate::Measure(at) => measure = Some(*at),
            }
        }
        let Some(measure) = measure else {
            return Ok(Scalar::Blank);
        };
        eval.tick()?;
        let context = Rc::new(eval.context.with(filters));
        let before = std::mem::replace(&mut eval.scope, scope);
        let value = eval.within(context, |eval| eval.measure_value(measure));
        eval.scope = before;
        value
    }

    /// Отбор по набору из нескольких членов. `None` — набор ничего не отсекает.
    fn set_filter(&self, eval: &Eval<'_>, tuples: &[Tuple]) -> Result<Option<Filter>, Fault> {
        sets::check(tuples)?;
        let places: Vec<Place> = tuples[0]
            .iter()
            .map(|own| own.hierarchy().ok_or_else(mixed))
            .collect::<Result<_, _>>()?;
        let value = |own: &Coordinate| match own {
            Coordinate::Value(_, value) => Some(value.clone()),
            _ => None,
        };
        if let [place] = places.as_slice() {
            let values: Option<Vec<Scalar>> = tuples.iter().map(|own| value(&own[0])).collect();
            return Ok(values.map(|values| eval.value_filter(*place, values.iter())));
        }
        let mut rows = HashSet::new();
        for tuple in tuples {
            let codes: Option<Box<[u32]>> = tuple
                .iter()
                .zip(&places)
                .map(|(own, place)| self.column(*place).code(&value(own)?))
                .collect();
            rows.insert(codes.ok_or_else(mixed)?);
        }
        Ok(Some(Filter::Tuples {
            columns: places,
            rows: Rc::new(rows),
        }))
    }

    fn described(&self, tuple: &Tuple) -> Member {
        let names: Vec<String> = tuple.iter().map(|own| self.unique_name(own)).collect();
        let caption = tuple
            .last()
            .map_or_else(|| "".into(), |own| self.caption(own));
        let name = match names.as_slice() {
            [name] => name.clone(),
            _ => format!("({})", names.join(",")),
        };
        Member {
            name: name.into(),
            caption,
        }
    }

    fn unique_name(&self, own: &Coordinate) -> String {
        let hierarchy = |place: &Place| {
            format!(
                "[{}].[{}]",
                escaped(&self.tables[place.0].name),
                escaped(&self.column(*place).name)
            )
        };
        match own {
            Coordinate::All(place) => format!("{}.[All]", hierarchy(place)),
            Coordinate::Measure(at) => {
                format!("[Measures].[{}]", escaped(&self.measures[*at].name))
            }
            Coordinate::Value(place, value) => {
                let key = match value {
                    Scalar::Date(serial) => iso(*serial).unwrap_or_default(),
                    Scalar::Number(number) => ro_calc::general_text(*number),
                    Scalar::Blank => String::new(),
                    other => other.string().to_string(),
                };
                format!("{}.&[{}]", hierarchy(place), escaped(&key))
            }
        }
    }

    fn caption(&self, own: &Coordinate) -> Arc<str> {
        match own {
            Coordinate::All(_) => "All".into(),
            Coordinate::Measure(at) => self.measures[*at].name.clone(),
            Coordinate::Value(_, Scalar::Blank) => self.language.pick("(пусто)", "(blank)").into(),
            Coordinate::Value(_, value) => value.string(),
        }
    }

    /// Один член или сочетание.
    fn tuple(&self, term: &Term) -> Result<Tuple, Fault> {
        match term {
            Term::Path(parts) => Ok(vec![self.coordinate(parts)?]),
            Term::Tuple(terms) if !terms.is_empty() => {
                let mut output = Tuple::new();
                for own in terms {
                    output = joined(&output, &self.tuple(own)?)?;
                }
                Ok(output)
            }
            // Набор из одного члена — это сам член.
            Term::Set(terms) if terms.len() == 1 => self.tuple(&terms[0]),
            _ => Err(mixed()),
        }
    }

    fn coordinate(&self, parts: &[Part]) -> Result<Coordinate, Fault> {
        let full = || {
            let names: Vec<String> = parts.iter().map(|own| format!("[{}]", own.text)).collect();
            unknown(&names.join("."))
        };
        let (first, rest) = parts.split_first().ok_or_else(full)?;
        if same(&first.text, "Measures") {
            let [name] = rest else { return Err(full()) };
            let at = self.measure(&name.text).ok_or_else(full)?;
            return Ok(Coordinate::Measure(at));
        }
        let (place, rest) = self.hierarchy(parts).ok_or_else(full)?;
        match rest {
            [] => Ok(Coordinate::All(place)),
            [own] => self
                .find_value(place, own)
                .map(|value| Coordinate::Value(place, value))
                .ok_or_else(full),
            _ => Err(full()),
        }
    }

    /// Столбец и то, что осталось от адреса после него и после `[All]`.
    fn hierarchy<'p>(&self, parts: &'p [Part]) -> Option<(Place, &'p [Part])> {
        let [table, column, rest @ ..] = parts else {
            return None;
        };
        if table.is_key || column.is_key {
            return None;
        }
        let at = self.find(&table.text)?;
        let column = self.tables[at].column(&column.text)?;
        let place = (at, column);
        let mut rest = rest;
        // Excel иногда повторяет имя уровня: `[Т].[С].[С].&[x]`.
        if let [level, _, ..] = rest
            && !level.is_key
            && same(&level.text, &self.column(place).name)
        {
            rest = &rest[1..];
        }
        if let [all, ..] = rest
            && !all.is_key
            && same(&all.text, "All")
        {
            rest = &rest[1..];
        }
        Some((place, rest))
    }

    /// Значение столбца по ключу или подписи.
    fn find_value(&self, place: Place, part: &Part) -> Option<Scalar> {
        let column = self.column(place);
        let text = part.text.as_str();
        let has_blank = || column.codes.contains(&0);
        let is_blank = if part.is_key {
            text.is_empty()
        } else {
            same(text, "(blank)") || same(text, "(пусто)")
        };
        if is_blank && has_blank() {
            return Some(Scalar::Blank);
        }
        let number = || ro_calc::coerce::parse_number(text, Language::English).map(Scalar::Number);
        let date = || from_iso(text).map(Scalar::Date);
        let logical = || match text.to_lowercase().as_str() {
            "true" => Some(Scalar::Logical(true)),
            "false" => Some(Scalar::Logical(false)),
            _ => None,
        };
        let known = |value: Scalar| {
            let code = column.code(&value)?;
            Some(column.values[code as usize].clone())
        };
        known(Scalar::text(text))
            .or_else(|| known(number()?))
            .or_else(|| known(date()?))
            .or_else(|| known(logical()?))
            .or_else(|| {
                let mut values = column.values[1..].iter();
                values.find(|own| same(&own.string(), text)).cloned()
            })
    }

    /// Существующие значения столбца по порядку.
    fn values_of(&self, place: Place) -> Vec<Coordinate> {
        let column = self.column(place);
        let from = usize::from(!column.codes.contains(&0));
        let mut values: Vec<Scalar> = column.values[from..].to_vec();
        values.sort_by(|a, b| column.compare(a, b));
        values
            .into_iter()
            .map(|value| Coordinate::Value(place, value))
            .collect()
    }
}
