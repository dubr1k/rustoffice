//! Сообщение CMS с одной подписью, RFC 5652.

use x509_cert::certificate::CertificateInner;
use x509_cert::der::{Decode, Encode};
use x509_cert::ext::pkix::SubjectKeyIdentifier;

use crate::tlv::{FIRST, INTEGER, OCTETS, OID, SECOND, SEQUENCE, SET, Tlv};

/// Обычные данные, 1.2.840.113549.1.7.1.
pub const DATA: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x07, 0x01];
const SIGNED_DATA: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x07, 0x02];
const CONTENT_TYPE: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x09, 0x03];
const MESSAGE_DIGEST: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x09, 0x04];
const SIGNING_TIME: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x09, 0x05];
const TIMESTAMP: &[u8] = &[
    0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x09, 0x10, 0x02, 0x0E,
];
/// Больше сертификатов в одной подписи не просматривается.
const MAX_CERTIFICATES: usize = 64;

pub type Certificate = CertificateInner;

pub struct Message<'d> {
    pub content_type: &'d [u8],
    /// Данные внутри подписи.
    pub content: Option<&'d [u8]>,
    certificates: Vec<Tlv<'d>>,
    signer: Tlv<'d>,
    pub digest: &'d [u8],
    pub attributes: Option<Tlv<'d>>,
    /// Алгоритм подписи: имя и параметры.
    pub algorithm: Tlv<'d>,
    pub signature: &'d [u8],
    pub has_timestamp: bool,
}

/// Значение атрибута с этим именем. Повторённый атрибут не читается.
fn attribute<'d>(attributes: Option<Tlv<'d>>, name: &[u8]) -> Option<Tlv<'d>> {
    let known = attributes?.parts().filter_map(|one| {
        let mut parts = one.parts();
        let own = parts.pull(OID)?.content == name;
        own.then(|| parts.pull(SET)).flatten()
    });
    let mut known = known.collect::<Vec<_>>().into_iter();
    let (value, None) = (known.next()?, known.next()) else {
        return None;
    };
    value.parts().next()
}

impl<'d> Message<'d> {
    /// Подпись в PDF дополнена нулями, поэтому хвост не читается.
    pub fn read(data: &'d [u8]) -> Option<Self> {
        let outer = Tlv::first(data)?;
        outer.of(SEQUENCE)?;
        let mut outer = outer.parts();
        if outer.pull(OID)?.content != SIGNED_DATA {
            return None;
        }
        let body = Tlv::first(outer.pull(FIRST)?.content)?;
        body.of(SEQUENCE)?;
        let mut parts = body.parts();
        parts.pull(INTEGER)?;
        parts.pull(SET)?;
        let mut inner = parts.pull(SEQUENCE)?.parts();
        let content_type = inner.pull(OID)?.content;
        let content = match inner.pull(FIRST) {
            Some(own) => Some(Tlv::first(own.content)?.of(OCTETS)?),
            None => None,
        };
        let certificates = parts.pull(FIRST).map(|own| own.parts());
        let certificates = certificates.into_iter().flatten().take(MAX_CERTIFICATES);
        let certificates = certificates.filter(|one| one.tag == SEQUENCE).collect();
        let _ = parts.pull(SECOND);
        // PDF допускает ровно одного подписавшего.
        let mut signers = parts.pull(SET)?.parts();
        let (one, None) = (signers.next()?, signers.next()) else {
            return None;
        };
        let mut parts = one.parts();
        parts.pull(INTEGER)?;
        let signer = parts.next()?;
        let digest = parts.pull(SEQUENCE)?.parts().pull(OID)?.content;
        let attributes = parts.pull(FIRST);
        let algorithm = parts.pull(SEQUENCE)?;
        let signature = parts.pull(OCTETS)?.content;
        let has_timestamp = attribute(parts.pull(SECOND), TIMESTAMP).is_some();
        Some(Self {
            content_type,
            content,
            certificates,
            signer,
            digest,
            attributes,
            algorithm,
            signature,
            has_timestamp,
        })
    }

    /// Сертификат, на который ссылается подпись.
    pub fn certificate(&self) -> Option<Certificate> {
        let known = self.certificates.iter();
        let mut known = known.filter_map(|one| Certificate::from_der(one.raw).ok());
        if self.signer.tag == SEQUENCE {
            let mut parts = self.signer.parts();
            let (issuer, serial) = (parts.pull(SEQUENCE)?.raw, parts.pull(INTEGER)?.content);
            return known.find(|one| {
                let own = one.tbs_certificate();
                let name = own.issuer().to_der();
                name.is_ok_and(|name| name == issuer) && own.serial_number().as_bytes() == serial
            });
        }
        known.find(|one| {
            let own = one.tbs_certificate();
            let key = own.get_extension::<SubjectKeyIdentifier>();
            let key = key.ok().flatten();
            key.is_some_and(|(_, key)| key.0.as_bytes() == self.signer.content)
        })
    }

    pub fn digest_attribute(&self) -> Option<&'d [u8]> {
        attribute(self.attributes, MESSAGE_DIGEST)?.of(OCTETS)
    }

    pub fn type_attribute(&self) -> Option<&'d [u8]> {
        attribute(self.attributes, CONTENT_TYPE)?.of(OID)
    }

    pub fn signing_time(&self) -> Option<String> {
        time(attribute(self.attributes, SIGNING_TIME)?)
    }
}

/// Время ASN.1 в записи ISO 8601.
fn time(value: Tlv<'_>) -> Option<String> {
    const UTC: u8 = 0x17;
    const GENERALIZED: u8 = 0x18;
    let text = std::str::from_utf8(value.content).ok()?;
    let digits = text.trim_end_matches('Z').split(['.', ',']).next()?;
    let whole = match value.tag {
        UTC if digits.len() == 12 => {
            let century = if digits < "50" { "20" } else { "19" };
            format!("{century}{digits}")
        }
        GENERALIZED if digits.len() == 14 => digits.to_owned(),
        _ => return None,
    };
    if !text.ends_with('Z') || !whole.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let part = |from: usize, to: usize| &whole[from..to];
    Some(format!(
        "{}-{}-{}T{}:{}:{}Z",
        part(0, 4),
        part(4, 6),
        part(6, 8),
        part(8, 10),
        part(10, 12),
        part(12, 14)
    ))
}

/// Содержимое отметки времени: хеш данных и время службы.
pub struct Stamp<'d> {
    pub digest: &'d [u8],
    pub imprint: &'d [u8],
    pub time: Option<String>,
}

impl<'d> Stamp<'d> {
    pub fn read(content: &'d [u8]) -> Option<Self> {
        let mut parts = Tlv::first(content)?.parts();
        parts.pull(INTEGER)?;
        parts.pull(OID)?;
        let mut imprint = parts.pull(SEQUENCE)?.parts();
        let digest = imprint.pull(SEQUENCE)?.parts().pull(OID)?.content;
        let imprint = imprint.pull(OCTETS)?.content;
        parts.pull(INTEGER)?;
        Some(Self {
            digest,
            imprint,
            time: parts.next().and_then(time),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_is_written_in_one_way() {
        let read = |tag: u8, text: &str| {
            let mut data = vec![tag, text.len() as u8];
            data.extend_from_slice(text.as_bytes());
            Tlv::first(&data).and_then(time)
        };
        let known = Some("2026-12-22T10:30:05Z".to_owned());
        assert_eq!(read(0x17, "261222103005Z"), known);
        assert_eq!(read(0x18, "20261222103005.5Z"), known);
        assert_eq!(read(0x17, "2612221030Z"), None);
        assert_eq!(read(0x18, "20261222103005+0300"), None);
    }
}
