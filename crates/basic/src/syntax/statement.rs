//! Операторы.

use ro_i18n::Phrase;

use super::parser::{Parsed, Parser};
use super::{
    Block, Case, Exit, Expr, Line, Loop, Name, OnError, Printed, Resize, Resume, Statement, Test,
};
use crate::{TokenKind, is_keyword};

impl Parser<'_> {
    /// Операторы до слова, которое закрывает блок. Само слово читает тот, кто
    /// блок открыл.
    pub(super) fn block(&mut self) -> Parsed<Block> {
        let mut block = Block::new();
        loop {
            // `Next j, i` закрыло и этот цикл: конец строки прочитает внешний.
            if self.closed > 0 {
                return Ok(block);
            }
            self.separators();
            if self.kind().is_none() || self.closes() {
                return Ok(block);
            }
            self.line_into(&mut block)?;
        }
    }

    fn closes(&self) -> bool {
        const WORDS: [&str; 7] = ["else", "elseif", "endif", "case", "next", "loop", "wend"];
        if WORDS.iter().any(|word| self.is(word)) {
            return true;
        }
        // Одинокое `End` — оператор, а не конец блока.
        self.is("end") && self.kind_at(self.at + 1) == Some(TokenKind::Word)
    }

    /// Один оператор вместе с меткой перед ним.
    fn line_into(&mut self, block: &mut Block) -> Parsed<()> {
        let number = self.line();
        if let Some(label) = self.label() {
            let statement = Statement::Label(label);
            block.push(Line { number, statement });
            return Ok(());
        }
        if self.take("attribute") {
            self.skip();
            return Ok(());
        }
        let statement = self.nested(Self::statement)?;
        // Внутренний цикл мог закрыться вместе с внешним: `Next j, i`.
        if self.closed == 0 {
            self.finish()?;
        }
        block.push(Line { number, statement });
        Ok(())
    }

    /// Метка в начале строки: имя с двоеточием или номер.
    fn label(&mut self) -> Option<Name> {
        let before = self.at.checked_sub(1).and_then(|at| self.kind_at(at));
        if !matches!(before, None | Some(TokenKind::LineEnd)) {
            return None;
        }
        let word = self.word();
        if self.kind() == Some(TokenKind::Number) && word.bytes().all(|own| own.is_ascii_digit()) {
            self.at += 1;
            self.take_sign(":");
            return Some(word.into());
        }
        let is_name = self.kind() == Some(TokenKind::Word) && !is_keyword(word);
        if !is_name || self.word_at(self.at + 1) != ":" {
            return None;
        }
        self.at += 2;
        Some(word.to_lowercase().into())
    }

    fn target_label(&mut self) -> Parsed<Name> {
        if self.kind() == Some(TokenKind::Number) {
            let word = self.word();
            self.at += 1;
            return Ok(word.into());
        }
        Ok(self.name()?.0)
    }

    fn statement(&mut self) -> Parsed<Statement> {
        if self.kind() != Some(TokenKind::Word) {
            return self.simple();
        }
        let word = self.word().to_ascii_lowercase();
        // Имя члена или переменной может совпасть со словом языка.
        if ["=", ".", ":="].contains(&self.word_at(self.at + 1)) && word != "debug" {
            return self.simple();
        }
        if self.is_blocked(&word) {
            let word = self.title();
            self.skip();
            return Ok(Statement::Blocked(word));
        }
        let start = self.at;
        self.at += 1;
        Ok(match word.as_str() {
            "let" => return self.assignment(),
            "set" => {
                let target = self.target(false)?;
                self.expect_sign("=")?;
                Statement::Set(target, self.expression()?)
            }
            "call" => Statement::Call(self.target(false)?),
            "dim" => Statement::Dim(self.list(Self::variable)?),
            "static" => Statement::Static(self.list(Self::variable)?),
            "const" => Statement::Const(self.list(Self::constant)?),
            "redim" => {
                let keeps = self.take("preserve");
                Statement::ReDim(self.list(|own| own.resize(keeps))?)
            }
            "erase" => Statement::Erase(self.list(|own| own.target(false))?),
            "if" => return self.condition(),
            "select" => return self.select(),
            "for" => return self.cycle(),
            "do" => return self.repeat(),
            "while" => {
                let condition = Some(self.expression()?);
                self.finish()?;
                let body = self.block()?;
                let end = self.line();
                self.expect("wend")?;
                Statement::Do(Loop {
                    condition,
                    is_until: false,
                    is_after: false,
                    is_while: true,
                    body,
                    end,
                })
            }
            "with" => {
                let object = self.expression()?;
                self.finish()?;
                let body = self.block()?;
                self.expect("end")?;
                self.expect("with")?;
                Statement::With(object, body)
            }
            "goto" => Statement::GoTo(self.target_label()?),
            "gosub" => Statement::GoSub(self.target_label()?),
            "return" => Statement::Return,
            "on" => return self.on(),
            "resume" => {
                if self.is_end() || self.is_zero() {
                    self.skip();
                    Statement::Resume(Resume::Same)
                } else if self.take("next") {
                    Statement::Resume(Resume::Next)
                } else {
                    Statement::Resume(Resume::At(self.target_label()?))
                }
            }
            "exit" => Statement::Exit(self.exit()?),
            "end" => Statement::End,
            "stop" => Statement::Stop,
            "error" => Statement::Raise(self.expression()?),
            "raiseevent" => {
                let name = self.name()?.0;
                let arguments = match self.is_sign("(") {
                    true => self.parentheses()?,
                    false => Vec::new(),
                };
                Statement::Event(name, arguments)
            }
            "lset" | "rset" => {
                let target = self.target(false)?;
                self.expect_sign("=")?;
                Statement::Align(target, self.expression()?, word == "rset")
            }
            "debug" if self.is_sign(".") && self.is_at(self.at + 1, "print") => {
                self.at += 2;
                Statement::Print(self.printed()?)
            }
            "debug" if self.is_sign(".") && self.is_at(self.at + 1, "assert") => {
                self.at += 2;
                Statement::Assert(self.expression()?)
            }
            _ => {
                self.at = start;
                return self.simple();
            }
        })
    }

    /// Работа с файлами имеет собственную запись, поэтому узнаётся здесь.
    fn is_blocked(&self, word: &str) -> bool {
        let next = self.at + 1;
        let is_over = matches!(self.kind_at(next), None | Some(TokenKind::LineEnd))
            || self.word_at(next) == ":";
        let has_number = self.word_at(next) == "#";
        match word {
            "print" | "write" | "input" | "get" | "put" | "seek" | "width" | "lock" | "unlock" => {
                has_number
            }
            "line" => self.is_at(next, "input"),
            "close" | "reset" => is_over || has_number,
            // `Open путь For Input As #1` и `Name старое As новое`
            "open" | "name" => !is_over && self.line_has("as"),
            _ => false,
        }
    }

    fn line_has(&self, word: &str) -> bool {
        (self.at..)
            .take_while(|at| !matches!(self.kind_at(*at), None | Some(TokenKind::LineEnd)))
            .any(|at| self.is_at(at, word))
    }

    fn is_zero(&self) -> bool {
        self.kind() == Some(TokenKind::Number) && self.word() == "0"
    }

    /// Присваивание или вызов: по началу строки их не различить.
    fn simple(&mut self) -> Parsed<Statement> {
        let start = self.at;
        // `Имя (x)` с пробелом — вызов с аргументом в скобках, а с равенством
        // после скобок — присваивание элементу.
        if self.target(false).is_ok() && self.is_sign("=") {
            self.at = start;
            return self.assignment();
        }
        self.at = start;
        let target = self.target(true)?;
        if self.is_end() {
            return Ok(Statement::Call(target));
        }
        let arguments = self.arguments()?;
        Ok(Statement::Call(Expr::Call(Box::new(target), arguments)))
    }

    fn assignment(&mut self) -> Parsed<Statement> {
        let target = self.target(false)?;
        self.expect_sign("=")?;
        let value = self.expression()?;
        if let Expr::Call(function, arguments) = &target
            && matches!(&**function, Expr::Name(name) if &**name == "mid" || &**name == "midb")
        {
            let mut own = arguments.iter().map(|own| own.value.clone());
            let (Some(Some(text)), Some(Some(from))) = (own.next(), own.next()) else {
                return self.unexpected();
            };
            return Ok(Statement::Mid(text, from, own.next().flatten(), value));
        }
        Ok(Statement::Let(target, value))
    }

    fn resize(&mut self, keeps: bool) -> Parsed<Resize> {
        // Скобки здесь задают границы, поэтому индексом их читать нельзя.
        let (mut target, mut mark) = match self.is_sign(".") {
            true => (Expr::With, None),
            false => {
                let (name, mark) = self.name()?;
                (Expr::Name(name), mark)
            }
        };
        while self.take_sign(".") {
            let (name, own) = self.name()?;
            target = Expr::Member(Box::new(target), name);
            mark = own;
        }
        let bounds = self.bounds()?;
        if bounds.is_empty() {
            return self.unexpected();
        }
        let kind = self.kind_of(mark)?;
        Ok(Resize {
            target,
            kind,
            bounds,
            keeps,
        })
    }

    fn condition(&mut self) -> Parsed<Statement> {
        let first = self.expression()?;
        self.expect("then")?;
        if self.kind() != Some(TokenKind::LineEnd) {
            let body = self.inline()?;
            let other = match self.take("else") {
                true => Some(self.inline()?),
                false => None,
            };
            return Ok(Statement::If(vec![(first, body)], other));
        }
        let mut branches = vec![(first, self.block()?)];
        let mut other = None;
        loop {
            if self.take("endif") {
                break;
            }
            if self.take("elseif") {
                let condition = self.expression()?;
                self.expect("then")?;
                branches.push((condition, self.block()?));
            } else if other.is_none() && self.take("else") {
                other = Some(self.block()?);
            } else {
                self.expect("end")?;
                self.expect("if")?;
                break;
            }
        }
        Ok(Statement::If(branches, other))
    }

    /// Операторы в той же строке до `Else` или её конца.
    fn inline(&mut self) -> Parsed<Block> {
        let mut block = Block::new();
        // `If x Then 10` — переход к строке 10.
        if self.kind() == Some(TokenKind::Number) {
            let number = self.line();
            let statement = Statement::GoTo(self.target_label()?);
            block.push(Line { number, statement });
        }
        loop {
            while self.take_sign(":") {}
            let is_over = matches!(self.kind(), None | Some(TokenKind::LineEnd));
            if is_over || self.is("else") {
                return Ok(block);
            }
            self.line_into(&mut block)?;
            if self.closed > 0 {
                return self.unexpected();
            }
        }
    }

    fn select(&mut self) -> Parsed<Statement> {
        self.expect("case")?;
        let value = self.expression()?;
        self.finish()?;
        let (mut cases, mut other) = (Vec::new(), None);
        loop {
            self.separators();
            let number = self.line();
            if !self.take("case") {
                self.expect("end")?;
                self.expect("select")?;
                return Ok(Statement::Select(value, cases, other));
            }
            if self.take("else") {
                other = Some(self.block()?);
                continue;
            }
            let tests = self.list(Self::test)?;
            self.finish()?;
            let body = self.block()?;
            cases.push(Case {
                number,
                tests,
                body,
            });
        }
    }

    fn test(&mut self) -> Parsed<Test> {
        let has_is = self.take("is");
        if let Some(kind) = self.comparison() {
            self.at += 1;
            return Ok(Test::Is(kind, self.expression()?));
        }
        if has_is {
            return self.unexpected();
        }
        let first = self.expression()?;
        Ok(match self.take("to") {
            true => Test::Between(first, self.expression()?),
            false => Test::Equal(first),
        })
    }

    fn cycle(&mut self) -> Parsed<Statement> {
        if self.take("each") {
            let variable = self.target(false)?;
            self.expect("in")?;
            let source = self.expression()?;
            self.finish()?;
            let body = self.block()?;
            let end = self.next()?;
            return Ok(Statement::Each(variable, source, body, end));
        }
        let variable = self.target(false)?;
        self.expect_sign("=")?;
        let from = self.expression()?;
        self.expect("to")?;
        let to = self.expression()?;
        let step = match self.take("step") {
            true => Some(self.expression()?),
            false => None,
        };
        self.finish()?;
        let body = self.block()?;
        let end = self.next()?;
        Ok(Statement::For {
            variable,
            from,
            to,
            step,
            body,
            end,
        })
    }

    /// Конец цикла и его строка. `Next j, i` закрывает сразу несколько.
    fn next(&mut self) -> Parsed<usize> {
        let end = self.line();
        if self.closed > 0 {
            self.closed -= 1;
            return Ok(end);
        }
        self.expect("next")?;
        if !self.is_end() {
            let names = self.list(|own| own.target(false))?;
            self.closed = names.len() - 1;
        }
        Ok(end)
    }

    fn repeat(&mut self) -> Parsed<Statement> {
        let before = self.loop_condition()?;
        self.finish()?;
        let body = self.block()?;
        let end = self.line();
        self.expect("loop")?;
        let after = self.loop_condition()?;
        if before.is_some() && after.is_some() {
            return self.fail(Phrase::new(
                "условие стоит и в начале, и в конце цикла",
                "the loop has a condition at both ends",
            ));
        }
        let is_after = after.is_some();
        let (is_until, condition) = before.or(after).unzip();
        Ok(Statement::Do(Loop {
            condition,
            is_until: is_until.unwrap_or(false),
            is_after,
            is_while: false,
            body,
            end,
        }))
    }

    fn loop_condition(&mut self) -> Parsed<Option<(bool, Expr)>> {
        let is_until = self.take("until");
        if !is_until && !self.take("while") {
            return Ok(None);
        }
        Ok(Some((is_until, self.expression()?)))
    }

    fn on(&mut self) -> Parsed<Statement> {
        let _ = self.take("local");
        if self.take("error") {
            if self.take("resume") {
                self.expect("next")?;
                return Ok(Statement::OnError(OnError::Next));
            }
            self.expect("goto")?;
            if self.is_zero() {
                self.at += 1;
                return Ok(Statement::OnError(OnError::Off));
            }
            if self.take_sign("-") {
                self.at += 1;
                return Ok(Statement::OnError(OnError::Forget));
            }
            return Ok(Statement::OnError(OnError::GoTo(self.target_label()?)));
        }
        let value = self.expression()?;
        let returns = self.take("gosub");
        if !returns {
            self.expect("goto")?;
        }
        let labels = self.list(Self::target_label)?;
        Ok(Statement::OnGo(value, labels, returns))
    }

    fn exit(&mut self) -> Parsed<Exit> {
        let exit = match self.word().to_ascii_lowercase().as_str() {
            "sub" | "function" | "property" => Exit::Procedure,
            "for" => Exit::For,
            "do" => Exit::Do,
            _ => return self.unexpected(),
        };
        self.at += 1;
        Ok(exit)
    }

    fn printed(&mut self) -> Parsed<Vec<Printed>> {
        let mut output = Vec::new();
        while !self.is_end() {
            output.push(if self.take_sign(",") {
                Printed::Tab
            } else if self.take_sign(";") {
                Printed::Nothing
            } else {
                Printed::Value(self.expression()?)
            });
        }
        Ok(output)
    }
}
