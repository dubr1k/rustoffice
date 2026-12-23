//! Проверка электронной подписи CMS (PKCS #7).
//!
//! Проверяется целостность: подписаны ли именно эти данные и подходит ли к
//! подписи ключ из сертификата. Кто стоит за сертификатом и не отозван ли он,
//! здесь не выясняется: для этого нужны списки доверия и сеть.

mod digest;
mod key;
mod message;
mod signer;
mod tlv;

use ro_i18n::Phrase;

use digest::Digest;
use message::Message;
use tlv::Tlv;

/// Как подпись связана с данными.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scheme {
    /// Данные лежат отдельно от подписи.
    Detached,
    /// Внутри подписи лежит SHA-1 данных.
    Sha1Inside,
    /// Отметка времени RFC 3161.
    Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// Данные не изменились, подпись подходит к сертификату.
    Intact,
    /// Подписаны были другие данные.
    Altered,
    /// Подпись не подходит к сертификату.
    Forged,
    /// Проверить нельзя.
    Unknown(Phrase),
}

/// Сведения из сертификата. Их никто, кроме самого файла, не подтверждает.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Signer {
    pub name: String,
    pub organization: String,
    pub issuer: String,
    /// Срок действия сертификата, `ГГГГ-ММ-ДД`.
    pub valid_from: String,
    pub valid_until: String,
    pub is_self_signed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub signer: Option<Signer>,
    /// Время, которое назвал подписавший или служба отметок времени, UTC в
    /// записи ISO 8601.
    pub signed_at: Option<String>,
    /// К подписи приложена отметка времени. Она не проверяется.
    pub has_timestamp: bool,
    pub verdict: Verdict,
}

const UNREADABLE: Phrase = Phrase::new(
    "запись подписи не разобрана",
    "the signature is not readable",
);
const NO_CERTIFICATE: Phrase = Phrase::new(
    "в файле нет сертификата подписавшего",
    "the file has no certificate of the signer",
);
const FOREIGN_HASH: Phrase = Phrase::new(
    "алгоритм хеша этой подписи не поддерживается",
    "the hash algorithm of this signature is not supported",
);

/// Проверяет подпись частей `data`, взятых подряд.
pub fn check(cms: &[u8], data: &[&[u8]], scheme: Scheme) -> Report {
    let mut report = Report {
        signer: None,
        signed_at: None,
        has_timestamp: false,
        verdict: Verdict::Unknown(UNREADABLE),
    };
    let Some(message) = Message::read(cms) else {
        return report;
    };
    let certificate = message.certificate();
    report.signer = certificate.as_ref().map(signer::describe);
    report.signed_at = message.signing_time();
    report.has_timestamp = message.has_timestamp;
    if scheme == Scheme::Timestamp
        && let Some(stamp) = message.content.and_then(message::Stamp::read)
    {
        report.signed_at = stamp.time;
    }
    report.verdict = verdict(&message, data, scheme);
    if let (Verdict::Intact, None) = (&report.verdict, &certificate) {
        report.verdict = Verdict::Unknown(NO_CERTIFICATE);
    }
    if let (Verdict::Intact, Some(certificate)) = (&report.verdict, &certificate) {
        report.verdict = match signed(&message, data) {
            Some(hash) => key::check(certificate, &message, &hash),
            None => Verdict::Unknown(FOREIGN_HASH),
        };
    }
    report
}

/// Подписаны ли именно эти данные. Саму подпись ключом проверяет `key`.
fn verdict(message: &Message<'_>, data: &[&[u8]], scheme: Scheme) -> Verdict {
    let Some(digest) = Digest::by_oid(message.digest) else {
        return Verdict::Unknown(FOREIGN_HASH);
    };
    let known = match (scheme, message.content) {
        (Scheme::Detached, _) => digest.of(data),
        (Scheme::Sha1Inside, Some(content)) => {
            if content != Digest::Sha1.of(data) {
                return Verdict::Altered;
            }
            digest.of(&[content])
        }
        (Scheme::Timestamp, Some(content)) => {
            let Some(stamp) = message::Stamp::read(content) else {
                return Verdict::Unknown(UNREADABLE);
            };
            let Some(imprint) = Digest::by_oid(stamp.digest) else {
                return Verdict::Unknown(FOREIGN_HASH);
            };
            if stamp.imprint != imprint.of(data) {
                return Verdict::Altered;
            }
            digest.of(&[content])
        }
        (_, None) => return Verdict::Unknown(UNREADABLE),
    };
    match message.attributes {
        // Без атрибутов подписан сам хеш данных, и его сверит ключ.
        None if message.content_type == message::DATA && scheme == Scheme::Detached => {
            Verdict::Intact
        }
        None => Verdict::Unknown(UNREADABLE),
        Some(_) if message.digest_attribute() != Some(known.as_slice()) => Verdict::Altered,
        // Вид данных записан и под подписью. Другой вид — подмена.
        Some(_) if message.type_attribute() != Some(message.content_type) => Verdict::Forged,
        Some(_) => Verdict::Intact,
    }
}

/// Хеш, который подписан ключом.
fn signed(message: &Message<'_>, data: &[&[u8]]) -> Option<Vec<u8>> {
    let digest = Digest::by_oid(message.digest)?;
    match message.attributes {
        Some(attributes) => Some(digest.of(&[&attributes_as_set(attributes)])),
        None => Some(digest.of(data)),
    }
}

/// Атрибуты подписаны как обычное множество, а в файле у них другая метка.
fn attributes_as_set(attributes: Tlv<'_>) -> Vec<u8> {
    let mut output = attributes.raw.to_vec();
    if let Some(tag) = output.first_mut() {
        *tag = tlv::SET;
    }
    output
}
