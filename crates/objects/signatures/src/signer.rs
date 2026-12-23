//! Кто записан в сертификате.

use x509_cert::name::Name;
use x509_cert::time::Time;

use crate::Signer;
use crate::message::Certificate;

/// Длиннее имён в списке не показать.
const MAX_LENGTH: usize = 200;

fn short(text: &str) -> String {
    let text = text.chars().filter(|symbol| !symbol.is_control());
    text.take(MAX_LENGTH).collect::<String>().trim().to_owned()
}

/// Обычное имя, а без него — организация или вся запись.
fn title(name: &Name) -> String {
    let known = name.common_name().ok().flatten();
    let known = known.or_else(|| name.organization().ok().flatten());
    match known {
        Some(known) => short(&known.value()),
        None => short(&name.to_string()),
    }
}

fn day(time: &Time) -> String {
    let time = time.to_date_time();
    format!("{:04}-{:02}-{:02}", time.year(), time.month(), time.day())
}

pub fn describe(certificate: &Certificate) -> Signer {
    let own = certificate.tbs_certificate();
    let organization = own.subject().organization().ok().flatten();
    Signer {
        name: title(own.subject()),
        organization: organization
            .map(|name| short(&name.value()))
            .unwrap_or_default(),
        issuer: title(own.issuer()),
        valid_from: day(&own.validity().not_before),
        valid_until: day(&own.validity().not_after),
        is_self_signed: own.subject() == own.issuer(),
    }
}
