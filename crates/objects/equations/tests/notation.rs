//! Запись, дерево и обратная запись.

use ro_equations::{Equation, EquationError, Node, Row, Style};
use ro_i18n::{Language, Localize};

fn printed(text: &str) -> String {
    Equation::parse(text)
        .unwrap_or_else(|error| panic!("{text}: {error}"))
        .to_string()
}

#[test]
fn canonical_text_is_stable() {
    for text in [
        r"\frac{a_1}{b+c}",
        r"x=\frac{-b±\sqrt{b^2-4ac}}{2a}",
        r"\sum_{i=1}^n{a_i}",
        r"\int_0^1{x^2}dx",
        r"\sum\nolimits_{i}{a}".replace("_{i}", "_i").as_str(),
        r"\int\limits_Ω{f}",
        r"\begin{pmatrix}a & b \\ c & d\end{pmatrix}",
        r"\begin{matrix}1 & 0 \\ 0 & 1\end{matrix}",
        r"\begin{cases}x+y&=1 \\ x-y&=3\end{cases}",
        r"\begin{aligned}a&=b+c \\ &=d\end{aligned}",
        r"\left(\frac{a}{b}\right)^2",
        r"\left\{x\middle|x>0\right\}",
        r"\left\langle a,b\right\rangle ",
        r"\left.f\right|_{x=0}",
        r"\sin{x}+\cos^2{y}+\log_2{z}",
        r"\lim_{x→0}{\frac{\sin{x}}{x}}=1",
        r"\operatorname{rank}{A}",
        r"\vec{a}+\hat{b}+\overline{cd}+\underline{e}",
        r"\sqrt[3]{x}+\sqrt[{a]}]{y}",
        r"{10}^{-3}",
        r"{}_2^4\mathrm{He}",
        r"\mathrm{d}x+\mathbf{F}+\boldsymbol{v}",
        r"S=\text{площадь круга, }м^2",
        r"50\%+\{a\}+\_+\backslash{}+\ +~",
        r"a\quad{}b",
    ] {
        assert_eq!(printed(text), text);
        // Разбор собственной записи возвращает то же дерево.
        let equation = Equation::parse(text).unwrap();
        assert_eq!(Equation::new(equation.row().clone()), Some(equation));
    }
}

#[test]
fn familiar_spellings_are_understood() {
    for (text, expected) in [
        ("$x^{2}$", "x^2"),
        (r"\[ \alpha \le \beta \]", "α≤β"),
        (r"\frac12", r"\frac{1}{2}"),
        (r"x^{10}_i", r"x_i^{10}"),
        (r"\sum_{i=1}^{n} a_i + 1", r"\sum_{i=1}^n{a_i}+1"),
        (r"∑_{k}^{n} k", r"\sum_k^n{k}"),
        (r"\sin(x+(1-y)) z", r"\sin{(x+(1-y))}z"),
        (r"\sin x \cos y", r"\sin{x}\cos{y}"),
        (r"\tg^2 x", r"\tg^2{x}"),
        (r"\max_{x} f", r"\max_x{f}"),
        (
            r"\begin{bmatrix} 1 & 2 \\ 3 \\ \end{bmatrix}",
            r"\begin{bmatrix}1 & 2 \\ 3 & \end{bmatrix}",
        ),
        (r"\left<a\right>", r"\left\langle a\right\rangle "),
        (r"f'(x)", "f'(x)"),
        (r"^2", "{}^2"),
        (r"\mathit{ab}c", "abc"),
        (r"a\,b", r"a\thinspace{}b"),
    ] {
        assert_eq!(printed(text), expected, "{text}");
        assert_eq!(printed(expected), expected);
    }
}

#[test]
fn index_belongs_to_the_last_symbol() {
    let equation = Equation::parse("ab_1").unwrap();
    let [Node::Text { text, style }, Node::Script { base, sub, sup }] = equation.row().nodes()
    else {
        panic!("{equation:?}");
    };
    assert_eq!((text.as_str(), *style), ("a", Style::Italic));
    assert_eq!(*base, Row::text("b", Style::Italic));
    assert_eq!(*sub, Some(Row::text("1", Style::Italic)));
    assert_eq!(*sup, None);
}

#[test]
fn mistakes_are_explained_on_both_languages() {
    let error = |text: &str| Equation::parse(text).unwrap_err();
    assert_eq!(error("  "), EquationError::Empty);
    assert_eq!(error("{}"), EquationError::Empty);
    for text in [
        r"\frac{a}",
        r"\frac{a}{b",
        r"a}",
        r"a_1_2",
        r"a&b",
        r"\left(a",
        r"\left(a\right",
        r"\right)",
        r"\begin{matrix}a",
        r"\begin{matrix}a\end{pmatrix}",
        r"\begin{array}a\end{array}",
        r"\left(a\middle|b\middle/c\right)",
        r"\input{file}",
        r"x$",
        r"\sqrt[3{x}",
        r"\text{\frac}",
        "\u{1}",
        r"\",
    ] {
        let error = error(text);
        let (russian, english) = (
            error.localize(Language::Russian),
            error.localize(Language::English),
        );
        assert!(!russian.is_ascii() && russian != english, "{text}");
        assert!(english.is_ascii() || english.contains('…'), "{english}");
    }
    assert_eq!(
        error(r"α+\input{x}").localize(Language::Russian),
        r"символ 3: команда \input не поддерживается"
    );
}

#[test]
fn hostile_text_is_refused_quickly() {
    let nested = |count: usize| "{".repeat(count) + "x" + &"}".repeat(count);
    assert_eq!(
        Equation::parse(&nested(5_000)).unwrap_err(),
        EquationError::TooDeep
    );
    assert!(Equation::parse(&nested(20)).is_ok());
    let scripts = "x^".repeat(9_000) + "x";
    assert!(Equation::parse(&scripts).is_err());
    let fractions = r"\frac".repeat(3_000);
    assert!(Equation::parse(&fractions).is_err());
    let functions = r"\sin".repeat(4_000) + " x";
    assert!(Equation::parse(&functions).is_err());
    assert_eq!(
        Equation::parse(&"x".repeat(30_000)).unwrap_err(),
        EquationError::TooLong
    );
}

/// Дерево, которое запись не выражает, уравнением не становится.
#[test]
fn inexpressible_tree_is_refused() {
    let symbol = Node::Text {
        text: "∑".into(),
        style: Style::Italic,
    };
    assert_eq!(Equation::new(symbol.into()), None);
    let accent = Node::Accent {
        mark: '\u{33F}',
        body: Row::text("a", Style::Italic),
    };
    assert_eq!(Equation::new(accent.into()), None);
    let control = Row::text("a\u{7}", Style::Words);
    assert_eq!(Equation::new(control), None);
    assert_eq!(Equation::new(Row::default()), None);
}
