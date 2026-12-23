//! Ограничение правки в настройках DOCX.

use ro_codecs::Limits;
use ro_docx::DocxFile;
use ro_i18n::Language;
use ro_opc::Package;
use ro_writer::{Document, Lock, Owner, ProtectionMode, WriterSession};

fn save(file: &DocxFile, document: &Document) -> (DocxFile, WriterSession, String) {
    let bytes = file.write(document).unwrap();
    let package = Package::open(bytes.clone(), Limits::default()).unwrap();
    let settings = package.part("word/settings.xml").unwrap().to_vec();
    let (file, document) = DocxFile::open(bytes, Limits::default()).unwrap();
    let settings = String::from_utf8(settings).unwrap();
    (file, WriterSession::new(document), settings)
}

#[test]
fn restriction_and_password_survive_saving() {
    let (file, document) = DocxFile::blank(Language::Russian).unwrap();
    let mut session = WriterSession::new(document);
    let lock = Lock::new(Owner::Word, "Пароль", &[9; 16]);
    let mode = ProtectionMode::TrackedChanges;
    let edit = session.model().protect(mode, Some(lock)).unwrap();
    session.commit(edit).unwrap();
    let (file, mut session, settings) = save(&file, session.model());
    assert!(settings.contains("w:edit=\"trackedChanges\""));
    assert!(settings.contains("w:cryptAlgorithmSid=\"14\""));
    let known = session.model().protection.clone().unwrap();
    assert_eq!(known.mode, mode);
    assert!(session.model().unprotect("пароль").is_err());
    let edit = session.model().unprotect("Пароль").unwrap();
    session.commit(edit).unwrap();
    let (_, session, settings) = save(&file, session.model());
    assert!(session.model().protection.is_none());
    assert!(!settings.contains("documentProtection"));
}
