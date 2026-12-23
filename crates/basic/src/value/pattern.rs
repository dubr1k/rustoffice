//! `VBScript.RegExp` и результаты его поиска.
//!
//! Число шагов поиска ограничено, поэтому выражение из чужого файла не
//! остановит программу.

use std::cell::RefCell;
use std::rc::Rc;

use fancy_regex::{Captures, Regex, RegexBuilder};

use super::{Object, Value};
use crate::Locale;
use crate::fault::Fault;

const MAX_STEPS: usize = 200_000;

#[derive(Debug)]
pub enum Pattern {
    Expression(RefCell<Expression>),
    /// `MatchCollection` или `SubMatches`.
    List(Vec<Value>, &'static str),
    Match {
        text: Rc<str>,
        /// Место в знаках с нуля.
        at: usize,
        groups: Vec<Value>,
    },
}

#[derive(Debug, Default)]
pub struct Expression {
    text: String,
    is_global: bool,
    ignores_case: bool,
    is_multiline: bool,
    ready: Option<Rc<Regex>>,
}

impl Default for Pattern {
    fn default() -> Self {
        Self::Expression(RefCell::default())
    }
}

fn object(own: Pattern) -> Value {
    Value::Object(Object::Pattern(Rc::new(own)))
}

impl Expression {
    fn regex(&mut self) -> Result<Rc<Regex>, Fault> {
        if let Some(own) = &self.ready {
            return Ok(Rc::clone(own));
        }
        let own = RegexBuilder::new(&self.text)
            .case_insensitive(self.ignores_case)
            .multi_line(self.is_multiline)
            .backtrack_limit(MAX_STEPS)
            .build();
        let own = Rc::new(own.map_err(|_| Fault::PATTERN.about(self.text.clone()))?);
        self.ready = Some(Rc::clone(&own));
        Ok(own)
    }
}

impl Pattern {
    pub(super) fn class(&self) -> &str {
        match self {
            Self::Expression(_) => "RegExp",
            Self::List(_, class) => class,
            Self::Match { .. } => "Match",
        }
    }

    pub(crate) fn items(&self) -> Vec<Value> {
        match self {
            Self::List(own, _) => own.clone(),
            _ => Vec::new(),
        }
    }

    pub(crate) fn member(
        &self,
        name: &str,
        given: &[Value],
        locale: Locale,
    ) -> Result<Value, Fault> {
        let text = |at: usize| {
            let own = given.get(at).ok_or(Fault::OPTIONAL)?;
            own.to_text(locale)
        };
        Ok(match (self, name) {
            (Self::Expression(own), "pattern") => Value::text(own.borrow().text.clone()),
            (Self::Expression(own), "global") => Value::Boolean(own.borrow().is_global),
            (Self::Expression(own), "ignorecase") => Value::Boolean(own.borrow().ignores_case),
            (Self::Expression(own), "multiline") => Value::Boolean(own.borrow().is_multiline),
            (Self::Expression(own), "test") => {
                let regex = own.borrow_mut().regex()?;
                Value::Boolean(regex.is_match(&*text(0)?).map_err(|_| Fault::PATTERN)?)
            }
            (Self::Expression(own), "execute") => {
                let regex = own.borrow_mut().regex()?;
                let limit = if own.borrow().is_global {
                    usize::MAX
                } else {
                    1
                };
                matches(&regex, &text(0)?, limit)?
            }
            (Self::Expression(own), "replace") => {
                let regex = own.borrow_mut().regex()?;
                let limit = usize::from(!own.borrow().is_global);
                let new = text(1)?;
                let new = |own: &Captures<'_, str>| expand(&new, own);
                let old = text(0)?;
                let output = regex.try_replacen(&old, limit, new);
                Value::text(output.map_err(|_| Fault::PATTERN)?.into_owned())
            }
            (Self::List(own, _), "count") => Value::count(own.len()),
            (Self::List(own, _), "item" | "") => {
                let at = given.first().ok_or(Fault::OPTIONAL)?.whole()?;
                let at = usize::try_from(at).map_err(|_| Fault::SUBSCRIPT)?;
                own.get(at).cloned().ok_or(Fault::SUBSCRIPT)?
            }
            (Self::Match { text, .. }, "value" | "item" | "") => Value::from(&**text),
            (Self::Match { text, .. }, "length") => Value::count(text.chars().count()),
            (Self::Match { at, .. }, "firstindex") => Value::count(*at),
            (Self::Match { groups, .. }, "submatches") => {
                let list = object(Self::List(groups.clone(), "SubMatches"));
                match (given, &list) {
                    ([], _) => list,
                    (_, Value::Object(Object::Pattern(own))) => {
                        own.member("item", given, locale)?
                    }
                    _ => return Err(Fault::MEMBER),
                }
            }
            _ => return Err(Fault::MEMBER.about(name)),
        })
    }

    pub(crate) fn set(&self, name: &str, value: &Value, locale: Locale) -> Result<(), Fault> {
        let Self::Expression(own) = self else {
            return Err(Fault::MEMBER.about(name));
        };
        let mut own = own.borrow_mut();
        match name {
            "pattern" => own.text = value.to_text(locale)?.to_string(),
            "global" => own.is_global = value.truth(locale)?,
            "ignorecase" => own.ignores_case = value.truth(locale)?,
            "multiline" => own.is_multiline = value.truth(locale)?,
            _ => return Err(Fault::MEMBER.about(name)),
        }
        own.ready = None;
        Ok(())
    }
}

fn matches(regex: &Regex, text: &str, limit: usize) -> Result<Value, Fault> {
    let mut output = Vec::new();
    // Место в знаках считается от прежнего совпадения, а не с начала.
    let (mut seen, mut letters) = (0, 0);
    for own in regex.captures_iter(text).take(limit) {
        let own = own.map_err(|_| Fault::PATTERN)?;
        let Some(whole) = own.get(0) else {
            continue;
        };
        letters += text[seen..whole.start()].chars().count();
        seen = whole.start();
        let groups = (1..own.len()).map(|at| {
            let group = own.get(at);
            group.map_or(Value::Empty, |own| Value::from(own.as_str()))
        });
        output.push(object(Pattern::Match {
            text: whole.as_str().into(),
            at: letters,
            groups: groups.collect(),
        }));
    }
    Ok(object(Pattern::List(output, "MatchCollection")))
}

/// Подставляет `$1`, `$&` и `$$`.
fn expand(text: &str, own: &Captures<'_, str>) -> String {
    let group = |at: usize| own.get(at).map_or("", |own| own.as_str());
    let mut output = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('$') {
        output.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count().min(2);
        // Из `$12` берётся первая группа, если двенадцатой нет.
        let known = (1..=digits).rev().find_map(|size| {
            let at: usize = rest[..size].parse().ok()?;
            (1..own.len()).contains(&at).then_some((at, size))
        });
        if let Some((at, size)) = known {
            output.push_str(group(at));
            rest = &rest[size..];
        } else if let Some(after) = rest.strip_prefix('&') {
            output.push_str(group(0));
            rest = after;
        } else {
            output.push('$');
            rest = rest.strip_prefix('$').unwrap_or(rest);
        }
    }
    output + rest
}
