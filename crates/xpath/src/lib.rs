//! Выборка из XML выражением XPath 1.0.
//!
//! Документ и выражение могут прийти из чужого файла, поэтому вложенность,
//! число шагов и размер результата ограничены.

mod evaluate;
mod functions;
mod lex;
mod node;
mod parse;
mod value;

use ro_codecs::Limits;
use ro_codecs::xml::XmlTree;

/// Почему выборка не удалась.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum XPathError {
    /// Это не XML или он слишком велик.
    Xml,
    /// Выражение записано неверно.
    Syntax,
    /// Неизвестная функция, переменная или префикс пространства имён.
    Unknown,
    /// Типы не подходят, например путь продолжен от числа.
    Type,
    /// Вычисление заняло слишком много шагов.
    TooLong,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Selected {
    /// Текст каждого найденного узла в порядке документа.
    Nodes(Vec<String>),
    Text(String),
    Number(f64),
    Bool(bool),
}

pub fn select(xml: &str, expression: &str) -> Result<Selected, XPathError> {
    let tree = XmlTree::parse("xml", xml.as_bytes(), &Limits::default());
    let tree = tree.map_err(|_| XPathError::Xml)?;
    let parsed = parse::parse(expression)?;
    evaluate::run(&tree, &parsed)
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = "<!-- a --><t xmlns:p='urn:p'><s n='1'>x &amp; y</s><s n='2'>7</s>\
                       <s n='3'><![CDATA[<b>]]></s><p:q><s>deep</s></p:q><e/></t>";

    fn nodes(expression: &str) -> Vec<String> {
        match select(XML, expression) {
            Ok(Selected::Nodes(found)) => found,
            other => panic!("{expression}: {other:?}"),
        }
    }

    #[test]
    fn paths_and_predicates_choose_nodes() {
        assert_eq!(nodes("/t/s"), ["x & y", "7", "<b>"]);
        assert_eq!(nodes("//s"), ["x & y", "7", "<b>", "deep"]);
        assert_eq!(nodes("//s/@n"), ["1", "2", "3"]);
        assert_eq!(nodes("//s[2]"), ["7"]);
        assert_eq!(nodes("//s[last()]"), ["<b>", "deep"]);
        assert_eq!(nodes("(//s)[last()]"), ["deep"]);
        assert_eq!(nodes("//s[@n>1 and not(contains(.,'<'))]"), ["7"]);
        assert_eq!(nodes("//p:q/s | /t/s[1]"), ["x & y", "deep"]);
        assert_eq!(nodes("//s[.*1=.]"), ["7"]);
        assert_eq!(nodes("//s[preceding-sibling::*[1][@n='2']]"), ["<b>"]);
        assert_eq!(nodes("//*[local-name()='q']//s/ancestor::*[1]/s"), ["deep"]);
        assert_eq!(nodes("//e"), [""]);
        assert!(nodes("//none").is_empty());
    }

    #[test]
    fn functions_return_plain_values() {
        let is = |expression: &str| select(XML, expression).unwrap();
        assert_eq!(is("count(//s)"), Selected::Number(4.0));
        assert_eq!(is("sum(//s/@n) div 2"), Selected::Number(3.0));
        assert_eq!(
            is("substring('12345', 1.5, 2.6)"),
            Selected::Text("234".into())
        );
        assert_eq!(
            is("translate('bar','abc','AB')"),
            Selected::Text("BAr".into())
        );
        assert_eq!(is("//s = 'deep'"), Selected::Bool(true));
        assert_eq!(is("string(1 div 0)"), Selected::Text("Infinity".into()));
        assert_eq!(is("5 mod -2 * 2"), Selected::Number(2.0));
    }

    #[test]
    fn bad_input_is_an_error() {
        assert_eq!(select("<a>", "//a"), Err(XPathError::Xml));
        for bad in ["", "//", "//s[", "a b", "1 +", "'x"] {
            assert_eq!(select(XML, bad), Err(XPathError::Syntax), "{bad}");
        }
        assert_eq!(select(XML, "//z:s"), Err(XPathError::Unknown));
        assert_eq!(select(XML, "none()"), Err(XPathError::Unknown));
        assert_eq!(select(XML, &"(".repeat(5000)), Err(XPathError::Syntax));
    }
}
