//! Команды, которые обозначают один знак, и имена функций.

use crate::Placement;

/// Команды, за которыми стоит обычный символ. Для печати символ остаётся
/// собой: `α` читается легче, чем `\alpha`.
const CHARACTERS: &[(&str, char)] = &[
    ("alpha", 'α'),
    ("beta", 'β'),
    ("gamma", 'γ'),
    ("delta", 'δ'),
    ("epsilon", 'ϵ'),
    ("varepsilon", 'ε'),
    ("zeta", 'ζ'),
    ("eta", 'η'),
    ("theta", 'θ'),
    ("vartheta", 'ϑ'),
    ("iota", 'ι'),
    ("kappa", 'κ'),
    ("lambda", 'λ'),
    ("mu", 'μ'),
    ("nu", 'ν'),
    ("xi", 'ξ'),
    ("pi", 'π'),
    ("varpi", 'ϖ'),
    ("rho", 'ρ'),
    ("varrho", 'ϱ'),
    ("sigma", 'σ'),
    ("varsigma", 'ς'),
    ("tau", 'τ'),
    ("upsilon", 'υ'),
    ("phi", 'ϕ'),
    ("varphi", 'φ'),
    ("chi", 'χ'),
    ("psi", 'ψ'),
    ("omega", 'ω'),
    ("Gamma", 'Γ'),
    ("Delta", 'Δ'),
    ("Theta", 'Θ'),
    ("Lambda", 'Λ'),
    ("Xi", 'Ξ'),
    ("Pi", 'Π'),
    ("Sigma", 'Σ'),
    ("Upsilon", 'Υ'),
    ("Phi", 'Φ'),
    ("Psi", 'Ψ'),
    ("Omega", 'Ω'),
    ("cdot", '⋅'),
    ("times", '×'),
    ("div", '÷'),
    ("pm", '±'),
    ("mp", '∓'),
    ("ast", '∗'),
    ("circ", '∘'),
    ("bullet", '∙'),
    ("oplus", '⊕'),
    ("otimes", '⊗'),
    ("le", '≤'),
    ("leq", '≤'),
    ("leqslant", '⩽'),
    ("ge", '≥'),
    ("geq", '≥'),
    ("geqslant", '⩾'),
    ("ne", '≠'),
    ("neq", '≠'),
    ("ll", '≪'),
    ("gg", '≫'),
    ("approx", '≈'),
    ("equiv", '≡'),
    ("sim", '∼'),
    ("simeq", '≃'),
    ("cong", '≅'),
    ("propto", '∝'),
    ("infty", '∞'),
    ("partial", '∂'),
    ("nabla", '∇'),
    ("to", '→'),
    ("rightarrow", '→'),
    ("leftarrow", '←'),
    ("leftrightarrow", '↔'),
    ("Rightarrow", '⇒'),
    ("Leftarrow", '⇐'),
    ("Leftrightarrow", '⇔'),
    ("iff", '⇔'),
    ("mapsto", '↦'),
    ("in", '∈'),
    ("notin", '∉'),
    ("ni", '∋'),
    ("subset", '⊂'),
    ("subseteq", '⊆'),
    ("supset", '⊃'),
    ("supseteq", '⊇'),
    ("cup", '∪'),
    ("cap", '∩'),
    ("setminus", '∖'),
    ("emptyset", '∅'),
    ("varnothing", '∅'),
    ("forall", '∀'),
    ("exists", '∃'),
    ("neg", '¬'),
    ("land", '∧'),
    ("wedge", '∧'),
    ("lor", '∨'),
    ("vee", '∨'),
    ("perp", '⊥'),
    ("parallel", '∥'),
    ("angle", '∠'),
    ("ldots", '…'),
    ("dots", '…'),
    ("cdots", '⋯'),
    ("vdots", '⋮'),
    ("ddots", '⋱'),
    ("prime", '′'),
    ("hbar", 'ℏ'),
    ("ell", 'ℓ'),
    ("Re", 'ℜ'),
    ("Im", 'ℑ'),
    ("langle", '⟨'),
    ("rangle", '⟩'),
    ("lfloor", '⌊'),
    ("rfloor", '⌋'),
    ("lceil", '⌈'),
    ("rceil", '⌉'),
    ("lbrace", '{'),
    ("rbrace", '}'),
    ("vert", '|'),
    ("Vert", '‖'),
    ("star", '⋆'),
    ("dagger", '†'),
    ("ddagger", '‡'),
    ("amalg", '⨿'),
    ("ominus", '⊖'),
    ("oslash", '⊘'),
    ("odot", '⊙'),
    ("uplus", '⊎'),
    ("sqcap", '⊓'),
    ("sqcup", '⊔'),
    ("diamond", '⋄'),
    ("triangleleft", '◁'),
    ("triangleright", '▷'),
    ("wr", '≀'),
    ("bigcirc", '◯'),
    ("centerdot", '⋅'),
    ("cdotp", '·'),
    ("asymp", '≍'),
    ("doteq", '≐'),
    ("models", '⊨'),
    ("prec", '≺'),
    ("succ", '≻'),
    ("preceq", '⪯'),
    ("succeq", '⪰'),
    ("bowtie", '⋈'),
    ("frown", '⌢'),
    ("smile", '⌣'),
    ("mid", '∣'),
    ("nmid", '∤'),
    ("nparallel", '∦'),
    ("vdash", '⊢'),
    ("dashv", '⊣'),
    ("vDash", '⊨'),
    ("Vdash", '⊩'),
    ("nsubseteq", '⊈'),
    ("subsetneq", '⊊'),
    ("supsetneq", '⊋'),
    ("sqsubseteq", '⊑'),
    ("sqsupseteq", '⊒'),
    ("sqsubset", '⊏'),
    ("sqsupset", '⊐'),
    ("lesssim", '≲'),
    ("gtrsim", '≳'),
    ("lessgtr", '≶'),
    ("nless", '≮'),
    ("ngtr", '≯'),
    ("nleq", '≰'),
    ("ngeq", '≱'),
    ("precsim", '≾'),
    ("succsim", '≿'),
    ("preccurlyeq", '≼'),
    ("succcurlyeq", '≽'),
    ("approxeq", '≊'),
    ("thicksim", '∼'),
    ("thickapprox", '≈'),
    ("triangleq", '≜'),
    ("coloneqq", '≔'),
    ("eqqcolon", '≕'),
    ("coloneq", '≔'),
    ("because", '∵'),
    ("therefore", '∴'),
    ("notni", '∌'),
    ("owns", '∋'),
    ("gets", '←'),
    ("longrightarrow", '⟶'),
    ("longleftarrow", '⟵'),
    ("longleftrightarrow", '⟷'),
    ("Longrightarrow", '⟹'),
    ("Longleftarrow", '⟸'),
    ("Longleftrightarrow", '⟺'),
    ("implies", '⟹'),
    ("impliedby", '⟸'),
    ("longmapsto", '⟼'),
    ("uparrow", '↑'),
    ("downarrow", '↓'),
    ("updownarrow", '↕'),
    ("Uparrow", '⇑'),
    ("Downarrow", '⇓'),
    ("Updownarrow", '⇕'),
    ("nearrow", '↗'),
    ("searrow", '↘'),
    ("swarrow", '↙'),
    ("nwarrow", '↖'),
    ("hookrightarrow", '↪'),
    ("hookleftarrow", '↩'),
    ("rightharpoonup", '⇀'),
    ("rightharpoondown", '⇁'),
    ("leftharpoonup", '↼'),
    ("leftharpoondown", '↽'),
    ("rightleftharpoons", '⇌'),
    ("leftrightharpoons", '⇋'),
    ("rightleftarrows", '⇄'),
    ("leadsto", '⇝'),
    ("rightsquigarrow", '⇝'),
    ("twoheadrightarrow", '↠'),
    ("upharpoonright", '↾'),
    ("restriction", '↾'),
    ("nrightarrow", '↛'),
    ("nRightarrow", '⇏'),
    ("curvearrowright", '↷'),
    ("nexists", '∄'),
    ("complement", '∁'),
    ("top", '⊤'),
    ("bot", '⊥'),
    ("aleph", 'ℵ'),
    ("beth", 'ℶ'),
    ("gimel", 'ℷ'),
    ("wp", '℘'),
    ("imath", 'ı'),
    ("jmath", 'ȷ'),
    ("eth", 'ð'),
    ("hslash", 'ℏ'),
    ("surd", '√'),
    ("triangle", '△'),
    ("bigtriangleup", '△'),
    ("bigtriangledown", '▽'),
    ("triangledown", '▽'),
    ("square", '□'),
    ("Box", '□'),
    ("blacksquare", '■'),
    ("lozenge", '◊'),
    ("Diamond", '◇'),
    ("bigstar", '★'),
    ("clubsuit", '♣'),
    ("diamondsuit", '♢'),
    ("heartsuit", '♡'),
    ("spadesuit", '♠'),
    ("flat", '♭'),
    ("natural", '♮'),
    ("sharp", '♯'),
    ("checkmark", '✓'),
    ("measuredangle", '∡'),
    ("sphericalangle", '∢'),
    ("varkappa", 'ϰ'),
    ("digamma", 'ϝ'),
    ("dotsc", '…'),
    ("dotso", '…'),
    ("dotsb", '⋯'),
    ("dotsm", '⋯'),
    ("dotsi", '⋯'),
    ("lt", '<'),
    ("gt", '>'),
    ("colon", ':'),
    ("lbrack", '['),
    ("rbrack", ']'),
    ("vartriangle", '△'),
    ("trianglelefteq", '⊴'),
    ("trianglerighteq", '⊵'),
    ("vartriangleleft", '⊲'),
    ("vartriangleright", '⊳'),
    ("ltimes", '⋉'),
    ("rtimes", '⋊'),
    ("boxplus", '⊞'),
    ("boxtimes", '⊠'),
    ("boxdot", '⊡'),
    ("circledast", '⊛'),
    ("circledcirc", '⊚'),
    ("barwedge", '⊼'),
    ("veebar", '⊻'),
    ("curlywedge", '⋏'),
    ("curlyvee", '⋎'),
    ("intercal", '⊺'),
    ("backsim", '∽'),
    ("between", '≬'),
    ("pitchfork", '⋔'),
    ("backepsilon", '϶'),
    ("mho", '℧'),
    ("dag", '†'),
    ("ddag", '‡'),
    ("S", '§'),
    ("P", '¶'),
    ("copyright", '©'),
    ("pounds", '£'),
    ("degree", '°'),
    ("celsius", '℃'),
];

/// Знаки, которые нельзя напечатать сами по себе: они служебные или невидимы.
const SPECIAL: &[(&str, char)] = &[
    ("backslash", '\\'),
    ("textbackslash", '\\'),
    ("textasciicircum", '^'),
    ("textasciitilde", '~'),
    ("quad", '\u{2003}'),
    ("enspace", '\u{2002}'),
    ("thickspace", '\u{2004}'),
    ("medspace", '\u{205F}'),
    ("thinspace", '\u{2009}'),
];

const OPERATORS: &[(&str, char)] = &[
    ("sum", '∑'),
    ("prod", '∏'),
    ("coprod", '∐'),
    ("bigcup", '⋃'),
    ("bigcap", '⋂'),
    ("bigvee", '⋁'),
    ("bigwedge", '⋀'),
    ("bigoplus", '⨁'),
    ("bigotimes", '⨂'),
    ("bigodot", '⨀'),
    ("int", '∫'),
    ("iint", '∬'),
    ("iiint", '∭'),
    ("oint", '∮'),
    ("oiint", '∯'),
    ("bigsqcup", '⨆'),
    ("biguplus", '⨄'),
    ("iiiint", '⨌'),
];

const ACCENTS: &[(&str, char)] = &[
    ("hat", '\u{302}'),
    ("widehat", '\u{302}'),
    ("check", '\u{30C}'),
    ("tilde", '\u{303}'),
    ("widetilde", '\u{303}'),
    ("acute", '\u{301}'),
    ("grave", '\u{300}'),
    ("dot", '\u{307}'),
    ("ddot", '\u{308}'),
    ("dddot", '\u{20DB}'),
    ("breve", '\u{306}'),
    ("bar", '\u{305}'),
    ("vec", '\u{20D7}'),
    ("mathring", '\u{30A}'),
];

/// Функции, нижний индекс которых стоит под именем.
const LIMITS: &[&str] = &[
    "lim", "max", "min", "sup", "inf", "limsup", "liminf", "argmax", "argmin", "Pr",
];

const FUNCTIONS: &[&str] = &[
    "sin", "cos", "tan", "cot", "sec", "csc", "arcsin", "arccos", "arctan", "sinh", "cosh", "tanh",
    "coth", "ln", "log", "lg", "exp", "det", "dim", "ker", "deg", "arg", "gcd", "hom", "sgn", "tr",
    "rank", "mod",
    // Обозначения, принятые в русских учебниках.
    "tg", "ctg", "arctg", "arcctg", "cosec", "sh", "ch", "th", "cth",
];

fn by_name(table: &[(&str, char)], name: &str) -> Option<char> {
    let found = table.iter().find(|(known, _)| *known == name);
    found.map(|(_, symbol)| *symbol)
}

fn by_symbol(table: &[(&'static str, char)], symbol: char) -> Option<&'static str> {
    let found = table.iter().find(|(_, known)| *known == symbol);
    found.map(|(name, _)| *name)
}

pub(crate) fn character(name: &str) -> Option<char> {
    by_name(CHARACTERS, name).or_else(|| by_name(SPECIAL, name))
}

/// Команда для знака, который нельзя оставить в записи как есть.
pub(crate) fn special(symbol: char) -> Option<&'static str> {
    by_symbol(SPECIAL, symbol)
}

pub(crate) fn operator(name: &str) -> Option<char> {
    by_name(OPERATORS, name)
}

pub(crate) fn operator_name(symbol: char) -> Option<&'static str> {
    by_symbol(OPERATORS, symbol)
}

pub(crate) fn accent(name: &str) -> Option<char> {
    by_name(ACCENTS, name)
}

pub(crate) fn accent_name(symbol: char) -> Option<&'static str> {
    by_symbol(ACCENTS, symbol)
}

pub(crate) fn is_function(name: &str) -> bool {
    is_limit_name(name) || FUNCTIONS.contains(&name)
}

/// Есть ли у функции своя команда в LaTeX. Остальные имена читаются и без неё,
/// но записываются через `operatorname`: иначе другая программа их не соберёт.
pub(crate) fn is_command(name: &str) -> bool {
    is_function(name) && !["argmax", "argmin", "sgn", "tr", "rank", "mod"].contains(&name)
}

/// Стоит ли нижний индекс под именем функции, как у предела.
pub fn is_limit_name(name: &str) -> bool {
    LIMITS.contains(&name)
}

pub fn is_operator(symbol: char) -> bool {
    operator_name(symbol).is_some()
}

/// Где пределы стоят, если запись об этом молчит: у интегралов сбоку.
pub fn usual_placement(symbol: char) -> Placement {
    match symbol {
        '∫' | '∬' | '∭' | '∮' | '∯' | '⨌' => Placement::Side,
        _ => Placement::UnderOver,
    }
}
