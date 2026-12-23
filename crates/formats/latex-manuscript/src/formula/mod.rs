//! Формулы: где они начинаются и заканчиваются и как стоят на странице.

mod breadth;
mod display;
mod normal;
mod words;

use std::sync::Arc;

pub(crate) use breadth::measure;
pub(crate) use normal::RowMarks;

use ro_equations::{Equation, EquationError};
use ro_manuscript::{Align, Piece, TextLook};

use crate::NoticeKind;
use crate::engine::Engine;
use crate::token::{Kind, Token, source, trim};

/// Сколько неизвестных команд заменяется их именами в одной формуле.
const MAX_REPAIRS: usize = 30;

impl Engine<'_> {
    /// Знак `$` в тексте.
    pub(crate) fn dollar(&mut self) {
        let next = self.next();
        let is_display = next.as_ref().is_some_and(|own| own.kind == Kind::Math);
        if let Some(next) = next.filter(|_| !is_display) {
            self.mouth.back(next);
        }
        let tokens = self.until(|token| token.kind == Kind::Math);
        if !is_display {
            return self.inline_formula(tokens);
        }
        // Второй знак пары.
        if self.mouth.peek().is_some_and(|own| own.kind == Kind::Math) {
            self.next();
        }
        self.display("equation*", tokens);
    }

    pub(crate) fn formula_command(&mut self, name: &str) -> bool {
        match name {
            "(" | "ensuremath" => {
                let tokens = match name {
                    "(" => self.until(|token| token.is_command(")")),
                    _ => self.required(),
                };
                self.inline_formula(tokens);
            }
            "[" => {
                let tokens = self.until(|token| token.is_command("]"));
                self.display("equation*", tokens);
            }
            ")" | "]" => {}
            "ce" | "cf" => {
                let text = self.required();
                let text = crate::token::source(&text);
                match self.equation(crate::chemistry::formula(&text)) {
                    Ok(equation) => self.piece(Piece::Equation(Arc::new(equation), None)),
                    Err(_) => self.write(&text),
                }
            }
            _ => return self.sign_command(name),
        }
        true
    }

    /// Математический знак вне формулы: в LaTeX это ошибка, а текст понятен.
    fn sign_command(&mut self, name: &str) -> bool {
        let known = Equation::parse(&format!("\\{name}")).ok();
        let node = known.as_ref().map(|own| own.row().nodes());
        if let Some([ro_equations::Node::Text { text, .. }]) = node {
            let text = text.clone();
            self.write(&text);
            return true;
        }
        false
    }

    pub(crate) fn begin_formula(&mut self, name: &str) -> bool {
        let is_known = matches!(
            name.trim_end_matches('*'),
            "equation"
                | "displaymath"
                | "math"
                | "align"
                | "alignat"
                | "flalign"
                | "gather"
                | "multline"
                | "eqnarray"
                | "dmath"
        );
        if name == "subequations" {
            self.step("equation");
            let parent = self.shown("equation");
            self.scope.mark = Some((parent.clone(), "equation".into()));
            self.parent = Some((parent, self.value("equation")));
            self.set("equation", 0);
            return true;
        }
        if !is_known {
            return false;
        }
        if name.starts_with("alignat") {
            self.required();
        }
        let tokens = self.environment_body();
        match name {
            "math" => self.inline_formula(tokens),
            "displaymath" => self.display("equation*", tokens),
            "dmath" => self.display("equation", tokens),
            name => self.display(name, tokens),
        }
        self.close();
        true
    }

    pub(crate) fn end_formula(&mut self, name: &str) -> bool {
        if name != "subequations" {
            return false;
        }
        if let Some((_, value)) = self.parent.take() {
            self.set("equation", value);
        }
        true
    }

    /// Содержимое окружения до его конца вместе с вложенными. Команды
    /// документа, в которых спрятаны границы, раскрываются.
    pub(crate) fn environment_body(&mut self) -> Vec<Token> {
        let mut output = Vec::new();
        let mut depth = 0_usize;
        while let Some(token) = self.next() {
            if matches!(token.kind, Kind::Stop | Kind::Leave) {
                self.mouth.back(token);
                break;
            }
            if token.is_command("begin") {
                depth += 1;
            } else if token.is_command("end") {
                if depth == 0 {
                    self.required();
                    break;
                }
                depth -= 1;
            } else if self.hides_border(&token) {
                self.expand(&token);
                continue;
            }
            output.push(token);
        }
        output
    }

    /// Начинается ли команда документа с границы окружения.
    fn hides_border(&self, token: &Token) -> bool {
        let own = token.name().and_then(|name| self.macros.get(name));
        let Some(crate::define::Definition::Macro { body, .. }) = own.map(|own| &**own) else {
            return false;
        };
        let count = |name: &str| body.iter().filter(|own| own.is_command(name)).count();
        count("begin") != count("end")
    }

    pub(crate) fn inline_formula(&mut self, tokens: Vec<Token>) {
        if !self.in_body || trim(&tokens).is_empty() {
            return;
        }
        let text = self.normal(tokens.clone());
        match self.equation(text) {
            Ok(equation) => self.piece(Piece::Equation(Arc::new(equation), None)),
            Err(error) => self.failed(error, &tokens),
        }
    }

    /// Формула, которую не удалось разобрать, остаётся исходной записью.
    fn failed(&mut self, error: EquationError, tokens: &[Token]) {
        if error == EquationError::Empty {
            return;
        }
        self.notice(NoticeKind::Formula(Box::new(error)));
        let look = TextLook {
            font: Some(self.faces.mono.clone()),
            ..self.scope.look.clone()
        };
        let look = std::mem::replace(&mut self.scope.look, look);
        let text = source(trim(tokens)).replace("\n\n", " ");
        self.write(&text);
        self.scope.look = look;
    }

    /// Разбирает запись формулы. Команды, которых нет в уравнениях, заменяются
    /// своими именами.
    fn equation(&mut self, mut text: String) -> Result<Equation, EquationError> {
        for _ in 0..MAX_REPAIRS {
            match Equation::parse(&text) {
                Err(EquationError::UnknownCommand { name, .. }) if !name.is_empty() => {
                    self.notice(NoticeKind::Command(name.clone()));
                    text = without(&text, &name);
                }
                other => return other,
            }
        }
        Equation::parse(&text)
    }

    /// Отдельный абзац с формулой посередине или у края.
    fn formula_side(&self) -> Align {
        match self.flags.get("fleqn").copied().unwrap_or(false) {
            true => Align::Start,
            false => Align::Center,
        }
    }
}

/// Заменяет команду её именем прямым начертанием.
fn without(text: &str, name: &str) -> String {
    let command = format!("\\{name}");
    let mut output = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(&command) {
        let after = &rest[at + command.len()..];
        output.push_str(&rest[..at]);
        // Начало более длинного имени — другая команда.
        match after.starts_with(|next: char| next.is_ascii_alphabetic()) {
            true => output.push_str(&command),
            false => output.push_str(&format!("\\mathrm{{{name}}}")),
        }
        rest = after;
    }
    output.push_str(rest);
    output
}
