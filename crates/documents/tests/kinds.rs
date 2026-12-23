//! Вид определяется по содержимому, новый документ записывается и читается.

use ro_documents::{DocumentError, DocumentKind, Foreign, OpenDocument, OpenOptions};
use ro_i18n::{Language, Localize};

fn options(language: Language) -> OpenOptions {
    let mut options = OpenOptions::default();
    options.environment.language = language;
    options
}

#[test]
fn sheets_keep_the_calculation_platform_on_open() {
    let options = options(Language::Russian);
    let expected = if cfg!(target_os = "macos") {
        ro_calc::TextPlatform::Mac
    } else {
        ro_calc::TextPlatform::Windows
    };
    let blank = OpenDocument::blank(DocumentKind::Sheets, &options).unwrap();
    let bytes = blank.write().unwrap();
    let reopened = OpenDocument::open(bytes, &options).unwrap();
    for doc in [blank, reopened] {
        let OpenDocument::Sheets(sheets) = doc else {
            panic!("ожидалась книга")
        };
        let environment = &sheets.session.model().book.environment;
        assert_eq!(environment.platform, expected);
        assert_eq!(environment.language, Language::Russian);
    }
}

#[test]
fn blank_documents_reopen_with_the_same_kind() {
    for language in Language::ALL {
        let options = options(language);
        for kind in DocumentKind::ALL {
            let Ok(document) = OpenDocument::blank(kind, &options) else {
                assert_eq!(kind, DocumentKind::Pdf);
                continue;
            };
            assert_eq!(document.kind(), kind);
            let bytes = document.write().unwrap();
            let again = OpenDocument::open(bytes.clone(), &options).unwrap();
            assert_eq!(again.kind(), kind);
            assert!(!again.is_dirty());
            // Без правок запись повторяема.
            assert_eq!(again.write().unwrap(), bytes);
        }
    }
}

#[test]
fn foreign_formats_are_named() {
    let open = |bytes: &[u8]| OpenDocument::open(bytes, &OpenOptions::default()).err();
    let old = open(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]);
    assert!(matches!(old, Some(DocumentError::Unsupported(_))));
    assert!(matches!(
        open(b"{\\rtf1 x}"),
        Some(DocumentError::Unsupported(_))
    ));
    assert!(matches!(
        open(b"PK\x03\x04broken"),
        Some(DocumentError::Unreadable { .. })
    ));
    assert!(matches!(
        open(b"\xCF\xF0\xE8"),
        Some(DocumentError::Unreadable { .. })
    ));
    assert!(open(b"# text").is_none());
}

/// Настоящие файлы LibreOffice открываются в своих редакторах.
#[test]
fn files_of_other_families_are_recognized() {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/families");
    let families = [
        ("text.doc", Foreign::Doc),
        ("book.xls", Foreign::Xls),
        ("text.rtf", Foreign::Rtf),
        ("text.odt", Foreign::Odt),
        ("book.ods", Foreign::Ods),
        ("deck.odp", Foreign::Odp),
    ];
    for (name, format) in families {
        let bytes = std::fs::read(format!("{folder}/{name}")).unwrap();
        let (_, extension) = name.split_once('.').unwrap();
        let options = OpenOptions::default();
        let document = OpenDocument::open_named(bytes, extension, &options).unwrap();
        assert_eq!(document.kind(), format.kind(), "{name}");
        assert_eq!(document.origin().unwrap().format, format, "{name}");
    }
}

#[test]
fn the_outer_format_wins_over_a_pdf_preview() {
    // Маленькая страница в начале ZIP сама по себе читается как PDF.
    let bytes = include_bytes!("../../../fixtures/families/preview.zip");
    let start = bytes.windows(5).position(|s| s == b"%PDF-").unwrap();
    let end = bytes.windows(5).position(|s| s == b"%%EOF").unwrap() + 5;
    assert!(start < 1024);
    let options = OpenOptions::default();
    let page = &bytes[start..end];
    let pdf = OpenDocument::open(page, &options).unwrap();
    assert_eq!(pdf.kind(), DocumentKind::Pdf);
    // Объектов в архиве нет, а страница внутри — не снимок документа.
    let error = OpenDocument::open(bytes.as_slice(), &options).err();
    assert!(
        matches!(&error, Some(DocumentError::Unreadable { english, .. })
        if english.contains("Keynote"))
    );
    for (container, family) in [
        ([b"{\\rtf1 ".as_slice(), page, b"}"].concat(), "RTF"),
        (
            [b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1".as_slice(), page].concat(),
            "Office 97",
        ),
    ] {
        let error = OpenDocument::open(container, &options).err();
        let Some(error @ DocumentError::Unsupported(_)) = error else {
            panic!("не распознано семейство {family}: {error:?}");
        };
        for language in Language::ALL {
            assert!(error.localize(language).contains(family), "{family}");
        }
    }

    // У самого PDF перед заголовком всё ещё может быть посторонний текст.
    for prefix in [
        b"private header\n".as_slice(),
        b"PK text\n",
        b"\xef\xbb\xbf",
    ] {
        let prefixed = [prefix, page].concat();
        let doc = OpenDocument::open(prefixed, &options).unwrap();
        assert_eq!(doc.kind(), DocumentKind::Pdf);
        assert!(doc.read_only().is_some());
    }
}

#[test]
fn text_may_describe_binary_signatures_without_becoming_a_binary_document() {
    let options = OpenOptions::default();
    for text in [
        "PK",
        "PK\nДве буквы в начале файла.",
        "PK example\n",
        "# Заголовки\n\nВнутри архива встречается `%PDF-`.",
        "# Пример\r\nСигнатура `%PDF-1.6` в начале файла.",
        "Указатель %PDF-1.4 в середине строки.",
    ] {
        let doc = OpenDocument::open(text.as_bytes(), &options).unwrap();
        assert_eq!(doc.kind(), DocumentKind::Markdown, "{text}");
        assert_eq!(doc.write().unwrap(), text.as_bytes());
    }
    for broken in [
        b"PK\x03\x04broken".as_slice(),
        b"PK\x05\x06incomplete",
        b"PK\x07\x08broken",
        b"PK\0\0damaged",
        b"%PDF-1.6\ninvalid",
        b" \n%PDF-1.6\ninvalid",
        b"prefix\n%PDF-1.6\ninvalid",
        b"prefix\n%PDF-1.6  \r\ninvalid",
    ] {
        assert!(OpenDocument::open(broken, &options).is_err(), "{broken:?}");
    }
}

#[test]
fn fenced_pdf_examples_remain_editable_text() {
    let options = OpenOptions::default();
    for sample in [
        "# Заголовок\n\n~~~\n%PDF-1.6\n1 0 obj\n~~~\n",
        "```pdf\r\n%PDF-1.7\r\n1 0 obj\r\n```\r\nТекст",
        "````\n%PDF-1.5\n```\n````\n",
        "> ```pdf\n> %PDF-1.5\n> ```\n",
        "\u{feff}```pdf\n%PDF-1.6\n```\n",
        "```\n%PDF-1.5\n```\n\n~~~\n%PDF-2.0\n~~~",
    ] {
        let doc = OpenDocument::open(sample.as_bytes(), &options)
            .unwrap_or_else(|e| panic!("{sample:?}: {e:?}"));
        assert_eq!(doc.kind(), DocumentKind::Markdown, "{sample}");
        assert_eq!(doc.write().unwrap(), sample.as_bytes());
    }
    for ambiguous in [
        "~~~\n%PDF-1.6\ninvalid",
        "````\n%PDF-1.6\n```\n",
        "```\n%PDF-1.6\n```\n%PDF-1.7\ninvalid",
    ] {
        assert!(
            OpenDocument::open(ambiguous.as_bytes(), &options).is_err(),
            "{ambiguous}"
        );
    }
}

#[test]
fn the_end_of_the_probe_does_not_close_a_code_block() {
    let start = "```\n%PDF-1.6\n";
    let padding = "x".repeat(1024 - start.len() - 4);
    let sample = format!("{start}{padding}\n```continued");
    assert!(OpenDocument::open(sample.as_bytes(), &OpenOptions::default()).is_err());
    let large = format!("{start}```\n{}", "Пример".repeat(400));
    let doc = OpenDocument::open(large.as_bytes(), &OpenOptions::default()).unwrap();
    assert_eq!(doc.kind(), DocumentKind::Markdown);
    assert_eq!(doc.write().unwrap(), large.as_bytes());
}

#[test]
fn code_extensions_keep_source_and_line_endings() {
    use ro_source::{CodeLanguage, Syntax};
    for (ext, language) in [
        ("PY", CodeLanguage::Python),
        ("rs", CodeLanguage::Rust),
        ("cpp", CodeLanguage::Cpp),
        ("swift", CodeLanguage::Swift),
        ("txt", CodeLanguage::Plain),
    ] {
        let options = OpenOptions::default();
        let data = b"\xef\xbb\xbf# title\r\n\tvalue = 1\r\n".to_vec();
        let mut document = OpenDocument::open_named(data.clone(), ext, &options).unwrap();
        assert_eq!(document.write().unwrap(), data);
        let OpenDocument::Markdown(own) = &mut document else {
            panic!()
        };
        let source = own.session.model();
        assert_eq!(source.syntax(), Syntax::Code(language));
        let at = source.text().find('1').unwrap();
        own.session.commit(source.replace(at..at + 1, "2")).unwrap();
        let bytes = document.write().unwrap();
        assert_eq!(bytes, b"\xef\xbb\xbf# title\r\n\tvalue = 2\r\n");
        let reopened = OpenDocument::open_named(bytes, ext, &options).unwrap();
        let OpenDocument::Markdown(own) = reopened else {
            panic!()
        };
        assert_eq!(own.session.model().syntax(), Syntax::Code(language));
    }
}
