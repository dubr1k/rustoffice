//! Вычисление выражений.

use super::frame::Hidden;
use super::names::Found;
use super::place::{Index, Spot};
use super::{Break, Machine, Passed};
use crate::fault::Fault;
use crate::library;
use crate::syntax::{Argument, Binary, Expr, Mark, Name, Unary};
use crate::value::{self, CENTS, Object, Value};

/// Сколько раз подряд свойство по умолчанию может вернуть новый объект.
const MAX_DEFAULTS: usize = 8;

impl Machine<'_> {
    /// Значение выражения. Объект остаётся объектом.
    pub(super) fn evaluate(&mut self, expr: &Expr) -> Result<Value, Break> {
        self.nested(|own| own.value(expr))
    }

    /// Значение без объектов: вместо объекта берётся его свойство по умолчанию.
    pub(super) fn scalar(&mut self, expr: &Expr) -> Result<Value, Break> {
        let value = self.evaluate(expr)?;
        self.plain(value)
    }

    pub(crate) fn plain(&mut self, mut value: Value) -> Result<Value, Break> {
        for _ in 0..MAX_DEFAULTS {
            let Value::Object(object) = &value else {
                return Ok(value);
            };
            value = match object {
                Object::Nothing => return Err(Fault::OBJECT.into()),
                Object::Foreign(own) => self.host.call(own, "", &[])?,
                Object::Error => Value::Long(self.error.number),
                _ => return Err(Fault::MEMBER.into()),
            };
        }
        Err(Fault::MEMBER.into())
    }

    fn value(&mut self, expr: &Expr) -> Result<Value, Break> {
        let locale = self.locale;
        Ok(match expr {
            Expr::Number(own, mark) => match mark {
                Mark::Single => Value::Single(*own as f32),
                Mark::Currency => Value::Currency((own * CENTS as f64).round_ties_even() as i64),
                _ => Value::Double(*own),
            },
            Expr::Whole(own, mark) => match mark {
                Mark::Long => i32::try_from(*own).map_or(Value::Huge(*own), Value::Long),
                Mark::Huge => Value::Huge(*own),
                _ => match i32::try_from(*own) {
                    Ok(_) => Value::whole_number(*own),
                    // Длинное число без знака типа — дробное.
                    Err(_) => Value::Double(*own as f64),
                },
            },
            Expr::Text(own) => Value::from(&**own),
            Expr::Date(own) => Value::Date(*own),
            Expr::True => Value::Boolean(true),
            Expr::False => Value::Boolean(false),
            Expr::Empty => Value::Empty,
            Expr::Null => Value::Null,
            Expr::Nothing => Value::NOTHING,
            Expr::Me => self.me()?,
            Expr::Group(own) => return self.evaluate(own),
            Expr::New(class) => return self.create(class),
            Expr::AddressOf(name) => return Err(Break::Blocked(format!("AddressOf {name}"))),
            Expr::TypeOf(own, class) => {
                let value = self.evaluate(own)?;
                Value::Boolean(self.is_class(&value, class))
            }
            Expr::Unary(kind, own) => {
                let value = self.scalar(own)?;
                match kind {
                    Unary::Minus => value::negate(&value, locale)?,
                    Unary::Not => value::not(&value, locale)?,
                }
            }
            Expr::Binary(kind, left, right) => {
                let (left, right) = match kind {
                    // `Is` сравнивает сами объекты.
                    Binary::Is => (self.evaluate(left)?, self.evaluate(right)?),
                    _ => (self.scalar(left)?, self.scalar(right)?),
                };
                self.tick()?;
                if let (Value::Text(one), Value::Text(two)) = (&left, &right) {
                    self.check_memory(one.len() + two.len())?;
                }
                value::binary(*kind, &left, &right, self.rules())?
            }
            Expr::Name(_)
            | Expr::Call(..)
            | Expr::Member(..)
            | Expr::With
            | Expr::Bang(..)
            | Expr::Bracketed(_) => {
                let spot = self.spot(expr)?;
                return self.read(&spot);
            }
        })
    }

    pub(super) fn me(&mut self) -> Result<Value, Break> {
        let me = self.top().me.clone();
        let me = me.or_else(|| self.objects[self.module()].clone());
        Ok(Value::Object(me.ok_or(Fault::OBJECT)?))
    }

    fn is_class(&self, value: &Value, class: &str) -> bool {
        let Value::Object(object) = value else {
            return false;
        };
        let has_interface = || match object {
            Object::Instance(own) => {
                let unit = &self.program.units[own.module];
                unit.interfaces.iter().any(|own| &**own == class)
            }
            _ => false,
        };
        let is_object = class == "object" && !matches!(object, Object::Nothing);
        let own = object.class().to_lowercase();
        // Перед именем класса может стоять библиотека: MSForms.TextBox.
        let short = class.rsplit('.').next().unwrap_or(class);
        is_object || own == class || own == short || has_interface()
    }

    /// Место или готовое значение выражения.
    pub(super) fn spot(&mut self, expr: &Expr) -> Result<Spot, Break> {
        match expr {
            Expr::Name(name) => self.name(name, &[]),
            Expr::With => {
                let frame = self.top();
                // Шаг уже продвинут, текущий стоит перед ним.
                let step = frame.code.steps.get(frame.at.wrapping_sub(1));
                let place = step.and_then(|own| own.with);
                match place.map(|place| &frame.places[place]) {
                    Some(Hidden::With(own)) => Ok(own.clone()),
                    _ => Err(Fault::OBJECT.into()),
                }
            }
            Expr::Bracketed(text) => Ok(Spot::Value(self.host.bracket(text)?)),
            Expr::Member(base, name) => self.nested(|own| own.member_spot(base, name, &[])),
            Expr::Bang(base, name) => {
                let base = self.evaluate(base)?;
                let key = Passed::value(Value::from(&**name));
                self.default(&base, vec![key]).map(Spot::Value)
            }
            Expr::Call(function, arguments) => self.nested(|own| match &**function {
                Expr::Name(name) => own.name(name, arguments),
                Expr::Member(base, name) => own.member_spot(base, name, arguments),
                other => {
                    let base = own.spot(other)?;
                    own.index(base, arguments)
                }
            }),
            other => Ok(Spot::Value(self.evaluate(other)?)),
        }
    }

    /// Имя, может быть, с аргументами.
    fn name(&mut self, name: &Name, arguments: &[Argument]) -> Result<Spot, Break> {
        // Внутри функции её имя с аргументами — новый вызов, а не результат.
        let frame = self.top();
        let is_own = !arguments.is_empty() && frame.code.has_result() && frame.code.name == *name;
        let is_array = frame.code.returns_array;
        let found = match is_own && !is_array {
            true => Found::Code(frame.code.clone(), frame.me.clone()),
            false => self.find(name)?,
        };
        Ok(Spot::Value(match found {
            Found::Slot(slot) => return self.index(Spot::Slot(slot), arguments),
            Found::Value(value) if arguments.is_empty() => value,
            Found::Value(value) => return self.index(Spot::Value(value), arguments),
            Found::Code(code, me) => {
                // `Foo()(1)` пишут редко, поэтому лишние индексы у функции без
                // параметров относятся к её результату.
                if code.parameters.is_empty() && !arguments.is_empty() {
                    let value = self.invoke(&code, me, Vec::new())?;
                    return self.index(Spot::Value(value), arguments);
                }
                let passed = self.passed(arguments)?;
                self.invoke(&code, me, passed)?
            }
            Found::Face(face) => {
                let passed = self.passed(arguments)?;
                self.of_face(&face, name, passed)?
            }
            Found::Unit(at) => match self.object(at)? {
                Some(own) => return self.index(Spot::Value(Value::Object(own)), arguments),
                None => return Err(Fault::VARIABLE.about(&**name).into()),
            },
            Found::Library(function) => {
                let passed = self.passed(arguments)?;
                self.library(function, passed)?
            }
            Found::Unknown => {
                let passed = self.passed(arguments)?;
                if let Some(value) = self.outside(name, passed)? {
                    value
                } else if !arguments.is_empty() {
                    return Err(Fault::UNKNOWN.about(&**name).into());
                } else {
                    let slot = self.implicit(name)?;
                    return Ok(Spot::Slot(slot));
                }
            }
        }))
    }

    /// Имя, о котором знает хозяин. В модуле листа `Range` — его диапазон.
    pub(super) fn outside(
        &mut self,
        name: &Name,
        passed: Vec<Passed>,
    ) -> Result<Option<Value>, Break> {
        let given = Self::given(passed);
        if let Some(Object::Foreign(me)) = self.top().me.clone() {
            match self.host.call(&me, name, &given) {
                Err(fault) if fault.number == Fault::MEMBER.number => {}
                result => return Ok(result.map(Some)?),
            }
        }
        Ok(self.host.global(name, &given)?)
    }

    /// Необъявленная переменная, если модуль её разрешает.
    pub(super) fn implicit(&mut self, name: &Name) -> Result<value::Slot, Break> {
        let module = self.module();
        if self.program.units[module].is_explicit {
            return Err(Fault::VARIABLE.about(&**name).into());
        }
        let kind = self.kind(None, Some(name))?;
        let slot = self.fresh(kind)?;
        self.top().locals.insert(name.clone(), slot.clone());
        Ok(slot)
    }

    /// Член записи или объекта.
    fn member_spot(
        &mut self,
        base: &Expr,
        name: &Name,
        arguments: &[Argument],
    ) -> Result<Spot, Break> {
        if let Expr::Name(own) = base
            && let Some(spot) = self.qualified(own, name, arguments)?
        {
            return Ok(spot);
        }
        let base = self.spot(base)?;
        let is_record = match &base {
            Spot::Value(own) => matches!(own, Value::Record(_)),
            place => matches!(self.read(place)?, Value::Record(_)),
        };
        if is_record {
            return self.index(base.deeper(Index::Field(name.clone())), arguments);
        }
        let Value::Object(object) = self.read(&base)? else {
            return Err(Fault::OBJECT.about(&**name).into());
        };
        let passed = self.passed(arguments)?;
        self.member(&object, name, passed).map(Spot::Value)
    }

    /// `Module1.Имя`, `VBA.Left`, `Перечисление.Элемент`.
    fn qualified(
        &mut self,
        base: &Name,
        name: &Name,
        arguments: &[Argument],
    ) -> Result<Option<Spot>, Break> {
        if !matches!(self.find(base)?, Found::Unit(_) | Found::Unknown) {
            return Ok(None);
        }
        // Проверки отладки вычисляются, но работу не останавливают.
        if &**base == "debug" {
            self.passed(arguments)?;
            return Ok(Some(Spot::Value(Value::Empty)));
        }
        if library::is_namespace(base) {
            if let Some(value) = library::constant(name) {
                return Ok(Some(Spot::Value(value)));
            }
            let Some(function) = library::find(name) else {
                return Err(Fault::UNKNOWN.about(&**name).into());
            };
            let passed = self.passed(arguments)?;
            return self
                .library(function, passed)
                .map(|own| Some(Spot::Value(own)));
        }
        let program = std::rc::Rc::clone(&self.program);
        let own = program
            .units
            .iter()
            .position(|unit| unit.enumerations.contains_key(base));
        if let Some(at) = own
            && let Some(constant) = program.units[at].constants.get(name)
        {
            return self
                .constant(at, name, constant)
                .map(|own| Some(Spot::Slot(own)));
        }
        let Some(at) = program.find(base) else {
            return Ok(None);
        };
        let unit = &program.units[at];
        // Форма — экземпляр класса, её члены ищутся в нём.
        if unit.kind == crate::program::SourceKind::Form {
            return Ok(None);
        }
        if !unit.privates.contains(name)
            && let Some(slot) = self.shared[at].get(name).cloned()
        {
            return self.index(Spot::Slot(slot), arguments).map(Some);
        }
        if let Some(code) = unit.open_procedure(name, crate::program::Access::Call) {
            let me = self.objects[at].clone();
            let passed = self.passed(arguments)?;
            let value = self.invoke(code, me, passed)?;
            return Ok(Some(Spot::Value(value)));
        }
        if let Some(constant) = unit.constants.get(name) {
            return self
                .constant(at, name, constant)
                .map(|own| Some(Spot::Slot(own)));
        }
        // Остальное — члены объекта документа: Лист1.Range("A1").
        match self.objects[at] {
            Some(_) => Ok(None),
            None => Err(Fault::MEMBER.about(&**name).into()),
        }
    }

    /// Индекс массива или обращение к объекту по умолчанию.
    pub(super) fn index(&mut self, base: Spot, arguments: &[Argument]) -> Result<Spot, Break> {
        if arguments.is_empty() {
            return Ok(base);
        }
        let value = self.read(&base)?;
        if let Value::Array(_) = value {
            // Своя копия мешала бы менять массив на месте.
            drop(value);
            let at = self.indexes(arguments)?;
            return Ok(base.deeper(Index::At(at)));
        }
        let passed = self.passed(arguments)?;
        self.default(&value, passed).map(Spot::Value)
    }

    fn indexes(&mut self, arguments: &[Argument]) -> Result<Vec<i32>, Break> {
        let mut output = Vec::with_capacity(arguments.len());
        for own in arguments {
            let expr = own.value.as_ref().ok_or(Fault::SUBSCRIPT)?;
            output.push(self.scalar(expr)?.long(self.locale)?);
        }
        Ok(output)
    }

    /// Границы массива из объявления или `ReDim`.
    pub(super) fn bounds(
        &mut self,
        bounds: &[(Option<Expr>, Expr)],
    ) -> Result<Vec<(i32, i32)>, Break> {
        let module = self.module();
        let base = self.program.units[module].base;
        let mut output = Vec::with_capacity(bounds.len());
        for (first, last) in bounds {
            let first = match first {
                Some(own) => self.scalar(own)?.long(self.locale)?,
                None => base,
            };
            output.push((first, self.scalar(last)?.long(self.locale)?));
        }
        Ok(output)
    }
}
