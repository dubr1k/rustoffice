//! Подписи, созданные OpenSSL для строки `signed data`. Ключи после этого
//! удалены.

use ro_signatures::{Scheme, Verdict, check};

const SAMPLES: [(&str, &[u8]); 3] = [
    ("Test Signer", include_bytes!("samples/ec.p7s")),
    ("Test RSA Signer", include_bytes!("samples/rsa.p7s")),
    ("Test RSA Signer", include_bytes!("samples/pss.p7s")),
];

#[test]
fn intact_data_is_confirmed() {
    for (name, cms) in SAMPLES {
        // PDF дополняет подпись нулями.
        let padded = [cms, &[0; 64]].concat();
        let report = check(&padded, &[b"signed ", b"data"], Scheme::Detached);
        assert_eq!(report.verdict, Verdict::Intact, "{name}");
        let signer = report.signer.unwrap();
        assert_eq!(signer.name, name);
        assert!(signer.is_self_signed);
        assert!(report.signed_at.is_some());
    }
}

#[test]
fn changes_are_noticed() {
    for (name, cms) in SAMPLES {
        let report = check(cms, &[b"signed Data"], Scheme::Detached);
        assert_eq!(report.verdict, Verdict::Altered, "{name}");
        let mut broken = cms.to_vec();
        *broken.last_mut().unwrap() ^= 1;
        let report = check(&broken, &[b"signed data"], Scheme::Detached);
        assert_eq!(report.verdict, Verdict::Forged, "{name}");
    }
}

#[test]
fn a_cut_signature_is_unknown() {
    let (_, cms) = SAMPLES[0];
    for length in [0, 1, 20, cms.len() / 2, cms.len() - 1] {
        let report = check(&cms[..length], &[b"signed data"], Scheme::Detached);
        assert!(matches!(report.verdict, Verdict::Unknown(_)), "{length}");
    }
}
