//! Состояние подписи в файле, подписанном OpenSSL. Ключ после этого удалён.

use ro_codecs::Limits;
use ro_pdf::{Coverage, Integrity, Signature};
use ro_pdf_format::PdfFile;

const SIGNED: &[u8] = include_bytes!("samples/signed.pdf");

fn signature(bytes: &[u8]) -> Signature {
    let (file, document) = PdfFile::open(bytes, Limits::default()).unwrap();
    assert!(document.is_signed);
    assert_eq!(file.signatures().len(), 1);
    file.signatures()[0].clone()
}

#[test]
fn an_untouched_file_is_confirmed() {
    let known = signature(SIGNED);
    assert_eq!(known.integrity, Integrity::Intact);
    assert_eq!(known.coverage, Coverage::Whole);
    assert_eq!(known.field, "approval");
    assert_eq!(known.signer, "Test Signer");
    assert_eq!(known.reason, "Approved");
    assert!(known.is_sound() && known.is_self_signed);
}

#[test]
fn additions_and_changes_are_told_apart() {
    let extended = [SIGNED, b"% added after signing\n"].concat();
    let known = signature(&extended);
    assert_eq!(known.integrity, Integrity::Intact);
    assert_eq!(known.coverage, Coverage::Extended);
    let mut changed = SIGNED.to_vec();
    let place = changed.windows(10).position(|part| part == b"(Approved)");
    changed[place.unwrap() + 1] = b'a';
    assert_eq!(signature(&changed).integrity, Integrity::Altered);
}
