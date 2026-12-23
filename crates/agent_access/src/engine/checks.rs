//! Ожидаемые значения.

use ro_commands::{ErrorCode, Expectation};
use ro_documents::OpenDocument;
use ro_i18n::tr;

use super::Scope;
use crate::Failure;
use crate::contract::Checked;

/// Проверяет все ожидания, не останавливаясь на первом несовпадении.
pub(super) fn check(
    document: &OpenDocument,
    expectations: Option<&[String]>,
    scope: Scope,
) -> Result<Vec<Checked>, Failure> {
    let expectations = expectations.unwrap_or_default().iter();
    expectations
        .map(|text| {
            let expectation = Expectation::parse(text)?;
            let actual = expectation.check(document, scope.language)?;
            Ok(Checked {
                ok: actual.is_none(),
                at: expectation.at,
                expected: expectation.value,
                actual,
            })
        })
        .collect()
}

/// Первое несовпадение как причина отказа.
pub(super) fn require(checked: &[Checked]) -> Result<(), Failure> {
    let Some(wrong) = checked.iter().find(|checked| !checked.ok) else {
        return Ok(());
    };
    let (at, expected) = (&wrong.at, &wrong.expected);
    let actual = wrong.actual.as_deref().unwrap_or_default();
    Err(Failure::with(ErrorCode::VerificationFailed, |language| {
        tr!(
            language,
            "в {at} ожидалось «{expected}», получено «{actual}»",
            "{at} was expected to be \"{expected}\" but is \"{actual}\""
        )
    }))
}
