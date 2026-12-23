//! Объявления модуля: переменные, постоянные, типы, перечисления, процедуры.

use ro_i18n::Phrase;

use super::parser::{Parsed, Parser};
use super::{
    Constant, Enumeration, Expr, Form, Mark, Module, Name, Parameter, Procedure, Record, TypeName,
    Variable,
};
use crate::TokenKind;

impl Parser<'_> {
    pub(super) fn module(mut self) -> Parsed<Module> {
        let mut module = Module::default();
        loop {
            self.separators();
            if self.kind().is_none() {
                return Ok(module);
            }
            self.member(&mut module)?;
            self.finish()?;
        }
    }

    fn member(&mut self, module: &mut Module) -> Parsed<()> {
        if self.take("attribute") {
            self.skip();
            return Ok(());
        }
        if self.take("option") {
            return self.option(module);
        }
        if self.take("implements") {
            module.interfaces.push(self.type_name()?);
            return Ok(());
        }
        if let Some(kind) = letters_type(self.word()) {
            self.at += 1;
            return self.letters(kind, module);
        }
        let mut is_private = None;
        let mut is_static = false;
        loop {
            if self.take("private") {
                is_private = Some(true);
            } else if self.take("public") || self.take("global") || self.take("friend") {
                is_private = Some(false);
            } else if self.is("static") && self.starts_procedure(self.at + 1) {
                self.at += 1;
                is_static = true;
            } else {
                break;
            }
        }
        // Процедура без пометки открыта, переменная закрыта.
        let is_closed = is_private.unwrap_or(false);
        if self.starts_procedure(self.at) {
            let mut procedure = self.procedure()?;
            procedure.is_private = is_closed;
            procedure.is_static = is_static;
            module.procedures.push(procedure);
        } else if self.take("const") {
            let own = self.list(Self::constant)?;
            let is_closed = is_private.unwrap_or(true);
            module
                .constants
                .extend(own.into_iter().map(|own| (own, is_closed)));
        } else if self.is("type") && self.is_word_at(self.at + 1) {
            self.at += 1;
            module.records.push(self.record(is_closed)?);
        } else if self.is("enum") && self.is_word_at(self.at + 1) {
            self.at += 1;
            module.enumerations.push(self.enumeration(is_closed)?);
        } else if self.take("declare") {
            let _ = self.take("ptrsafe");
            if !self.take("sub") {
                self.expect("function")?;
            }
            module.external.push(self.name()?.0);
            self.skip();
        } else if self.is("event") && self.is_word_at(self.at + 1) {
            self.at += 1;
            module.events.push(self.name()?.0);
            self.parameters()?;
        } else if self.take("dim") || is_private.is_some() {
            let own = self.list(Self::variable)?;
            let is_closed = is_private.unwrap_or(true);
            module
                .variables
                .extend(own.into_iter().map(|own| (own, is_closed)));
        } else {
            return self.fail(Phrase::new(
                "вне процедуры могут стоять только объявления",
                "only declarations can stand outside a procedure",
            ));
        }
        Ok(())
    }

    fn is_word_at(&self, at: usize) -> bool {
        self.kind_at(at) == Some(TokenKind::Word)
    }

    fn starts_procedure(&self, at: usize) -> bool {
        let is_property = self.is_at(at, "property")
            && ["get", "let", "set"]
                .iter()
                .any(|word| self.is_at(at + 1, word));
        self.is_at(at, "sub") || self.is_at(at, "function") || is_property
    }

    fn option(&mut self, module: &mut Module) -> Parsed<()> {
        if self.take("explicit") {
            module.is_explicit = true;
        } else if self.take("base") {
            module.base = match self.word() {
                "0" => 0,
                "1" => 1,
                _ => return self.unexpected(),
            };
            self.at += 1;
        } else if self.take("compare") {
            // Порядок базы данных Access тоже не различает регистр.
            module.compares_text = !self.is("binary");
            self.at += 1;
        } else {
            self.expect("private")?;
            self.expect("module")?;
        }
        Ok(())
    }

    /// `DefInt I-N, X`
    fn letters(&mut self, kind: &str, module: &mut Module) -> Parsed<()> {
        let ranges = self.list(|own| {
            let first = own.letter()?;
            let last = match own.take_sign("-") {
                true => own.letter()?,
                false => first,
            };
            Ok((first, last))
        })?;
        let ranges = ranges.into_iter();
        module
            .letters
            .extend(ranges.map(|(first, last)| (first, last, kind.into())));
        Ok(())
    }

    fn letter(&mut self) -> Parsed<char> {
        let name = self.name()?.0;
        match name.chars().next() {
            Some(letter) => Ok(letter),
            None => self.unexpected(),
        }
    }

    fn record(&mut self, is_private: bool) -> Parsed<Record> {
        let name = self.name()?.0;
        let mut fields = Vec::new();
        loop {
            self.separators();
            if self.is("end") && self.is_at(self.at + 1, "type") {
                self.at += 2;
                return Ok(Record {
                    name,
                    is_private,
                    fields,
                });
            }
            fields.push(self.variable()?);
            self.finish()?;
        }
    }

    fn enumeration(&mut self, is_private: bool) -> Parsed<Enumeration> {
        let name = self.name()?.0;
        let mut items = Vec::new();
        loop {
            self.separators();
            if self.is("end") && self.is_at(self.at + 1, "enum") {
                self.at += 2;
                return Ok(Enumeration {
                    name,
                    is_private,
                    items,
                });
            }
            let item = self.name()?.0;
            let value = match self.take_sign("=") {
                true => Some(self.expression()?),
                false => None,
            };
            items.push((item, value));
            self.finish()?;
        }
    }

    pub(super) fn constant(&mut self) -> Parsed<Constant> {
        let (name, mark) = self.name()?;
        let kind = self.kind_of(mark)?;
        self.expect_sign("=")?;
        let value = self.expression()?;
        Ok(Constant { name, kind, value })
    }

    pub(super) fn variable(&mut self) -> Parsed<Variable> {
        let has_events = self.take("withevents");
        let (name, mark) = self.name()?;
        let bounds = match self.is_sign("(") {
            true => Some(self.bounds()?),
            false => None,
        };
        let kind = self.kind_of(mark)?;
        Ok(Variable {
            name,
            kind,
            bounds,
            has_events,
        })
    }

    /// Границы массива в скобках. Пустые скобки — динамический массив.
    pub(super) fn bounds(&mut self) -> Parsed<Vec<(Option<Expr>, Expr)>> {
        self.expect_sign("(")?;
        if self.take_sign(")") {
            return Ok(Vec::new());
        }
        let bounds = self.list(|own| {
            let first = own.expression()?;
            Ok(match own.take("to") {
                true => (Some(first), own.expression()?),
                false => (None, first),
            })
        })?;
        self.expect_sign(")")?;
        Ok(bounds)
    }

    /// Тип после `As` или по знаку в конце имени.
    pub(super) fn kind_of(&mut self, mark: Option<char>) -> Parsed<Option<TypeName>> {
        if !self.take("as") {
            return Ok(mark.and_then(marked).map(|name| TypeName {
                name: name.into(),
                is_new: false,
                length: None,
            }));
        }
        let is_new = self.take("new");
        let name = self.type_name()?;
        let mut length = None;
        if self.take_sign("*") {
            let Expr::Whole(size, Mark::None) = self.expression()? else {
                return self.fail(LENGTH);
            };
            let size = u32::try_from(size).ok().filter(|size| *size <= 65_526);
            let Some(size) = size else {
                return self.fail(LENGTH);
            };
            length = Some(size);
        }
        Ok(Some(TypeName {
            name,
            is_new,
            length,
        }))
    }

    fn procedure(&mut self) -> Parsed<Procedure> {
        let first = self.line();
        let (form, end) = if self.take("sub") {
            (Form::Sub, "sub")
        } else if self.take("function") {
            (Form::Function, "function")
        } else {
            self.expect("property")?;
            let form = match self.word().to_ascii_lowercase().as_str() {
                "get" => Form::Get,
                "let" => Form::Let,
                _ => Form::Set,
            };
            self.at += 1;
            (form, "property")
        };
        let title = self.title();
        let (name, mark) = self.name()?;
        let parameters = self.parameters()?;
        let result = self.kind_of(mark)?;
        // `As String()` — функция возвращает массив.
        let returns_array = self.take_sign("(");
        if returns_array {
            self.expect_sign(")")?;
        }
        self.finish()?;
        let body = self.block()?;
        let last = self.line();
        self.expect("end")?;
        self.expect(end)?;
        Ok(Procedure {
            name,
            title,
            form,
            is_private: false,
            is_static: false,
            parameters,
            result,
            returns_array,
            body,
            first,
            last,
        })
    }

    fn parameters(&mut self) -> Parsed<Vec<Parameter>> {
        if !self.take_sign("(") || self.take_sign(")") {
            return Ok(Vec::new());
        }
        let parameters = self.list(Self::parameter)?;
        self.expect_sign(")")?;
        Ok(parameters)
    }

    fn parameter(&mut self) -> Parsed<Parameter> {
        let (mut is_optional, mut is_by_value, mut is_list) = (false, false, false);
        loop {
            if self.take("optional") {
                is_optional = true;
            } else if self.take("byval") {
                is_by_value = true;
            } else if self.take("paramarray") {
                is_list = true;
            } else if !self.take("byref") {
                break;
            }
        }
        let (name, mark): (Name, _) = self.name()?;
        let is_array = self.take_sign("(");
        if is_array {
            self.expect_sign(")")?;
        }
        let kind = self.kind_of(mark)?;
        let default = match self.take_sign("=") {
            true => Some(self.expression()?),
            false => None,
        };
        Ok(Parameter {
            name,
            kind,
            is_by_value,
            is_optional,
            is_list,
            is_array,
            default,
        })
    }
}

const LENGTH: Phrase = Phrase::new(
    "длина строки должна быть числом от 0 до 65526",
    "the string length must be a number from 0 to 65526",
);

/// Тип по знаку в конце имени.
fn marked(mark: char) -> Option<&'static str> {
    Some(match mark {
        '%' => "integer",
        '&' => "long",
        '^' => "longlong",
        '!' => "single",
        '#' => "double",
        '@' => "currency",
        '$' => "string",
        _ => return None,
    })
}

fn letters_type(word: &str) -> Option<&'static str> {
    Some(match word.to_ascii_lowercase().as_str() {
        "defbool" => "boolean",
        "defbyte" => "byte",
        "defint" => "integer",
        "deflng" => "long",
        "deflnglng" => "longlong",
        "deflngptr" => "longptr",
        "defcur" => "currency",
        "defsng" => "single",
        "defdbl" => "double",
        "defdate" => "date",
        "defstr" => "string",
        "defobj" => "object",
        "defvar" => "variant",
        _ => return None,
    })
}
