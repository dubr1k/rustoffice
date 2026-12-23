use ro_codecs::xml::{NodeKind, XmlTree, escape_attribute, escape_text};
use ro_codecs::{CodecError, Limits, Patch};

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

fn parse(text: &str) -> Result<XmlTree, CodecError> {
    XmlTree::parse("test.xml", text.as_bytes(), &Limits::default())
}

#[test]
fn replaces_one_word_and_keeps_every_other_byte() {
    let source = format!(
        "<?xml version=\"1.0\"?>\r\n<w:document  xmlns:w=\"{W}\" xmlns:z='urn:new'><w:p ><w:r><w:t xml:space=\"preserve\">Июнь </w:t></w:r><z:future a = \"1\"><![CDATA[ <не трогать> ]]></z:future></w:p></w:document>\n"
    );
    let tree = parse(&source).unwrap();
    let text = tree.descendants_named(tree.root(), W, "t").next().unwrap();
    assert_eq!(tree.text(text), "Июнь ");
    let mut patch = Patch::new();
    patch.replace(tree.inner(text).unwrap(), "Июль ");
    assert_eq!(
        patch.apply(&source).unwrap(),
        source.replace("Июнь", "Июль")
    );
}

#[test]
fn resolves_redefined_prefixes() {
    let tree = parse(
        r#"<a xmlns="urn:1" xmlns:p="urn:2"><p:b p:k="v" k="n"/><c xmlns:p="urn:3"><p:b/></c><d xmlns=""/></a>"#,
    )
    .unwrap();
    let root = tree.root();
    let outer = tree.child(root, "urn:2", "b").unwrap();
    assert_eq!(tree.attribute_ns(outer, "urn:2", "k").unwrap(), "v");
    assert_eq!(tree.attribute(outer, "k").unwrap(), "n");
    let c = tree.child(root, "urn:1", "c").unwrap();
    assert!(tree.child(c, "urn:3", "b").is_some());
    assert_eq!(tree.prefix_for(c, "urn:3").as_deref(), Some("p:"));
    assert_eq!(tree.prefix_for(c, "urn:2"), None, "префикс перекрыт");
    assert!(tree.child(root, "", "d").is_some());
}

#[test]
fn strict_namespace_matches_transitional() {
    let tree =
        parse(r#"<w:p xmlns:w="http://purl.oclc.org/ooxml/wordprocessingml/main"/>"#).unwrap();
    assert!(tree.is(tree.root(), W, "p"));
    assert!(tree.is_self_closed(tree.root()));
}

#[test]
fn decodes_references_and_line_breaks() {
    let tree =
        parse("<a b='1&amp;2&#x41;\n3'>x &lt;&#1071;&amp;\r\ny<!-- c --><i>z</i></a>").unwrap();
    assert_eq!(tree.text(tree.root()), "x <Я&\nyz");
    assert_eq!(tree.attribute(tree.root(), "b").unwrap(), "1&2A 3");
    let kinds: Vec<_> = tree.children(tree.root()).map(|id| tree.kind(id)).collect();
    assert!(kinds.contains(&NodeKind::Reference) && kinds.contains(&NodeKind::Other));
}

#[test]
fn escaping_round_trips() {
    let value = "a<b>&\"'\r\n\tЯ🙂";
    let source = format!(
        "<a b=\"{}\">{}</a>",
        escape_attribute(value),
        escape_text(value)
    );
    let tree = parse(&source).unwrap();
    assert_eq!(tree.text(tree.root()), value);
    assert_eq!(tree.attribute(tree.root(), "b").unwrap(), value);
}

#[test]
fn rejects_damaged_and_hostile_input() {
    for source in [
        "",
        "<a>",
        "<a></b>",
        "<a/><b/>",
        "<p:a/>",
        "<a b='1' b='2'/>",
        "<a b=1/>",
        "<a>&nope</a>",
    ] {
        assert!(
            matches!(parse(source), Err(CodecError::Malformed { .. })),
            "принят повреждённый ввод {source:?}"
        );
    }
    assert!(matches!(
        parse("<!DOCTYPE a [<!ENTITY x 'y'>]><a>&x;</a>"),
        Err(CodecError::Unsupported { .. })
    ));
    let deep = "<a>".repeat(300) + &"</a>".repeat(300);
    assert!(matches!(parse(&deep), Err(CodecError::Limit { .. })));
    let wide = format!("<a>{}</a>", "<b/>".repeat(50));
    let limits = Limits {
        max_xml_nodes: 20,
        ..Limits::default()
    };
    assert!(matches!(
        XmlTree::parse("x", wide.as_bytes(), &limits),
        Err(CodecError::Limit { .. })
    ));
}

/// Ни одно усечение или искажение входа не должно вызывать панику.
#[test]
fn survives_truncation_and_mutation() {
    let source =
        format!("<w:d xmlns:w=\"{W}\"><w:p w:a='1'>Я&amp;<![CDATA[x]]><!--c--></w:p><?p i?></w:d>");
    let bytes = source.as_bytes();
    for end in 0..bytes.len() {
        let _ = XmlTree::parse("x", &bytes[..end], &Limits::default());
    }
    for at in 0..bytes.len() {
        for replacement in *b"<>&'\"/= \x00\xff" {
            let mut copy = bytes.to_vec();
            copy[at] = replacement;
            if let Ok(tree) = XmlTree::parse("x", &copy, &Limits::default()) {
                for node in tree.descendants(tree.root()) {
                    let _ = (
                        tree.text(node),
                        tree.attributes(node),
                        tree.local_name(node),
                    );
                }
            }
        }
    }
}
