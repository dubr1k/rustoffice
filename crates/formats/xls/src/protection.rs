//! Ограничения на изменение структуры книги и содержимого листа, отдельно от
//! шифрования всего файла. Пароль здесь не устанавливается и не проверяется.

use ro_codecs::bytes::Put;
use ro_sheets::{Algorithm, BookProtection, Lock, Owner, SheetProtection, SheetRight};

use crate::record::Record;
use crate::write::{looks, stream::Stream};
use crate::{XlsError, ids};

/// В FeatHdr один бит на разрешённое действие.
const RIGHTS: [SheetRight; 15] = [
    SheetRight::Objects,
    SheetRight::Scenarios,
    SheetRight::FormatCells,
    SheetRight::FormatColumns,
    SheetRight::FormatRows,
    SheetRight::InsertColumns,
    SheetRight::InsertRows,
    SheetRight::InsertLinks,
    SheetRight::DeleteColumns,
    SheetRight::DeleteRows,
    SheetRight::SelectLocked,
    SheetRight::Sort,
    SheetRight::Filter,
    SheetRight::Pivots,
    SheetRight::SelectUnlocked,
];

pub(crate) const PROTECTION: u16 = 2;

#[derive(Default)]
pub(crate) struct Reader {
    enabled: bool,
    key: u16,
    objects: bool,
    scenarios: bool,
    rights: Option<u32>,
}

impl Reader {
    pub fn record(&mut self, record: &Record) -> Result<bool, XlsError> {
        let mut input = record.input();
        let mut word = || input.u16().ok_or(XlsError::NotXls);
        match record.id {
            ids::PROTECT => self.enabled = word()? != 0,
            ids::PASSWORD => self.key = word()?,
            ids::PROTECT_OBJECTS => self.objects = word()? != 0,
            ids::PROTECT_SCENARIOS => self.scenarios = word()? != 0,
            ids::FEATURE_HEADER => {
                input.skip(12).ok_or(XlsError::NotXls)?;
                if input.u16() != Some(PROTECTION) {
                    return Ok(false);
                }
                input.skip(5).ok_or(XlsError::NotXls)?;
                self.rights = Some(input.u32().ok_or(XlsError::NotXls)?);
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn lock(&self) -> Option<Lock> {
        (self.key != 0).then(|| Lock {
            owner: Owner::Excel,
            algorithm: Algorithm::Short,
            salt: Vec::new(),
            spins: 0,
            hash: self.key.to_be_bytes().to_vec(),
        })
    }

    pub fn book(&self) -> Option<BookProtection> {
        self.enabled.then(|| BookProtection { lock: self.lock() })
    }

    pub fn sheet(&self) -> Option<SheetProtection> {
        if !self.enabled {
            return None;
        }
        // В ранних файлах Excel отдельные записи есть только у рисунков
        // и сценариев. В новых их заменяет полная маска разрешений.
        let mut rights = SheetProtection::usual_rights();
        if let Some(bits) = self.rights {
            rights = RIGHTS
                .into_iter()
                .enumerate()
                .filter_map(|(i, right)| (bits & (1 << i) != 0).then_some(right))
                .collect();
        } else {
            if !self.objects {
                rights.insert(SheetRight::Objects);
            }
            if !self.scenarios {
                rights.insert(SheetRight::Scenarios);
            }
        }
        Some(SheetProtection {
            rights,
            lock: self.lock(),
        })
    }
}

/// В XLS можно только перенести уже существующую короткую запись Excel.
/// Подменять ею более новую защиту или оставлять пустой пароль нельзя.
fn key(lock: Option<&Lock>) -> Result<u16, XlsError> {
    let Some(lock) = lock else {
        return Ok(0);
    };
    if lock.owner == Owner::Excel
        && lock.algorithm == Algorithm::Short
        && let [hi, lo] = lock.hash.as_slice()
        && (*hi != 0 || *lo != 0)
    {
        Ok(u16::from_be_bytes([*hi, *lo]))
    } else {
        Err(XlsError::Protection)
    }
}

pub(crate) fn book(own: Option<&BookProtection>, out: &mut Stream) -> Result<(), XlsError> {
    out.word(ids::PROTECT, u16::from(own.is_some()));
    out.word(ids::PASSWORD, key(own.and_then(|own| own.lock.as_ref()))?);
    Ok(())
}

pub(crate) fn sheet(own: &SheetProtection, out: &mut Stream) -> Result<(), XlsError> {
    out.word(ids::PROTECT, 1);
    out.word(
        ids::PROTECT_OBJECTS,
        u16::from(!own.rights.contains(&SheetRight::Objects)),
    );
    out.word(
        ids::PROTECT_SCENARIOS,
        u16::from(!own.rights.contains(&SheetRight::Scenarios)),
    );
    out.word(ids::PASSWORD, key(own.lock.as_ref())?);
    Ok(())
}

pub(crate) fn rights(own: &SheetProtection, out: &mut Stream) {
    let mut data = looks::future(ids::FEATURE_HEADER);
    data.put_u16(PROTECTION);
    data.put_u8(1);
    data.put_u32(u32::MAX);
    let mut mask = 0;
    for (index, right) in RIGHTS.iter().enumerate() {
        if own.rights.contains(right) {
            mask |= 1 << index;
        }
    }
    data.put_u32(mask);
    out.put(ids::FEATURE_HEADER, &data);
}
