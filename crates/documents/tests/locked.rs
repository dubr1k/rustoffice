//! Документ с паролем открывается по паролю и остаётся защищённым.

use ro_documents::{DocumentError, DocumentKind, OpenDocument, OpenOptions, Password};

#[test]
fn a_password_survives_saving() {
    let mut options = OpenOptions::default();
    for (kind, template) in [
        (DocumentKind::Writer, "dotx"),
        (DocumentKind::Sheets, "xlsx"),
        (DocumentKind::Slides, "pptx"),
    ] {
        let mut document = OpenDocument::blank(kind, &options).unwrap();
        document.set_password(Some(Password::new("ключ")));
        assert!(document.is_dirty());
        // Пакет в памяти остаётся открытым, на диск уходит зашифрованный.
        assert!(document.write().unwrap().starts_with(b"PK"));
        for bytes in [
            document.write_as(template).unwrap(),
            document.write_private().unwrap(),
        ] {
            options.passwords = Vec::new();
            let refused = OpenDocument::open(bytes.clone(), &options).err();
            assert_eq!(refused, Some(DocumentError::Locked { is_tried: false }));
            options.passwords = vec![Password::new("другой")];
            let refused = OpenDocument::open(bytes.clone(), &options).err();
            assert_eq!(refused, Some(DocumentError::Locked { is_tried: true }));
            options.passwords.push(Password::new("ключ"));
            let mut opened = OpenDocument::open(bytes, &options).unwrap();
            assert_eq!(opened.kind(), kind);
            assert!(!opened.is_dirty());
            assert_eq!(opened.password().map(Password::text), Some("ключ"));
            opened.set_password(None);
            assert!(opened.write_as(template).unwrap().starts_with(b"PK"));
        }
    }
}

#[test]
fn notes_have_no_password() {
    let options = OpenOptions::default();
    let mut note = OpenDocument::blank(DocumentKind::Markdown, &options).unwrap();
    note.set_password(Some(Password::new("ключ")));
    assert!(!note.can_lock() && note.password().is_none());
}
