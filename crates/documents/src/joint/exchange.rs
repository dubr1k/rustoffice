//! Обмен правками открытого документа с другими участниками.

use std::panic::{AssertUnwindSafe, catch_unwind};

use ro_i18n::Phrase;
use ro_session::{Action, Batch, Clash, Concurrent, JointError, Lane, Loss, Received, Session};
use serde::Serialize;

use super::parcel::{AnyBatch, AnyRecord, pack};
use super::{BatchParcel, RecordParcel, each};
use crate::OpenDocument;

/// Столько записей помнит ведущий сетевого сеанса: новый участник начинает с
/// исходного документа и проходит их все.
const MAX_RECORDS: usize = 200_000;

/// Что дала чужая правка.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Arrival {
    pub clashes: Vec<Clash>,
    /// Номер спорной записи у ведущего. Группу действий нельзя откатить
    /// целиком ради одного поля, поэтому доступен только одиночный шаг.
    pub replaced_at: Option<u64>,
    /// Документ на экране изменился.
    pub has_changes: bool,
}

impl<O> From<Received<O>> for Arrival {
    fn from(own: Received<O>) -> Self {
        let replaced_at = match (own.record, own.clashes.as_slice()) {
            (Some(record), [clash]) if clash.loss == Loss::Replaced && record.steps.len() == 1 => {
                Some(record.place)
            }
            _ => None,
        };
        Self {
            replaced_at,
            clashes: own.clashes,
            has_changes: own.has_changes,
        }
    }
}

/// Берём обратную операцию, рассчитанную самим ведущим при применении.
/// Во входном пакете участник мог указать произвольное прежнее значение.
fn restore_previous<M: Concurrent>(session: &mut Session<M>, place: u64) -> Option<()> {
    let record = session.records_after(place.checked_sub(1)?)?.first()?;
    let [step] = record.steps.as_slice() else {
        return None;
    };
    if record.place != place || record.author == Lane::HOST {
        return None;
    }
    let mut batch = Batch {
        base: place,
        number: 0,
        actions: vec![Action {
            label: Phrase::new("Разрешение конфликта", "Resolve conflict"),
            steps: vec![step.clone().turned()],
        }],
    };
    // Нельзя затирать более позднюю правку. Независимые действия
    // (например, вставку строк выше) учитывает общий перенос операций.
    session.advance(&mut batch).ok()?;
    if batch.actions[0].steps.is_empty() {
        return None;
    }
    session.adopt(batch).ok()
}

/// Чужая правка недоверенная: её составила другая программа. Сбой на ней не
/// должен закрыть окно с чужими документами.
fn guarded<M: Concurrent, T>(
    session: &mut Session<M>,
    work: impl FnOnce(&mut Session<M>) -> Result<T, JointError>,
) -> Result<T, JointError> {
    let outcome = catch_unwind(AssertUnwindSafe(|| work(session)));
    outcome.unwrap_or(Err(JointError::Crashed))
}

fn packed<O: Serialize>(batch: Option<ro_session::Batch<O>>) -> Option<Vec<u8>> {
    pack(&batch?)
}

impl OpenDocument {
    /// По выбору ведущего возвращает предыдущее значение спорной записи.
    /// Решение входит в общий порядок как одна новая отменяемая правка.
    pub fn restore_replaced(&mut self, place: u64) -> bool {
        if self.read_only().is_some() {
            return false;
        }
        each!(self, session => restore_previous(session, place).is_some())
    }

    /// Становится ведущим сетевого сеанса.
    pub fn lead(&mut self) {
        each!(self, session => {
            session.host();
            session.keep_records(MAX_RECORDS);
        });
    }

    /// Становится участником с этим местом.
    pub fn join(&mut self, lane: Lane, seen: u64) {
        each!(self, session => session.join(lane, seen));
    }

    /// Сколько общих записей уже в документе.
    pub fn seen(&mut self) -> u64 {
        each!(self, session => session.seen())
    }

    pub fn is_joint(&mut self) -> bool {
        each!(self, session => session.is_joint())
    }

    /// Есть ли свои правки, которых ведущий ещё не подтвердил.
    pub fn has_pending(&mut self) -> bool {
        each!(self, session => session.has_pending())
    }

    /// Свои новые правки для ведущего.
    pub fn next_batch(&mut self) -> Option<Vec<u8>> {
        each!(self, session => packed(session.next_batch()))
    }

    /// Правка, которую отправили до обрыва связи, а подтверждения не было.
    pub fn sent_batch(&mut self) -> Option<Vec<u8>> {
        each!(self, session => packed(session.sent_batch()))
    }

    /// Не больше `limit` записей после первых `seen`. `None` — часть из них
    /// уже забыта.
    pub fn records_after(&mut self, seen: u64, limit: usize) -> Option<Vec<Vec<u8>>> {
        each!(self, session => {
            let records = session.records_after(seen)?.iter().take(limit);
            records.map(|own| pack(&**own)).collect()
        })
    }

    /// Ведущий принимает правку участника. После [`JointError::Crashed`]
    /// документ нужно восстановить из целой копии: [`OpenDocument::recover`].
    pub fn accept(&mut self, author: Lane, mut parcel: BatchParcel) -> Result<Arrival, JointError> {
        parcel.drop_code();
        macro_rules! take {
            ($opened:expr, $batch:expr) => {
                guarded(&mut $opened.session, |own| own.accept(author, $batch)).map(Arrival::from)
            };
        }
        match (self, parcel.0) {
            (Self::Writer(own), AnyBatch::Writer(batch)) => take!(own, batch),
            (Self::Sheets(own), AnyBatch::Sheets(batch)) => take!(own, batch),
            (Self::Slides(own), AnyBatch::Slides(batch)) => take!(own, batch),
            (Self::Markdown(own) | Self::Latex(own), AnyBatch::Source(batch)) => {
                take!(own, batch)
            }
            (Self::Pdf(own), AnyBatch::Pdf(batch)) => take!(own, batch),
            _ => Err(JointError::Alone),
        }
    }

    /// Участник получает запись общего порядка. После [`JointError::Crashed`]
    /// и [`JointError::Diverged`] документу нужна целая копия:
    /// [`OpenDocument::restore`].
    pub fn receive(&mut self, parcel: &RecordParcel) -> Result<Arrival, JointError> {
        macro_rules! take {
            ($opened:expr, $record:expr) => {
                guarded(&mut $opened.session, |own| own.receive($record)).map(Arrival::from)
            };
        }
        match (self, &parcel.0) {
            (Self::Writer(own), AnyRecord::Writer(record)) => take!(own, record),
            (Self::Sheets(own), AnyRecord::Sheets(record)) => take!(own, record),
            (Self::Slides(own), AnyRecord::Slides(record)) => take!(own, record),
            (Self::Markdown(own) | Self::Latex(own), AnyRecord::Source(record)) => {
                take!(own, record)
            }
            (Self::Pdf(own), AnyRecord::Pdf(record)) => take!(own, record),
            _ => Err(JointError::Alone),
        }
    }

    /// Ставит на место документа его целую копию.
    pub fn restore(&mut self, spare: Self) {
        match (self, spare) {
            (Self::Writer(own), Self::Writer(spare)) => own.session.restore(spare.session),
            (Self::Sheets(own), Self::Sheets(spare)) => own.session.restore(spare.session),
            (Self::Slides(own), Self::Slides(spare)) => own.session.restore(spare.session),
            (
                Self::Markdown(own) | Self::Latex(own),
                Self::Markdown(spare) | Self::Latex(spare),
            ) => own.session.restore(spare.session),
            (Self::Pdf(own), Self::Pdf(spare)) => own.session.restore(spare.session),
            _ => {}
        }
    }

    /// Ведущий собирает документ заново из целой копии и общих записей.
    pub fn recover(&mut self, spare: Self) -> Result<(), JointError> {
        macro_rules! take {
            ($opened:expr, $spare:expr) => {
                guarded(&mut $opened.session, |own| own.recover($spare.session))
            };
        }
        match (self, spare) {
            (Self::Writer(own), Self::Writer(spare)) => take!(own, spare),
            (Self::Sheets(own), Self::Sheets(spare)) => take!(own, spare),
            (Self::Slides(own), Self::Slides(spare)) => take!(own, spare),
            (
                Self::Markdown(own) | Self::Latex(own),
                Self::Markdown(spare) | Self::Latex(spare),
            ) => {
                take!(own, spare)
            }
            (Self::Pdf(own), Self::Pdf(spare)) => take!(own, spare),
            _ => Err(JointError::Alone),
        }
    }
}

impl BatchParcel {
    /// Убирает правки кода макросов. Код запускается на компьютере ведущего,
    /// поэтому от участников он не принимается. Участник получит свою правку
    /// обратно без этих шагов, и код у него вернётся к общему.
    fn drop_code(&mut self) {
        use ro_sheets::Operation as Sheets;
        use ro_slides::Operation as Slides;
        use ro_writer::Operation as Writer;
        match &mut self.0 {
            AnyBatch::Writer(own) => {
                let is_code =
                    |step: &ro_session::Step<_>| matches!(step.forward, Writer::SetMacros(_));
                for action in &mut own.actions {
                    action.steps.retain(|step| !is_code(step));
                }
            }
            AnyBatch::Sheets(own) => {
                let is_code =
                    |step: &ro_session::Step<_>| matches!(step.forward, Sheets::SetMacros(_));
                for action in &mut own.actions {
                    action.steps.retain(|step| !is_code(step));
                }
            }
            AnyBatch::Slides(own) => {
                let is_code =
                    |step: &ro_session::Step<_>| matches!(step.forward, Slides::SetMacros(_));
                for action in &mut own.actions {
                    action.steps.retain(|step| !is_code(step));
                }
            }
            AnyBatch::Source(_) | AnyBatch::Pdf(_) => {}
        }
    }
}
