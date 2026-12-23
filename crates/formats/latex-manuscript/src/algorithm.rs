//! Алгоритмы пакетов `algorithmicx` и `algorithmic`.

use ro_manuscript::Align;

use crate::engine::Engine;
use crate::measure::twips;
use crate::token::Token;

/// Отступ одного уровня, в пунктах TeX.
const STEP: f64 = 15.0;

/// Запись алгоритма, которая сейчас собирается.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Steps {
    level: usize,
    line: usize,
    /// Через сколько строк печатается номер. Ноль — без номеров.
    every: usize,
}

impl Engine<'_> {
    pub(crate) fn begin_algorithm(&mut self, name: &str) -> bool {
        if !matches!(name, "algorithmic" | "algpseudocode") {
            return false;
        }
        let every = self.optional();
        let every = every.map_or(0, |own| self.number(&own));
        if self.in_body {
            self.settle_item();
            self.interrupt();
        }
        self.scope.align = Some(Align::Start);
        self.scope.first = Some(0);
        self.scope.steps = Some(Steps {
            every: usize::try_from(every).unwrap_or(0),
            ..Steps::default()
        });
        true
    }

    pub(crate) fn end_algorithm(&mut self, name: &str) -> bool {
        if !matches!(name, "algorithmic" | "algpseudocode") {
            return false;
        }
        self.interrupt();
        true
    }

    pub(crate) fn algorithm_command(&mut self, name: &str) -> bool {
        if self.scope.steps.is_none() {
            return false;
        }
        // В пакете `algorithmic` имена пишут заглавными буквами.
        let lower = name.to_lowercase();
        let is_loud = name.len() > 1 && name.chars().all(char::is_uppercase);
        if !is_loud && !name.starts_with(char::is_uppercase) {
            return false;
        }
        match lower.as_str() {
            "state" | "statex" => self.new_step(lower == "state"),
            "if" | "for" | "forall" | "while" => {
                self.new_step(true);
                let (before, after) = match lower.as_str() {
                    "if" => ("if ", " then"),
                    "forall" => ("for all ", " do"),
                    "for" => ("for ", " do"),
                    _ => ("while ", " do"),
                };
                self.key_word(before);
                self.step_text();
                self.key_word(after);
                self.shift(1);
            }
            "elsif" | "elseif" => {
                self.shift(-1);
                self.new_step(true);
                self.key_word("else if ");
                self.step_text();
                self.key_word(" then");
                self.shift(1);
            }
            "else" | "repeat" | "loop" => {
                if lower == "else" {
                    self.shift(-1);
                }
                self.new_step(true);
                self.key_word(&lower);
                self.shift(1);
            }
            "until" => {
                self.shift(-1);
                self.new_step(true);
                self.key_word("until ");
                self.step_text();
            }
            "function" | "procedure" => {
                self.new_step(true);
                self.key_word(&format!("{lower} "));
                self.step_text();
                self.write("(");
                self.step_text();
                self.write(")");
                self.shift(1);
            }
            "endif" | "endfor" | "endwhile" | "endloop" | "endfunction" | "endprocedure" => {
                self.shift(-1);
                self.new_step(true);
                self.key_word(&format!("end {}", &lower[3..]));
            }
            "return" => {
                if is_loud {
                    self.new_step(true);
                }
                self.key_word("return ");
            }
            "require" | "ensure" | "input" | "output" => {
                self.new_step(false);
                let word = match lower.as_str() {
                    "require" => "Require: ",
                    "ensure" => "Ensure: ",
                    "input" => "Input: ",
                    _ => "Output: ",
                };
                self.key_word(word);
            }
            "comment" => {
                self.write("\u{2003}▷ ");
                self.step_text();
            }
            "call" => {
                self.step_text();
                self.write("(");
                self.step_text();
                self.write(")");
            }
            "true" | "false" | "and" | "or" | "not" | "to" | "print" => {
                self.key_word(&format!("{lower} "));
            }
            _ => return false,
        }
        true
    }

    fn shift(&mut self, by: isize) {
        if let Some(steps) = &mut self.scope.steps {
            steps.level = steps.level.saturating_add_signed(by).min(20);
        }
    }

    /// Новая строка алгоритма со своим отступом и номером.
    fn new_step(&mut self, is_counted: bool) {
        self.end_paragraph();
        let Some(steps) = &mut self.scope.steps else {
            return;
        };
        steps.line += usize::from(is_counted);
        let Steps { level, line, every } = *steps;
        let is_shown = is_counted && every > 0 && line.is_multiple_of(every);
        self.scope.start = twips(STEP * (level + usize::from(every > 0)) as f64);
        if every > 0 && is_counted {
            self.scope.first = Some(-twips(STEP));
            let number = if is_shown {
                format!("{line}:\t")
            } else {
                "\t".to_owned()
            };
            self.write(&number);
        } else {
            self.scope.first = Some(0);
        }
    }

    fn step_text(&mut self) {
        let text = self.required();
        self.typeset(text);
    }

    /// Ставит собранный отдельно текст в эту строку.
    fn typeset(&mut self, text: Vec<Token>) {
        for piece in self.inline(text) {
            self.piece(piece);
        }
    }

    fn key_word(&mut self, word: &str) {
        let look = self.scope.look.clone();
        self.scope.look.bold = Some(true);
        self.write(word);
        self.scope.look = look;
    }
}
