//! Сокращения и термины пакетов `glossaries` и `acronym`.

use std::collections::HashMap;

use crate::engine::Engine;
use crate::token::{Kind, Token};

#[derive(Debug, Clone, Default)]
struct Term {
    short: Vec<Token>,
    long: Vec<Token>,
    /// Сокращение при первом упоминании раскрывается.
    is_new: bool,
}

#[derive(Default)]
pub(crate) struct Terms(HashMap<String, Term>);

/// Какая часть термина нужна.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    /// Полностью в первый раз, потом кратко.
    Usual,
    Short,
    Long,
    Full,
}

impl Engine<'_> {
    pub(crate) fn term_command(&mut self, name: &str) -> bool {
        match name {
            "newacronym" | "acrodef" | "newacro" => {
                self.optional();
                let key = self.name();
                if name != "newacronym" {
                    let short = self.optional();
                    let long = self.required();
                    let short = short.unwrap_or_else(|| crate::token::plain(&key, self.place));
                    self.add_term(key, short, long);
                    return true;
                }
                let short = self.required();
                let long = self.required();
                self.add_term(key, short, long);
            }
            // Строка списка сокращений.
            "acro" => {
                let key = self.name();
                let short = self.optional();
                let long = self.required();
                let short = short.unwrap_or_else(|| crate::token::plain(&key, self.place));
                self.add_term(key, short.clone(), long.clone());
                let mut line = vec![Token::command("item", self.place)];
                line.push(Token::new(Kind::Char('['), self.place));
                line.push(Token::new(Kind::Open, self.place));
                line.extend(short);
                line.push(Token::new(Kind::Close, self.place));
                line.push(Token::new(Kind::Char(']'), self.place));
                line.extend(long);
                self.mouth.push(line);
            }
            "newglossaryentry" | "longnewglossaryentry" => {
                let key = self.name();
                let options = self.required();
                if name.starts_with("long") {
                    self.required();
                }
                let settings = self.settings(&options);
                let find = |wanted: &str| {
                    let mut all = settings.iter();
                    let own = all.find(|(key, _)| key == wanted);
                    own.and_then(|(_, value)| value.clone())
                };
                let shown = find("text").or_else(|| find("name")).unwrap_or_default();
                let term = Term {
                    short: shown.clone(),
                    long: shown,
                    is_new: false,
                };
                self.terms.0.insert(key, term);
            }
            _ => return self.show_term(name),
        }
        true
    }

    fn add_term(&mut self, key: String, short: Vec<Token>, long: Vec<Token>) {
        self.labels
            .found
            .terms
            .insert(key.clone(), (short.clone(), long.clone()));
        // Список сокращений может стоять после их упоминания.
        let is_new = self.terms.0.get(&key).is_none_or(|own| own.is_new);
        let term = Term {
            short,
            long,
            is_new,
        };
        self.terms.0.insert(key, term);
    }

    fn show_term(&mut self, name: &str) -> bool {
        let is_many = matches!(name, "glspl" | "Glspl" | "acp" | "acsp" | "aclp");
        let part = match name {
            "gls" | "Gls" | "GLS" | "glspl" | "Glspl" | "ac" | "Ac" | "acp" => Part::Usual,
            "acrshort" | "glsentryshort" | "acs" | "acsp" => Part::Short,
            "acrlong" | "glsentrylong" | "acl" | "aclp" | "glsentrytext" | "glsentryname" => {
                Part::Long
            }
            "acrfull" | "acf" => Part::Full,
            _ => return false,
        };
        self.star();
        self.optional();
        let key = self.name();
        self.optional();
        if !self.terms.0.contains_key(&key)
            && let Some((short, long)) = self.labels.term(&key)
        {
            let term = Term {
                short,
                long,
                is_new: true,
            };
            self.terms.0.insert(key.clone(), term);
        }
        let Some(term) = self.terms.0.get_mut(&key) else {
            self.write(&key);
            return true;
        };
        let is_full = part == Part::Full || part == Part::Usual && term.is_new;
        if self.in_body && part != Part::Long {
            term.is_new = false;
        }
        let place = self.place;
        let mut tokens = match (is_full, part) {
            (true, _) | (_, Part::Long) => term.long.clone(),
            _ => term.short.clone(),
        };
        if name.starts_with(char::is_uppercase)
            && let Some(first) = tokens.first_mut()
            && let Kind::Char(symbol) = &mut first.kind
        {
            *symbol = symbol.to_uppercase().next().unwrap_or(*symbol);
        }
        let ending = crate::token::plain("s", place);
        if is_many {
            tokens.extend(ending.clone());
        }
        if is_full {
            tokens.extend(crate::token::plain(" (", place));
            tokens.extend(term.short.clone());
            if is_many {
                tokens.extend(ending);
            }
            tokens.extend(crate::token::plain(")", place));
        }
        self.mouth.push(tokens);
        true
    }
}
