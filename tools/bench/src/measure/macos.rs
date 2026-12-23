//! Показатели только процесса измерителя. Обращаемся к ядру между сериями кадров.

use std::mem::MaybeUninit;
use std::time::Duration;

#[allow(unsafe_code)]
fn usage() -> Option<libc::rusage> {
    let mut buffer = MaybeUninit::zeroed();
    // SAFETY: буфер типа rusage выровнен, обнулён и доступен до конца вызова.
    // Ядро пишет показатели текущего процесса синхронно. При ошибке их не читаем.
    unsafe {
        if libc::getrusage(libc::RUSAGE_SELF, buffer.as_mut_ptr()) != 0 {
            return None;
        }
        Some(buffer.assume_init())
    }
}

#[allow(unsafe_code)]
fn resident_bytes() -> Option<u64> {
    let pid = std::process::id().try_into().ok()?;
    let size = size_of::<libc::proc_taskinfo>().try_into().ok()?;
    let mut buffer = MaybeUninit::<libc::proc_taskinfo>::zeroed();
    // SAFETY: PROC_PIDTASKINFO ожидает именно proc_taskinfo. Передаём размер
    // доступного буфера в байтах. Считываем поле только при полном ответе.
    unsafe {
        let written = libc::proc_pidinfo(
            pid,
            libc::PROC_PIDTASKINFO,
            0,
            buffer.as_mut_ptr().cast(),
            size,
        );
        if written != size {
            return None;
        }
        Some(buffer.assume_init().pti_resident_size)
    }
}

/// Текущий и пиковый RSS. Оба счётчика Darwin возвращают байты.
pub fn memory() -> Option<(u64, u64)> {
    const MIB: u64 = 1024 * 1024;
    let current = resident_bytes()?;
    let peak = u64::try_from(usage()?.ru_maxrss).ok()?;
    (peak >= current).then_some((current / MIB, peak / MIB))
}

fn duration(time: libc::timeval) -> Option<Duration> {
    let seconds = u64::try_from(time.tv_sec).ok()?;
    let micros = u32::try_from(time.tv_usec).ok()?;
    (micros < 1_000_000).then(|| Duration::new(seconds, micros * 1000))
}

/// Время всех потоков процесса, включая завершившиеся.
pub fn processor() -> Option<Duration> {
    let sample = usage()?;
    duration(sample.ru_utime)?.checked_add(duration(sample.ru_stime)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_microseconds_without_accepting_invalid_times() {
        let at = |tv_sec, tv_usec| duration(libc::timeval { tv_sec, tv_usec });
        assert_eq!(at(3, 42), Some(Duration::from_micros(3_000_042)));
        assert_eq!(at(0, 999_999), Some(Duration::from_micros(999_999)));
        assert_eq!(at(-1, 0), None);
        assert_eq!(at(0, -1), None);
        assert_eq!(at(1, 1_000_000), None);
    }
}
