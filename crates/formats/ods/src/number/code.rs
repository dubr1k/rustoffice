//! Разбор кода формата Excel на части.

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Piece {
    Text(String),
    /// Подряд идущие `0`, `#`, `?`, запятые и точка.
    Digits(String),
    Percent,
    /// Порядок числа: `E+00`.
    Exponent(String),
    Slash,
    Currency {
        symbol: String,
        locale: Option<u32>,
    },
    /// Буква и её повторы. Минуты записаны буквой `n`.
    Unit(char, usize),
    /// Время сверх суток: `[h]`.
    Elapsed(char, usize),
    /// Доли секунды.
    Fraction(usize),
    /// AM/PM.
    Half,
    /// Текст ячейки.
    Own,
    General,
}

#[derive(Debug, Clone, Default)]
pub(super) struct Section {
    pub pieces: Vec<Piece>,
    pub color: Option<[u8; 3]>,
    /// Условие вида `>=100`.
    pub condition: Option<String>,
    pub locale: Option<u32>,
}

impl Section {
    pub fn is_date(&self) -> bool {
        let is_own = |piece: &Piece| matches!(piece, Piece::Unit(..) | Piece::Elapsed(..));
        self.pieces.iter().any(is_own)
    }

    pub fn is_text(&self) -> bool {
        self.pieces.contains(&Piece::Own)
    }

    fn text(&mut self, text: &str) {
        if let Some(Piece::Text(last)) = self.pieces.last_mut() {
            last.push_str(text);
        } else if !text.is_empty() {
            self.pieces.push(Piece::Text(text.to_owned()));
        }
    }
}

pub(super) fn sections(code: &str) -> Vec<Section> {
    let symbols: Vec<char> = code.chars().collect();
    let mut output = vec![Section::default()];
    let mut at = 0;
    while at < symbols.len() {
        if symbols[at] == ';' {
            output.push(Section::default());
            at += 1;
            continue;
        }
        if let Some(section) = output.last_mut() {
            at = step(section, &symbols, at);
        }
    }
    for section in &mut output {
        minutes(&mut section.pieces);
    }
    output
}

/// Разбирает часть с этого места и возвращает место следующей.
fn step(section: &mut Section, symbols: &[char], at: usize) -> usize {
    let has = |word: &str| {
        let own = symbols[at..].iter().take(word.len());
        own.collect::<String>().eq_ignore_ascii_case(word)
    };
    let run = |symbol: char| {
        let own = symbols[at..].iter();
        own.take_while(|own| own.eq_ignore_ascii_case(&symbol))
            .count()
    };
    let symbol = symbols[at];
    match symbol {
        '"' => {
            let rest = &symbols[at + 1..];
            let length = rest
                .iter()
                .position(|own| *own == '"')
                .unwrap_or(rest.len());
            section.text(&rest[..length].iter().collect::<String>());
            return at + length + 2;
        }
        '\\' => {
            section.text(&symbols.get(at + 1).map(char::to_string).unwrap_or_default());
            return at + 2;
        }
        // Пробел шириной со знак и повтор знака до края.
        '_' => {
            section.text(" ");
            return at + 2;
        }
        '*' => return at + 2,
        '[' => {
            let rest = &symbols[at + 1..];
            let length = rest
                .iter()
                .position(|own| *own == ']')
                .unwrap_or(rest.len());
            bracket(section, &rest[..length].iter().collect::<String>());
            return at + length + 2;
        }
        _ if has("General") => {
            section.pieces.push(Piece::General);
            return at + 7;
        }
        _ if has("AM/PM") => {
            section.pieces.push(Piece::Half);
            return at + 5;
        }
        _ if has("A/P") => {
            section.pieces.push(Piece::Half);
            return at + 3;
        }
        '@' => section.pieces.push(Piece::Own),
        '%' => section.pieces.push(Piece::Percent),
        '.' if matches!(
            section.pieces.last(),
            Some(Piece::Unit('s', _) | Piece::Elapsed('s', _))
        ) =>
        {
            let zeros = symbols[at + 1..]
                .iter()
                .take_while(|own| **own == '0')
                .count();
            if zeros > 0 {
                section.pieces.push(Piece::Fraction(zeros));
                return at + 1 + zeros;
            }
            section.text(".");
        }
        '0' | '#' | '?' | '.' => {
            let rest = &symbols[at..];
            let is_own = |symbol: &&char| "0#?.,".contains(**symbol);
            let own: String = rest.iter().take_while(is_own).collect();
            let length = own.len();
            section.pieces.push(Piece::Digits(own));
            return at + length;
        }
        '/' if section
            .pieces
            .iter()
            .any(|piece| matches!(piece, Piece::Digits(_))) =>
        {
            section.pieces.push(Piece::Slash);
        }
        'E' | 'e'
            if matches!(section.pieces.last(), Some(Piece::Digits(_)))
                && matches!(symbols.get(at + 1), Some('+' | '-')) =>
        {
            let rest = &symbols[at + 2..];
            let length = rest.iter().take_while(|own| "0#?".contains(**own)).count();
            section
                .pieces
                .push(Piece::Exponent(rest[..length].iter().collect()));
            return at + 2 + length;
        }
        'y' | 'Y' | 'm' | 'M' | 'd' | 'D' | 'h' | 'H' | 's' | 'S' => {
            let count = run(symbol);
            section
                .pieces
                .push(Piece::Unit(symbol.to_ascii_lowercase(), count));
            return at + count;
        }
        // Знак делителя тысяч после текста и коды других календарей.
        _ => section.text(&symbol.to_string()),
    }
    at + 1
}

fn bracket(section: &mut Section, inner: &str) {
    if let Some(own) = inner.strip_prefix('$') {
        let (symbol, locale) = own.split_once('-').unwrap_or((own, ""));
        let locale = u32::from_str_radix(locale, 16).ok();
        match symbol.is_empty() {
            true => section.locale = locale,
            false => section.pieces.push(Piece::Currency {
                symbol: symbol.to_owned(),
                locale,
            }),
        }
        return;
    }
    let mut colors = super::COLORS.iter();
    if let Some((_, color)) = colors.find(|(name, _)| name.eq_ignore_ascii_case(inner)) {
        section.color = Some(*color);
        return;
    }
    if inner.starts_with(['<', '>', '=']) {
        section.condition = Some(inner.to_owned());
        return;
    }
    let lower = inner.to_ascii_lowercase();
    if let Some(unit @ ('h' | 'm' | 's')) = lower.chars().next()
        && lower.chars().all(|own| own == unit)
    {
        section.pieces.push(Piece::Elapsed(unit, lower.len()));
    }
}

/// Буква `m` рядом с часами или секундами значит минуты.
fn minutes(pieces: &mut [Piece]) {
    let unit = |piece: &Piece| match piece {
        Piece::Unit(unit, _) | Piece::Elapsed(unit, _) => Some(*unit),
        _ => None,
    };
    let places: Vec<usize> = (0..pieces.len())
        .filter(|at| unit(&pieces[*at]).is_some())
        .collect();
    for (order, at) in places.iter().enumerate() {
        if unit(&pieces[*at]) != Some('m') {
            continue;
        }
        let near = |order: Option<usize>| unit(&pieces[*places.get(order?)?]);
        let is_minute =
            near(order.checked_sub(1)) == Some('h') || near(Some(order + 1)) == Some('s');
        let is_elapsed = matches!(pieces[*at], Piece::Elapsed(..));
        if let Piece::Unit(unit, _) | Piece::Elapsed(unit, _) = &mut pieces[*at]
            && (is_minute || is_elapsed)
        {
            *unit = 'n';
        }
    }
}
