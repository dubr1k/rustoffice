//! Формулы Word (OMML).
//!
//! Править можно только формулу, запись которой полностью выражается деревом
//! уравнения. Встретив незнакомый элемент или разное оформление частей, чтение
//! отказывается от неё, и формула остаётся в файле без изменений.

mod read;
mod write;

use std::ops::Range;

use ro_codecs::xml::{NodeId, XmlTree};
use ro_equations::{Equation, Style};
use ro_opc::ns;

use read::Reader;

/// Край, к которому прижат отдельный абзац формул.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Start,
    Center,
    End,
}

/// То, что у всех частей формулы одинаково и чего нет в уравнении.
#[derive(Default, Clone, PartialEq, Eq)]
struct Look<'a> {
    /// Свойства символов для каждого начертания.
    runs: Vec<(Style, &'a str)>,
    /// Свойства знаков дроби, корня и скобок.
    control: Option<&'a str>,
    /// Растёт ли знак суммы вместе с выражением.
    grow: Option<&'a str>,
}

/// Формула вместе с местом, где лежит её содержимое.
struct Known<'a> {
    equation: Equation,
    look: Look<'a>,
    inner: Range<usize>,
    prefix: &'a str,
}

/// `node` — `m:oMath` или `m:oMathPara` с одной формулой.
fn known(tree: &XmlTree, node: NodeId) -> Option<Known<'_>> {
    let formula = match tree.local_name(node) {
        "oMath" => node,
        _ => single(tree, node)?,
    };
    let prefix = tree.prefix(formula);
    if prefix.is_empty() || !tree.attributes(formula).is_empty() {
        return None;
    }
    let mut reader = Reader::new(tree);
    let equation = Equation::new(reader.row(formula)?)?;
    Some(Known {
        equation,
        look: reader.look()?,
        inner: tree.inner(formula)?,
        prefix,
    })
}

/// Единственная формула отдельного абзаца `m:oMathPara`.
fn single(tree: &XmlTree, node: NodeId) -> Option<NodeId> {
    let mut children = tree
        .elements(node)
        .filter(|child| !tree.is(*child, ns::MATH, "oMathParaPr"));
    let formula = children
        .next()
        .filter(|child| tree.is(*child, ns::MATH, "oMath"))?;
    children.next().is_none().then_some(formula)
}

/// Выравнивание отдельного абзаца формул. У формулы внутри текста его нет.
pub fn alignment(tree: &XmlTree, node: NodeId) -> Option<Side> {
    if tree.local_name(node) != "oMathPara" {
        return None;
    }
    let properties = tree.child(node, ns::MATH, "oMathParaPr");
    let wanted = properties.and_then(|properties| tree.child(properties, ns::MATH, "jc"));
    let value = wanted.and_then(|wanted| tree.attribute_ns(wanted, ns::MATH, "val"));
    Some(match value.as_deref() {
        Some("left") => Side::Start,
        Some("right") => Side::End,
        _ => Side::Center,
    })
}

pub fn read(tree: &XmlTree, node: NodeId) -> Option<Equation> {
    known(tree, node).map(|known| known.equation)
}

/// Запись формулы для нового места: с прежними шрифтом и цветом.
pub fn moved(tree: &XmlTree, node: NodeId, equation: &Equation) -> Option<String> {
    let known = known(tree, node)?;
    let mut raw = tree.raw(node).to_owned();
    if known.equation != *equation {
        let start = tree.span(node).start;
        let (range, xml) = write(tree, node, equation)?;
        raw.replace_range(range.start - start..range.end - start, &xml);
    }
    Some(raw)
}

/// Запись новой формулы. `prefix` — под каким именем в документе объявлены
/// формулы, `word` — префикс остальных элементов.
pub fn create(
    prefix: Option<&str>,
    word: &str,
    equation: &Equation,
    block: Option<Side>,
) -> String {
    let known = prefix.filter(|prefix| !prefix.is_empty());
    let prefix = known.unwrap_or("m:");
    // Документ без формул может не объявлять их пространство имён.
    let scope = match known {
        Some(_) => String::new(),
        None => format!(" xmlns:m=\"{}\"", ns::MATH),
    };
    let font = format!(
        "<{word}rPr><{word}rFonts {word}ascii=\"Cambria Math\" {word}hAnsi=\"Cambria Math\"/></{word}rPr>"
    );
    let control = format!("<{prefix}ctrlPr>{font}</{prefix}ctrlPr>");
    let look = Look {
        runs: vec![(Style::Italic, &font)],
        control: Some(&control),
        grow: None,
    };
    let row = write::Writer::new(prefix, &look).row(equation.row());
    let Some(block) = block else {
        return format!("<{prefix}oMath{scope}>{row}</{prefix}oMath>");
    };
    let side = match block {
        Side::Start => "left",
        Side::End => "right",
        Side::Center => "center",
    };
    format!(
        "<{prefix}oMathPara{scope}><{prefix}oMathParaPr><{prefix}jc {prefix}val=\"{side}\"/></{prefix}oMathParaPr><{prefix}oMath>{row}</{prefix}oMath></{prefix}oMathPara>"
    )
}

/// Новое содержимое формулы и место, куда его поставить.
pub fn write(tree: &XmlTree, node: NodeId, equation: &Equation) -> Option<(Range<usize>, String)> {
    let known = known(tree, node)?;
    let xml = write::Writer::new(known.prefix, &known.look).row(equation.row());
    Some((known.inner, xml))
}
