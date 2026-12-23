//! Приводит формулу к записи, которую понимают уравнения документа.

use super::words;
use crate::NoticeKind;
use crate::engine::Engine;
use crate::token::{Kind, Token, split};

/// То, что стоит внутри формулы, но относится к её строке.
#[derive(Debug, Clone, Default)]
pub(crate) struct RowMarks {
    pub labels: Vec<String>,
    pub tag: Option<String>,
    pub is_silent: bool,
}

/// Запись, которая сейчас собирается.
#[derive(Default)]
struct Output {
    text: String,
    /// Начала открытых групп.
    groups: Vec<usize>,
    /// Сколько скобок добавлено к группе из-за `\over`.
    extra: Vec<usize>,
}

impl Output {
    /// Команда отделяется от буквы, которая стоит за ней.
    fn command(&mut self, name: &str) {
        self.text.push('\\');
        self.text.push_str(name);
        self.text.push(' ');
    }

    fn group(&mut self, inner: &str) {
        self.text.push('{');
        self.text.push_str(inner);
        self.text.push('}');
    }

    /// `{a \over b}`: всё до команды в группе — числитель.
    fn over(&mut self, open: &str, between: &str) {
        let start = self.groups.last().copied().unwrap_or(0);
        self.text.insert_str(start, open);
        self.text.push_str(between);
        match self.extra.last_mut() {
            Some(extra) => *extra += 1,
            None => self.extra.push(1),
        }
    }
}

impl Engine<'_> {
    /// Запись формулы без команд документа и без того, что не печатается.
    pub(crate) fn normal(&mut self, mut tokens: Vec<Token>) -> String {
        if !self.descend() {
            self.depth -= 1;
            return String::new();
        }
        tokens.push(Token::new(Kind::Stop, self.place));
        self.mouth.push(tokens);
        let mut output = Output::default();
        while let Some(token) = self.next() {
            match &token.kind {
                Kind::Stop => break,
                Kind::Open => {
                    output.text.push('{');
                    output.groups.push(output.text.len());
                    output.extra.push(0);
                }
                Kind::Close => {
                    if output.groups.pop().is_some() {
                        let extra = output.extra.pop().unwrap_or(0);
                        output.text.push_str(&"}".repeat(extra + 1));
                    }
                }
                Kind::Char('\'') => output.text.push('′'),
                Kind::Char('\u{A0}') => output.text.push_str("\\ "),
                Kind::Char(symbol) => output.text.push(*symbol),
                Kind::Space | Kind::Par => output.text.push(' '),
                Kind::Cell => output.text.push('&'),
                Kind::Sup => output.text.push('^'),
                Kind::Sub => output.text.push('_'),
                Kind::Hash => output.text.push_str("\\#"),
                Kind::Math | Kind::Parameter(_) | Kind::Leave => {}
                Kind::Command(name) => {
                    if !self.expand(&token) {
                        let name = name.clone();
                        self.math_command(&name, &mut output);
                    }
                }
            }
        }
        // Забытые скобки закрываются, иначе формула пропала бы целиком.
        while output.groups.pop().is_some() {
            let extra = output.extra.pop().unwrap_or(0);
            output.text.push_str(&"}".repeat(extra + 1));
        }
        if let Some(extra) = output.extra.pop() {
            output.text.push_str(&"}".repeat(extra));
        }
        self.depth -= 1;
        output.text
    }

    fn argument(&mut self) -> String {
        let tokens = self.required();
        self.normal(tokens)
    }

    fn math_command(&mut self, name: &str, output: &mut Output) {
        match name {
            "\\" | "cr" | "newline" | "tabularnewline" => {
                self.star();
                self.optional();
                output.text.push_str("\\\\ ");
            }
            "," | ":" | ";" | ">" | " " | "{" | "}" | "|" | "%" | "$" | "&" | "#" | "_" => {
                output.text.push('\\');
                output.text.push_str(name);
            }
            "left" | "right" | "middle" => {
                let sign = self.delimiter();
                // Разные разделители внутри одних скобок не выражаются.
                output.text.push('\\');
                output.text.push_str(name);
                output.text.push_str(sign);
            }
            "label" => {
                let own = self.name();
                self.row.labels.push(own);
            }
            "tag" => {
                let is_bare = self.star();
                let own = self.name();
                self.row.tag = Some(match is_bare {
                    true => own,
                    false => format!("({own})"),
                });
            }
            "nonumber" | "notag" => self.row.is_silent = true,
            "ref" | "eqref" | "pageref" => {
                let own = self.name();
                let number = self.shown_label(&own);
                let number = match name {
                    "eqref" => format!("({number})"),
                    _ => number,
                };
                output.text.push_str(&format!("\\text{{{number}}}"));
            }
            "text" | "textrm" | "textnormal" | "textit" | "textbf" | "textsf" | "texttt"
            | "textup" | "mbox" | "hbox" | "intertext" | "shortintertext" | "emph" | "fbox" => {
                let tokens = self.required();
                self.words(&tokens, output);
            }
            "mathbb" | "mathcal" | "mathscr" | "mathfrak" | "EuScript" => {
                let kind = if name == "EuScript" { "mathcal" } else { name };
                let inner = self.argument();
                let mut is_command = false;
                let inner: String = inner
                    .chars()
                    .map(|symbol| {
                        // Буквы в именах команд остаются собой.
                        is_command = symbol == '\\' || is_command && symbol.is_ascii_alphabetic();
                        match is_command {
                            true => symbol,
                            false => words::letter(kind, symbol),
                        }
                    })
                    .collect();
                output.group(&inner);
            }
            "mathrm" | "mathbf" | "mathit" | "boldsymbol" | "bm" | "pmb" | "mathbold" => {
                let inner = self.argument();
                let name = match name {
                    "pmb" | "mathbold" => "boldsymbol",
                    name => name,
                };
                output.text.push('\\');
                output.text.push_str(name);
                output.group(&inner);
            }
            "mathsf" | "mathtt" | "mathnormal" | "symup" | "mathup" => {
                let inner = self.argument();
                output.text.push_str("\\mathrm");
                output.group(&inner);
            }
            "operatorname" | "operatornamewithlimits" => {
                self.star();
                let own = self.name();
                self.operator(&own, output);
            }
            "bmod" | "mod" => output.text.push_str("\\ \\mathrm{mod}\\ "),
            "pmod" | "pod" => {
                let inner = self.argument();
                let word = if name == "pmod" {
                    "\\mathrm{mod}\\ "
                } else {
                    ""
                };
                output.text.push_str(&format!("\\quad ({word}{inner})"));
            }
            "frac" | "dfrac" | "tfrac" | "cfrac" => {
                self.optional();
                let (top, bottom) = (self.argument(), self.argument());
                output.text.push_str("\\frac");
                output.group(&top);
                output.group(&bottom);
            }
            "sfrac" | "nicefrac" => {
                let (top, bottom) = (self.argument(), self.argument());
                output.text.push_str(&format!("{{{top}}}/{{{bottom}}}"));
            }
            "binom" | "dbinom" | "tbinom" => {
                let (top, bottom) = (self.argument(), self.argument());
                output.text.push_str(&format!(
                    "\\begin{{pmatrix}}{top}\\\\ {bottom}\\end{{pmatrix}}"
                ));
            }
            "over" => output.over("\\frac{", "}{"),
            "atop" | "choose" => {
                self.notice(NoticeKind::Approximate(name.to_owned()));
                output.over("\\frac{", "}{");
            }
            "sqrt" | "root" => {
                let degree = self.optional();
                output.text.push_str("\\sqrt");
                if let Some(degree) = degree {
                    let degree = self.normal(degree);
                    output.text.push_str(&format!("[{degree}]"));
                }
                let inner = self.argument();
                output.group(&inner);
            }
            "overset" | "stackrel" | "underset" => {
                let (mark, base) = (self.argument(), self.argument());
                self.stacked(name == "underset", &mark, &base, output);
            }
            "xrightarrow" | "xleftarrow" | "xRightarrow" | "xleftrightarrow" | "xmapsto" => {
                self.optional();
                let mark = self.argument();
                let arrow = match name {
                    "xleftarrow" => '←',
                    "xRightarrow" => '⇒',
                    "xleftrightarrow" => '↔',
                    "xmapsto" => '↦',
                    _ => '→',
                };
                output.text.push_str(&format!("{arrow}^{{{mark}}}"));
            }
            "overbrace" | "underbrace" | "overbracket" | "underbracket" => {
                self.notice(NoticeKind::Approximate(name.to_owned()));
                let inner = self.argument();
                let bar = if name.starts_with("over") {
                    "overline"
                } else {
                    "underline"
                };
                output.text.push_str(&format!("\\{bar}{{{inner}}}"));
            }
            "overrightarrow" | "overleftarrow" | "overleftrightarrow" => {
                let inner = self.argument();
                output.text.push_str(&format!("\\vec{{{inner}}}"));
            }
            "hat" | "widehat" | "check" | "tilde" | "widetilde" | "acute" | "grave" | "dot"
            | "ddot" | "dddot" | "breve" | "bar" | "vec" | "mathring" | "overline"
            | "underline" => {
                let inner = self.argument();
                output.text.push('\\');
                output.text.push_str(name);
                output.group(&inner);
            }
            "not" => self.negate(output),
            "ce" | "cf" => {
                let text = self.required();
                let text = crate::token::source(&text);
                output.group(&crate::chemistry::formula(&text));
            }
            "substack" => {
                let inner = self.argument();
                let inner = format!("\\begin{{matrix}}{inner}\\end{{matrix}}");
                output.group(&inner);
            }
            "sideset" => {
                self.required();
                self.required();
            }
            "begin" => self.math_environment(output),
            "end" => {
                let own = self.name();
                let own = words::environment(&own).unwrap_or("matrix");
                output.text.push_str(&format!("\\end{{{own}}}"));
            }
            "textcolor" | "colorbox" => {
                self.color();
                let inner = self.argument();
                output.group(&inner);
            }
            "color" => {
                self.color();
            }
            "boxed" | "ensuremath" | "mathbin" | "mathrel" | "mathord" | "mathopen"
            | "mathclose" | "mathpunct" | "mathinner" | "smash" | "mathchoice" | "cancel"
            | "bcancel" => {
                if matches!(name, "boxed" | "cancel" | "bcancel") {
                    self.notice(NoticeKind::Approximate(name.to_owned()));
                }
                let inner = self.argument();
                output.group(&inner);
            }
            "mathop" => {
                let tokens = self.required();
                let own = self.flat(&tokens);
                match !own.is_empty() && own.chars().all(char::is_alphabetic) {
                    true => self.operator(&own, output),
                    false => {
                        let inner = self.normal(tokens);
                        output.group(&inner);
                    }
                }
            }
            "phantom" | "vphantom" | "hphantom" | "vspace" | "cline" | "cmidrule" | "raisetag" => {
                self.required();
            }
            "hspace" | "mspace" => {
                self.star();
                let space = self.required();
                if self.amount(&space) > self.em() * 0.5 {
                    output.command("quad");
                }
            }
            "kern" | "mkern" | "hskip" | "mskip" => {
                self.quantity();
            }
            "qquad" => output.text.push_str("\\quad \\quad "),
            "thinspace" => output.text.push_str("\\,"),
            "limits" | "nolimits" => output.command(name),
            "lvert" | "rvert" | "vert" => output.text.push('|'),
            "lVert" | "rVert" | "Vert" => output.text.push_str("\\|"),
            "big" | "Big" | "bigg" | "Bigg" | "bigl" | "Bigl" | "biggl" | "Biggl" | "bigr"
            | "Bigr" | "biggr" | "Biggr" | "bigm" | "Bigm" | "biggm" | "Biggm" | "displaystyle"
            | "textstyle" | "scriptstyle" | "scriptscriptstyle" | "displaylimits" | "hline"
            | "toprule" | "midrule" | "bottomrule" | "mathstrut" | "strut" | "null" | "nobreak"
            | "allowbreak" | "relax" | "protect" | "!" | "/" | "-" | "@" | "hfill" | "hfil"
            | "rm" | "it" | "bf" | "sf" | "tt" | "cal" | "boldmath" | "noindent" | "par"
            | "centering" | "allowdisplaybreaks" | "normalsize" | "small" | "footnotesize"
            | "bfseries" | "itshape" | "leavevmode" | "vfill" | "quad " | "negthinspace"
            | "nonscript" | "left." | "right." | "(" | ")" | "[" | "]" => {}
            _ => {
                if let Some(text) = self.quantity_text(name) {
                    return output
                        .text
                        .push_str(&format!("\\text{{{}}}", text.replace('%', "\\%")));
                }
                if self.branch_command(name) || self.define_command(name) {
                    return;
                }
                let letter = ro_latex::letter(name);
                let is_text = !letter.is_empty() && !matches!(name, "dots" | "ldots");
                match is_text && name.chars().count() > 1 && letter.chars().count() == 1 {
                    true => output.text.push_str(&format!("\\text{{{letter}}}")),
                    false => output.command(name),
                }
            }
        }
    }

    fn delimiter(&mut self) -> &'static str {
        while let Some(token) = self.next() {
            let name = match &token.kind {
                Kind::Space => continue,
                Kind::Char(symbol) => symbol.to_string(),
                Kind::Command(name) if &**name == "|" => "\\|".to_owned(),
                Kind::Command(name) => name.to_string(),
                _ => {
                    self.mouth.back(token);
                    return ".";
                }
            };
            return words::delimiter(&name);
        }
        "."
    }

    /// Имя функции: в уравнениях оно состоит только из букв.
    fn operator(&mut self, name: &str, output: &mut Output) {
        let name: String = name.chars().filter(|one| one.is_alphabetic()).collect();
        if !name.is_empty() {
            output.text.push_str(&format!("\\operatorname{{{name}}}"));
        }
    }

    /// Слова внутри формулы. Формулы внутри слов остаются формулами.
    fn words(&mut self, tokens: &[Token], output: &mut Output) {
        for (index, part) in split(tokens, |token| token.kind == Kind::Math)
            .into_iter()
            .enumerate()
        {
            if part.is_empty() {
                continue;
            }
            if index % 2 == 1 {
                let inner = self.normal(part);
                output.group(&inner);
                continue;
            }
            let is_blank = |token: Option<&Token>| {
                token.is_some_and(|own| matches!(own.kind, Kind::Space | Kind::Char('\u{A0}')))
            };
            let (before, after) = (is_blank(part.first()), is_blank(part.last()));
            let text = self.flat(&part);
            let mut words = String::new();
            for symbol in text.chars() {
                match symbol {
                    '{' | '}' | '_' | '&' | '%' | '#' | '$' => words.extend(['\\', symbol]),
                    '\\' => words.push_str("\\backslash{}"),
                    '^' => words.push_str("\\textasciicircum{}"),
                    '\n' => words.push(' '),
                    symbol => words.push(symbol),
                }
            }
            let space = |is_there: bool| if is_there { " " } else { "" };
            if !words.is_empty() || before {
                output.text.push_str(&format!(
                    "\\text{{{}{words}{}}}",
                    space(before),
                    space(after && !words.is_empty())
                ));
            }
        }
    }

    /// Знак над другим или под ним. В уравнениях так стоят только пределы.
    fn stacked(&mut self, is_under: bool, mark: &str, base: &str, output: &mut Output) {
        let has_limits = base.contains("\\operatorname") || base.trim() == "\\lim";
        if !(is_under && has_limits) {
            let name = if is_under { "underset" } else { "overset" };
            self.notice(NoticeKind::Approximate(name.to_owned()));
        }
        let sign = if is_under { '_' } else { '^' };
        match is_under && has_limits {
            true => output.text.push_str(&format!("{base}{sign}{{{mark}}}")),
            false => output.text.push_str(&format!("{{{base}}}{sign}{{{mark}}}")),
        }
    }

    fn negate(&mut self, output: &mut Output) {
        let tokens = self.required();
        let name = match tokens.first().map(|own| &own.kind) {
            Some(Kind::Char(symbol)) => symbol.to_string(),
            Some(Kind::Command(name)) => name.to_string(),
            _ => return,
        };
        match words::negated(&name) {
            Some(symbol) => output.text.push(symbol),
            None => {
                let inner = self.normal(tokens);
                output.text.push_str(inner.trim());
                output.text.push('\u{338}');
            }
        }
    }

    fn math_environment(&mut self, output: &mut Output) {
        let own = self.name();
        let known = words::environment(&own);
        if known.is_none() {
            self.notice(NoticeKind::Environment(own.clone()));
        }
        self.optional();
        if matches!(
            own.as_str(),
            "array" | "subarray" | "alignedat" | "numcases"
        ) {
            self.required();
        }
        output
            .text
            .push_str(&format!("\\begin{{{}}}", known.unwrap_or("matrix")));
    }

    /// Номер метки без закладки: в формуле ссылке места нет.
    fn shown_label(&mut self, name: &str) -> String {
        let pieces = self.inline(
            vec![
                Token::command("ref", self.place),
                Token::new(Kind::Open, self.place),
            ]
            .into_iter()
            .chain(crate::token::plain(name, self.place))
            .chain([Token::new(Kind::Close, self.place)])
            .collect(),
        );
        let paragraph = ro_manuscript::Paragraph {
            pieces,
            ..Default::default()
        };
        paragraph.text()
    }
}
