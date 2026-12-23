//! Подписи файла: кто подписал и что с тех пор изменилось.

use std::collections::HashSet;

use hayro_interpret::hayro_syntax::object::{
    Array, Dict, MaybeRef, Name, ObjectIdentifier, String as Text,
};
use hayro_interpret::hayro_syntax::xref::XRef;
use ro_pdf::{Coverage, Integrity, Signature};
use ro_signatures::{Report, Scheme, Verdict, check};

use super::{field_text, name_text};
use crate::syntax::ObjectId;

const MAX_LEVELS: usize = 32;
/// Больше подписей в одном файле не проверяется.
const MAX_SIGNATURES: usize = 64;

pub(super) fn read(xref: &XRef, form: &Dict<'_>, data: &[u8]) -> Vec<Signature> {
    let mut reader = Reader {
        xref,
        data,
        seen: HashSet::new(),
        output: Vec::new(),
    };
    if let Some(list) = form.get::<Array<'_>>("Fields") {
        reader.list(&list, "", false, 0);
    }
    reader.output
}

struct Reader<'r> {
    xref: &'r XRef,
    data: &'r [u8],
    seen: HashSet<ObjectId>,
    output: Vec<Signature>,
}

/// Подписанные части файла и сама подпись между ними.
struct Signed<'d> {
    parts: [&'d [u8]; 2],
    cms: Vec<u8>,
    coverage: Coverage,
}

fn name(dict: &Dict<'_>, key: &str) -> Option<String> {
    dict.get::<Name<'_>>(key).map(|name| name_text(&name))
}

fn text(dict: &Dict<'_>, key: &str) -> String {
    let own = dict.get::<Text<'_>>(key);
    let own = own
        .map(|own| field_text(own.as_bytes()))
        .unwrap_or_default();
    own.trim().to_owned()
}

impl Reader<'_> {
    fn list(&mut self, list: &Array<'_>, outer: &str, is_signature: bool, level: usize) {
        for item in list.raw_iter() {
            let MaybeRef::Ref(id) = item else { continue };
            let key = (id.obj_number, id.gen_number);
            if level > MAX_LEVELS || self.output.len() >= MAX_SIGNATURES || !self.seen.insert(key) {
                return;
            }
            let id = ObjectIdentifier::new(id.obj_number, id.gen_number);
            if let Some(field) = self.xref.get::<Dict<'_>>(id) {
                self.field(&field, outer, is_signature, level);
            }
        }
    }

    fn field(&mut self, field: &Dict<'_>, outer: &str, is_signature: bool, level: usize) {
        let kind = name(field, "FT");
        let is_signature = kind.map_or(is_signature, |kind| kind == "Sig");
        let own = text(field, "T");
        let name = match (outer.is_empty(), own.is_empty()) {
            (_, true) => outer.to_owned(),
            (true, false) => own,
            (false, false) => format!("{outer}.{own}"),
        };
        if is_signature && let Some(value) = field.get::<Dict<'_>>("V") {
            self.output.push(self.signature(&value, name));
            return;
        }
        if let Some(kids) = field.get::<Array<'_>>("Kids") {
            self.list(&kids, &name, is_signature, level + 1);
        }
    }

    fn signature(&self, value: &Dict<'_>, field: String) -> Signature {
        let filter = name(value, "SubFilter").unwrap_or_default();
        let is_timestamp = filter == "ETSI.RFC3161";
        let scheme = match filter.as_str() {
            "adbe.pkcs7.sha1" => Scheme::Sha1Inside,
            "ETSI.RFC3161" => Scheme::Timestamp,
            _ => Scheme::Detached,
        };
        let signed = self.signed(value);
        let report = match &signed {
            // Старая запись хранит сертификат отдельно от подписи.
            Some(signed) if filter != "adbe.x509.rsa_sha1" => {
                Some(check(&signed.cms, &signed.parts, scheme))
            }
            _ => None,
        };
        let coverage = signed.map_or(Coverage::Broken, |signed| signed.coverage);
        let Report {
            signer,
            signed_at,
            verdict,
            ..
        } = report.unwrap_or_else(unreadable);
        let signer = signer.unwrap_or_default();
        let date = crate::properties::iso(&text(value, "M"));
        Signature {
            field,
            // Имя из словаря никто не подтверждает, оно лучше пустоты.
            signer: match signer.name.is_empty() {
                true => text(value, "Name"),
                false => signer.name,
            },
            organization: signer.organization,
            issuer: signer.issuer,
            valid_from: signer.valid_from,
            valid_until: signer.valid_until,
            is_self_signed: signer.is_self_signed,
            signed_at: signed_at.unwrap_or(date),
            reason: text(value, "Reason"),
            location: text(value, "Location"),
            is_timestamp,
            integrity: match verdict {
                Verdict::Intact => Integrity::Intact,
                Verdict::Altered => Integrity::Altered,
                Verdict::Forged => Integrity::Forged,
                Verdict::Unknown(reason) => Integrity::Unknown(reason),
            },
            coverage,
        }
    }

    /// Подпись берётся прямо из пропуска между подписанными частями. Иначе в
    /// нём можно было бы спрятать другие данные.
    fn signed(&self, value: &Dict<'_>) -> Option<Signed<'_>> {
        let range = value.get::<Array<'_>>("ByteRange")?;
        let range: Vec<i64> = range.iter::<i64>().collect();
        let place = |at: usize| usize::try_from(*range.get(at)?).ok();
        let (start, first) = (place(0)?, place(1)?);
        let (second, length) = (place(2)?, place(3)?);
        let end = second.checked_add(length)?;
        if range.len() != 4 || start != 0 {
            return None;
        }
        let gap = self.data.get(first..second)?;
        let digits = gap.strip_prefix(b"<")?.strip_suffix(b">")?;
        let tail = self.data.get(end..)?;
        Some(Signed {
            parts: [&self.data[..first], self.data.get(second..end)?],
            cms: decoded(digits)?,
            coverage: match tail.trim_ascii().is_empty() {
                true => Coverage::Whole,
                false => Coverage::Extended,
            },
        })
    }
}

fn unreadable() -> Report {
    // Пустая подпись даёт обычный отказ с причиной.
    check(&[], &[], Scheme::Detached)
}

fn decoded(digits: &[u8]) -> Option<Vec<u8>> {
    let digits = digits.iter().filter(|byte| !byte.is_ascii_whitespace());
    let digits = digits.map(|byte| Some(char::from(*byte).to_digit(16)? as u8));
    let digits: Vec<u8> = digits.collect::<Option<_>>()?;
    let bytes = digits.chunks(2);
    Some(
        bytes
            .map(|pair| pair[0] << 4 | pair.get(1).copied().unwrap_or(0))
            .collect(),
    )
}
