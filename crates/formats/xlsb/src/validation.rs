//! Проверка вводимых данных.

use ro_calc::Range;
use ro_codecs::bytes::{Bytes, Put};
use ro_codecs::xml::{NodeId, XmlTree, escape_text};
use ro_ptg::{Encoded, Kind};
use ro_xlsx::text::decode;

use crate::context::Context;
use crate::ids;
use crate::lost::{Loss, Lost};
use crate::outside::refers;
use crate::record::{Fields, PutFields, bits, put};
use crate::registry::Links;
use crate::rules::origin;
use crate::view::sqref;
use crate::write::cells::put_formula;
use crate::xml::{Element, Tag, word};

/// Расширения Excel 2010 и адреса формул и областей в них.
const X14: &str = "http://schemas.microsoft.com/office/spreadsheetml/2009/9/main";
const XM: &str = "http://schemas.microsoft.com/office/excel/2006/main";

const KINDS: &[&str] = &[
    "none",
    "whole",
    "decimal",
    "list",
    "date",
    "time",
    "textLength",
    "custom",
];
const STYLES: &[&str] = &["stop", "warning", "information"];
const OPERATORS: &[&str] = &[
    "between",
    "notBetween",
    "equal",
    "notEqual",
    "greaterThan",
    "lessThan",
    "greaterThanOrEqual",
    "lessThanOrEqual",
];
const INPUTS: &[&str] = &[
    "noControl",
    "on",
    "off",
    "disabled",
    "hiragana",
    "fullKatakana",
    "halfKatakana",
    "fullAlpha",
    "halfAlpha",
    "fullHangul",
    "halfHangul",
];
const TEXTS: [&str; 4] = ["errorTitle", "error", "promptTitle", "prompt"];

/// Перечень длиннее 255 знаков записан перед самой проверкой.
pub fn read(
    mut input: Bytes,
    list: Option<String>,
    context: &Context,
    output: &mut String,
) -> Option<()> {
    let flags = input.u32()?;
    let areas = input.ranges()?;
    let texts = texts(&mut input)?;
    let origin = origin(&areas);
    let mut formulas = Vec::new();
    for _ in 0..2 {
        let (tokens, extra) = crate::context::parts(&mut input)?;
        if !tokens.is_empty() {
            formulas.push(context.tokens(tokens, extra, origin, false).text());
        }
    }
    if let Some(list) = list {
        formulas.truncate(1);
        match formulas.first_mut() {
            Some(first) => *first = Some(list),
            None => formulas.push(Some(list)),
        }
    }
    write(flags, &areas, &texts, formulas, output)
}

/// Проверка со ссылками на другие листы.
pub fn read_future(mut input: Bytes, context: &Context, output: &mut String) -> Option<()> {
    let header = input.u32()?;
    let mut areas = Vec::new();
    if header & 1 != 0 {
        // Области с собственными признаками перед списком здесь не бывают.
        return None;
    }
    if header & 2 != 0 {
        for _ in 0..input.u32()? {
            input.skip(4)?;
            areas.extend(input.ranges()?);
        }
    }
    let origin = origin(&areas);
    let mut formulas = Vec::new();
    if header & 4 != 0 {
        for _ in 0..input.u32()? {
            input.skip(4)?;
            let (size, more) = (input.u32()?, input.u32()?);
            let tokens = input.take(size as usize)?;
            let extra = input.take(more as usize)?;
            formulas.push(context.tokens(tokens, extra, origin, false).text());
        }
    }
    let flags = input.u32()?;
    let texts = texts(&mut input)?;
    write(flags, &areas, &texts, formulas, output)
}

fn texts(input: &mut Bytes) -> Option<Vec<Option<String>>> {
    TEXTS.iter().map(|_| input.maybe_string()).collect()
}

fn write(
    flags: u32,
    areas: &[Range],
    texts: &[Option<String>],
    formulas: Vec<Option<String>>,
    output: &mut String,
) -> Option<()> {
    if areas.is_empty() {
        return None;
    }
    let formulas: Vec<String> = formulas.into_iter().collect::<Option<_>>()?;
    let on = |bit: u32| flags >> bit & 1 != 0;
    let kind = flags & 0x0F;
    let choice = |words, index: u32| word(words, index).filter(|_| index != 0);
    let has_operator = !matches!(kind, 0 | 3 | 7);
    let mut tag = Tag::new("dataValidation")
        .maybe("type", choice(KINDS, kind))
        .maybe("errorStyle", choice(STYLES, flags >> 4 & 7))
        .maybe("imeMode", choice(INPUTS, flags >> 10 & 0xFF))
        .maybe(
            "operator",
            choice(OPERATORS, flags >> 20 & 0x0F).filter(|_| has_operator),
        )
        .on("allowBlank", on(8))
        .on("showDropDown", on(9))
        .on("showInputMessage", on(18))
        .on("showErrorMessage", on(19));
    for (name, text) in TEXTS.iter().zip(texts) {
        if let Some(text) = text.as_deref().filter(|text| !text.is_empty()) {
            tag = tag.text(name, &text.replace('\n', "_x000a_"));
        }
    }
    let mut content = String::new();
    for (name, formula) in ["formula1", "formula2"].into_iter().zip(&formulas) {
        Tag::new(name).around(&escape_text(formula), &mut content);
    }
    tag.with("sqref", sqref(areas)).around(&content, output);
    Some(())
}

/// Проверка из разметки листа или из расширения.
struct Rule {
    areas: Vec<Range>,
    formulas: Vec<String>,
    flags: u32,
    texts: [Option<String>; 4],
}

fn rule(element: Element, formulas: Vec<String>, areas: &str) -> Rule {
    let choice = |name: &str, words| element.choice(name, words).unwrap_or(0);
    let flag = |name: &str| element.flag(name, false);
    let low = bits(&[flag("allowBlank"), flag("showDropDown")]);
    let high = bits(&[flag("showInputMessage"), flag("showErrorMessage")]);
    Rule {
        areas: areas.split_whitespace().filter_map(Range::parse).collect(),
        formulas,
        flags: choice("type", KINDS)
            | choice("errorStyle", STYLES) << 4
            | low << 8
            | choice("imeMode", INPUTS) << 10
            | high << 18
            | choice("operator", OPERATORS) << 20,
        texts: TEXTS.map(|name| Some(decode(&element.attribute(name)?).into_owned())),
    }
}

fn rules(tree: &XmlTree) -> Vec<Rule> {
    let mut output = Vec::new();
    let sheet = Element::root(tree);
    for list in sheet.all("dataValidations") {
        for element in list.all("dataValidation") {
            let formulas = ["formula1", "formula2"].map(|name| element.child(name));
            let formulas = formulas.into_iter().flatten().map(Element::content);
            let areas = element.attribute("sqref").unwrap_or_default();
            output.push(rule(element, formulas.collect(), &areas));
        }
    }
    for node in tree.descendants_named(tree.root(), X14, "dataValidation") {
        let text = |node: NodeId, name: &str| {
            let child = tree.child(node, XM, name)?;
            Some(tree.text(child))
        };
        let formula = |name: &str| text(tree.child(node, X14, name)?, "f");
        let formulas = ["formula1", "formula2"].map(formula);
        let areas = text(node, "sqref").unwrap_or_default();
        let element = Element { tree, node };
        output.push(rule(
            element,
            formulas.into_iter().flatten().collect(),
            &areas,
        ));
    }
    output
}

/// Готовые записи: обычные проверки и проверки со ссылками на другие листы.
#[derive(Default)]
pub struct Encodings {
    plain: Vec<Vec<u8>>,
    future: Vec<Vec<u8>>,
}

pub fn encode_all(tree: &XmlTree, links: &mut Links, lost: &mut Lost) -> Encodings {
    let mut output = Encodings::default();
    for rule in rules(tree) {
        if rule.areas.is_empty() {
            continue;
        }
        let origin = origin(&rule.areas);
        let is_future = rule.formulas.iter().any(|text| refers(text));
        let is_list = rule.flags & 0x0F == 3;
        let kind = if is_list { Kind::List } else { Kind::Rule };
        let formulas: Option<Vec<Encoded>> = rule
            .formulas
            .iter()
            .filter(|text| !text.trim().is_empty())
            .map(|text| links.encode(text, kind, origin))
            .collect();
        match formulas {
            Some(formulas) if is_future => output.future.push(future_data(&rule, &formulas)),
            Some(formulas) => output.plain.push(data(&rule, &formulas)),
            None => lost.add(Loss::Validation),
        }
    }
    output
}

fn put_texts(rule: &Rule, output: &mut Vec<u8>) {
    for text in &rule.texts {
        output.put_maybe(text.as_deref());
    }
}

fn data(rule: &Rule, formulas: &[Encoded]) -> Vec<u8> {
    let mut output = Vec::new();
    output.put_u32(rule.flags);
    output.put_ranges(&rule.areas);
    put_texts(rule, &mut output);
    let missing = Encoded::default();
    for index in 0..2 {
        put_formula(formulas.get(index).unwrap_or(&missing), &mut output);
    }
    output
}

fn future_data(rule: &Rule, formulas: &[Encoded]) -> Vec<u8> {
    let mut output = Vec::new();
    // Есть области и формулы.
    output.put_u32(0b0110);
    output.put_u32(1);
    output.put_u32(0b0010);
    output.put_ranges(&rule.areas);
    output.put_u32(formulas.len() as u32);
    for formula in formulas {
        output.put_u32(0b0010);
        output.put_u32(formula.tokens.len() as u32);
        output.put_u32(formula.extra.len() as u32);
        output.put(&formula.tokens);
        output.put(&formula.extra);
    }
    let has = |index: usize| u32::from(formulas.len() > index);
    output.put_u32(rule.flags | has(0) << 24 | has(1) << 25);
    put_texts(rule, &mut output);
    output
}

fn totals(count: usize) -> Vec<u8> {
    let mut data = Vec::new();
    data.put_u16(0);
    data.put(&[0; 12]);
    data.put_u32(count as u32);
    data
}

impl Encodings {
    pub fn put_plain(&self, output: &mut Vec<u8>) {
        if self.plain.is_empty() {
            return;
        }
        put(output, ids::BEGIN_VALIDATIONS, &totals(self.plain.len()));
        for rule in &self.plain {
            put(output, ids::VALIDATION, rule);
        }
        put(output, ids::END_VALIDATIONS, &[]);
    }

    pub fn put_future(&self, output: &mut Vec<u8>) {
        if self.future.is_empty() {
            return;
        }
        put(output, ids::FUTURE_BEGIN, &crate::record::EXCEL_2010);
        let mut data = vec![0; 4];
        data.append(&mut totals(self.future.len()));
        put(output, ids::BEGIN_VALIDATIONS_14, &data);
        for rule in &self.future {
            put(output, ids::VALIDATION_14, rule);
        }
        put(output, ids::END_VALIDATIONS_14, &[]);
        put(output, ids::FUTURE_END, &[]);
    }
}

/// Список проверок в разметке листа.
pub fn wrap(content: &str, count: u32) -> String {
    let mut output = String::new();
    if !content.is_empty() {
        Tag::new("dataValidations")
            .with("count", count)
            .around(content, &mut output);
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rule_keeps_its_flags_and_texts() {
        let tree = XmlTree::parse(
            "sheet",
            br#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><dataValidations><dataValidation type="whole" operator="lessThan" allowBlank="1" showErrorMessage="1" error="no" sqref="B2:B9 D4"><formula1>B1</formula1></dataValidation></dataValidations></worksheet>"#,
            &ro_codecs::Limits::default(),
        )
        .unwrap();
        let mut links = Links::default();
        let encoded = encode_all(&tree, &mut links, &mut Lost::default());
        let mut output = String::new();
        read(
            Bytes::new(&encoded.plain[0]),
            None,
            &Context::default(),
            &mut output,
        );
        assert_eq!(
            output,
            "<dataValidation type=\"whole\" operator=\"lessThan\" allowBlank=\"1\" \
             showErrorMessage=\"1\" error=\"no\" sqref=\"B2:B9 D4\">\
             <formula1>B1</formula1></dataValidation>"
        );
    }
}
