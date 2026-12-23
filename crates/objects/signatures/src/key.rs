//! Подходит ли подпись к ключу из сертификата.

use ro_i18n::Phrase;
use rsa::pkcs8::DecodePublicKey;
use rsa::signature::hazmat::PrehashVerifier;
use rsa::{Pkcs1v15Sign, PublicKey, pss};
use x509_cert::der::Encode;

use crate::Verdict;
use crate::digest::Digest;
use crate::message::{Certificate, Message};
use crate::tlv::OID;

/// 1.2.840.113549.1.1, дальше номер алгоритма.
const RSA: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x01];
const PSS: u8 = 10;
/// 1.2.840.10045.2.1.
const ELLIPTIC: &str = "1.2.840.10045.2.1";
const P256: &str = "1.2.840.10045.3.1.7";
const P384: &str = "1.3.132.0.34";
/// Алгоритмы ГОСТ, 1.2.643.
const GOST: &[u8] = &[0x2A, 0x85, 0x03];

const FOREIGN: Phrase = Phrase::new(
    "алгоритм этой подписи не поддерживается",
    "the algorithm of this signature is not supported",
);
const FOREIGN_GOST: Phrase = Phrase::new(
    "подпись по ГОСТ эта программа не проверяет",
    "this program does not check GOST signatures",
);

fn verdict(is_right: bool) -> Verdict {
    match is_right {
        true => Verdict::Intact,
        false => Verdict::Forged,
    }
}

/// `hash` — хеш, который подписан.
pub fn check(certificate: &Certificate, message: &Message<'_>, hash: &[u8]) -> Verdict {
    let algorithm = message.algorithm.parts().pull(OID).map(|own| own.content);
    let algorithm = algorithm.unwrap_or_default();
    if algorithm.starts_with(GOST) {
        return Verdict::Unknown(FOREIGN_GOST);
    }
    let Some(digest) = Digest::by_oid(message.digest) else {
        return Verdict::Unknown(FOREIGN);
    };
    let key = certificate.tbs_certificate().subject_public_key_info();
    if let Some([number]) = algorithm.strip_prefix(RSA) {
        let der = key.to_der().ok();
        let key = der.and_then(|der| PublicKey::from_public_key_der(&der).ok());
        let Some(key) = key else {
            return Verdict::Unknown(FOREIGN);
        };
        return match *number {
            PSS => verdict(pss(key, digest, hash, message.signature)),
            // Номер может называть и хеш, но он уже известен.
            1 | 5 | 11 | 12 | 13 => verdict(plain(&key, digest, hash, message.signature)),
            _ => Verdict::Unknown(FOREIGN),
        };
    }
    if key.algorithm.oid.to_string() != ELLIPTIC {
        return Verdict::Unknown(FOREIGN);
    }
    let curve = key.algorithm.parameters.as_ref();
    let curve = curve.and_then(|own| {
        own.decode_as::<x509_cert::der::asn1::ObjectIdentifier>()
            .ok()
    });
    let curve = curve.map(|own| own.to_string()).unwrap_or_default();
    let point = key.subject_public_key.raw_bytes();
    macro_rules! curve {
        ($curve:ident) => {{
            let key = $curve::ecdsa::VerifyingKey::from_sec1_bytes(point);
            let signature = $curve::ecdsa::Signature::from_der(message.signature);
            match (key, signature) {
                (Ok(key), Ok(signature)) => verdict(key.verify_prehash(hash, &signature).is_ok()),
                (Ok(_), Err(_)) => Verdict::Forged,
                (Err(_), _) => Verdict::Unknown(FOREIGN),
            }
        }};
    }
    match curve.as_str() {
        P256 => curve!(p256),
        P384 => curve!(p384),
        _ => Verdict::Unknown(FOREIGN),
    }
}

fn plain(key: &PublicKey, digest: Digest, hash: &[u8], signature: &[u8]) -> bool {
    let scheme = match digest {
        Digest::Sha1 => Pkcs1v15Sign::new::<sha1::Sha1>(),
        Digest::Sha256 => Pkcs1v15Sign::new::<sha2::Sha256>(),
        Digest::Sha384 => Pkcs1v15Sign::new::<sha2::Sha384>(),
        Digest::Sha512 => Pkcs1v15Sign::new::<sha2::Sha512>(),
    };
    key.verify(scheme, hash, signature).is_ok()
}

fn pss(key: PublicKey, digest: Digest, hash: &[u8], signature: &[u8]) -> bool {
    let Ok(signature) = pss::Signature::try_from(signature) else {
        return false;
    };
    macro_rules! verify {
        ($hash:ty) => {{
            let key = pss::VerifyingKey::<$hash>::new_with_auto_salt_len(key);
            key.verify_prehash(hash, &signature).is_ok()
        }};
    }
    match digest {
        Digest::Sha1 => verify!(sha1::Sha1),
        Digest::Sha256 => verify!(sha2::Sha256),
        Digest::Sha384 => verify!(sha2::Sha384),
        Digest::Sha512 => verify!(sha2::Sha512),
    }
}
