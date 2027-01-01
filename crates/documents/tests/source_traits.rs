//! Для предупреждения о потерях важны признаки исходного контейнера.
use ro_documents::{OpenDocument, OpenOptions};
use ro_odf::{Bundle, Family};

#[test]
fn odf_source_flags_survive_conversion_without_running_embedded_code() {
    let options = OpenOptions::default();
    for (name, macros, signed) in [
        ("Basic/Standard/Module1.xml", true, false),
        ("Scripts/python/sample.py", true, false),
        ("META-INF/documentsignatures.xml", false, true),
        ("META-INF/macrosignatures.xml", false, true),
        ("Pictures/ordinary.xml", false, false),
    ] {
        let mut bundle = Bundle::default();
        bundle.add(name, "text/xml", b"<placeholder/>".to_vec());
        let bytes = bundle
            .finish(
                Family::Text,
                "<office:body><office:text><text:p>Test</text:p></office:text></office:body>",
                "",
                &Default::default(),
            )
            .unwrap();
        let document = OpenDocument::open_named(bytes, "odt", &options).unwrap();
        assert_eq!(document.source_traits().has_macros, macros, "{name}");
        assert_eq!(document.source_traits().is_signed, signed, "{name}");
        assert!(!document.traits().is_signed);
        assert!(document.macros().is_none());
    }
}

#[test]
fn discarded_vba_and_signature_are_still_visible_on_the_original() {
    let options = OpenOptions::default();
    let (bytes, _) = ro_doc::write(&Default::default(), None, &options.limits).unwrap();
    let mut root = ro_compound::open(&bytes, &options.limits).unwrap();
    root.set_stream("Macros/VBA/dir", vec![0; 4]);
    root.set_stream("\u{5}DigitalSignature", vec![0; 4]);
    let bytes = ro_compound::write(&root, &options.limits).unwrap();
    let document = OpenDocument::open_named(bytes, "doc", &options).unwrap();
    assert!(document.macros().is_none());
    assert!(document.source_traits().has_macros);
    assert!(document.source_traits().is_signed);
}
