//! Знаки и слова, у которых в уравнениях своя запись.

/// Буквы с двойными штрихами, рукописные и готические. В Unicode часть из них
/// стоит отдельно от остальных.
pub(super) fn letter(kind: &str, symbol: char) -> char {
    let known = match (kind, symbol) {
        ("mathbb", 'C') => 'ℂ',
        ("mathbb", 'H') => 'ℍ',
        ("mathbb", 'N') => 'ℕ',
        ("mathbb", 'P') => 'ℙ',
        ("mathbb", 'Q') => 'ℚ',
        ("mathbb", 'R') => 'ℝ',
        ("mathbb", 'Z') => 'ℤ',
        ("mathbb", '1') => '𝟙',
        ("mathcal", 'B') => 'ℬ',
        ("mathcal", 'E') => 'ℰ',
        ("mathcal", 'F') => 'ℱ',
        ("mathcal", 'H') => 'ℋ',
        ("mathcal", 'I') => 'ℐ',
        ("mathcal", 'L') => 'ℒ',
        ("mathcal", 'M') => 'ℳ',
        ("mathcal", 'R') => 'ℛ',
        ("mathfrak", 'C') => 'ℭ',
        ("mathfrak", 'H') => 'ℌ',
        ("mathfrak", 'I') => 'ℑ',
        ("mathfrak", 'R') => 'ℜ',
        ("mathfrak", 'Z') => 'ℨ',
        _ => '\0',
    };
    if known != '\0' {
        return known;
    }
    let (upper, lower) = match kind {
        "mathbb" => (0x1D538, 0x1D552),
        "mathfrak" => (0x1D504, 0x1D51E),
        // Строчных рукописных букв в LaTeX нет.
        _ => (0x1D49C, 0),
    };
    let from = match symbol {
        'A'..='Z' => Some((upper, 'A')),
        'a'..='z' if lower > 0 => Some((lower, 'a')),
        _ => None,
    };
    let found = from.and_then(|(base, first)| char::from_u32(base + symbol as u32 - first as u32));
    found.unwrap_or(symbol)
}

/// Знак, перечёркнутый командой `\not`.
pub(super) fn negated(name: &str) -> Option<char> {
    Some(match name {
        "=" => '≠',
        "<" => '≮',
        ">" => '≯',
        "in" => '∉',
        "ni" => '∌',
        "subset" => '⊄',
        "supset" => '⊅',
        "subseteq" => '⊈',
        "supseteq" => '⊉',
        "equiv" => '≢',
        "sim" => '≁',
        "approx" => '≉',
        "cong" => '≇',
        "exists" => '∄',
        "mid" => '∤',
        "parallel" => '∦',
        "le" | "leq" => '≰',
        "ge" | "geq" => '≱',
        "to" | "rightarrow" => '↛',
        "leftarrow" => '↚',
        "Rightarrow" => '⇏',
        "Leftarrow" => '⇍',
        "prec" => '⊀',
        "succ" => '⊁',
        "vdash" => '⊬',
        "models" | "vDash" => '⊭',
        _ => return None,
    })
}

/// Скобка после `\left` и `\right`: только те, что умеют расти.
pub(super) fn delimiter(name: &str) -> &'static str {
    match name {
        "(" => "(",
        ")" => ")",
        "[" | "lbrack" => "[",
        "]" | "rbrack" => "]",
        "{" | "lbrace" => "\\{",
        "}" | "rbrace" => "\\}",
        "<" | "langle" => "\\langle ",
        ">" | "rangle" => "\\rangle ",
        "|" | "vert" | "lvert" | "rvert" | "mid" => "|",
        "\\|" | "Vert" | "lVert" | "rVert" => "\\|",
        "lfloor" => "\\lfloor ",
        "rfloor" => "\\rfloor ",
        "lceil" => "\\lceil ",
        "rceil" => "\\rceil ",
        "/" => "/",
        _ => ".",
    }
}

/// Окружение уравнения, которым передаётся окружение LaTeX.
pub(super) fn environment(name: &str) -> Option<&'static str> {
    Some(match name.trim_end_matches('*') {
        "matrix" | "smallmatrix" | "array" | "subarray" => "matrix",
        "pmatrix" | "psmallmatrix" => "pmatrix",
        "bmatrix" | "bsmallmatrix" => "bmatrix",
        "Bmatrix" => "Bmatrix",
        "vmatrix" => "vmatrix",
        "Vmatrix" => "Vmatrix",
        "cases" | "dcases" | "numcases" => "cases",
        "aligned" | "split" | "align" | "alignedat" | "eqnarray" | "flalign" => "aligned",
        "gathered" | "gather" | "multlined" | "multline" => "gathered",
        _ => return None,
    })
}
