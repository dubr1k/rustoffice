//! Запись через waveIn. Система сама приводит звук к нужной частоте.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windows::Win32::Media::Audio::{
    CALLBACK_NULL, HWAVEIN, WAVE_FORMAT_PCM, WAVE_MAPPER, WAVEFORMATEX, WAVEHDR, WHDR_DONE,
    waveInAddBuffer, waveInClose, waveInGetErrorTextW, waveInOpen, waveInPrepareHeader,
    waveInReset, waveInStart, waveInUnprepareHeader,
};
use windows::core::PSTR;

use crate::sound::RATE;
use crate::{LONGEST_MINUTES, MediaError, Sound};

/// Сколько буферов ходит по кругу и сколько байт в каждом: десятая секунды.
const BUFFERS: usize = 8;
const SIZE: usize = RATE as usize / 5;
const HEADER: u32 = size_of::<WAVEHDR>() as u32;

pub(crate) struct Recorder {
    is_over: Arc<AtomicBool>,
    thread: Option<JoinHandle<Sound>>,
}

impl Recorder {
    pub fn start(_: &Path) -> Result<Self, MediaError> {
        let is_over = Arc::new(AtomicBool::new(false));
        let (sender, answer) = channel();
        let flag = Arc::clone(&is_over);
        // Устройством и буферами владеет один поток.
        let thread = std::thread::spawn(move || record(&flag, &sender));
        let recorder = Self {
            is_over,
            thread: Some(thread),
        };
        match answer.recv() {
            Ok(result) => result.map(|()| recorder),
            Err(_) => Err(MediaError::Refused(String::new())),
        }
    }

    pub fn finish(mut self) -> Result<Sound, MediaError> {
        self.is_over.store(true, Ordering::Relaxed);
        let sound = self.thread.take().and_then(|thread| thread.join().ok());
        sound.ok_or_else(|| MediaError::Refused(String::new()))
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.is_over.store(true, Ordering::Relaxed);
    }
}

fn record(is_over: &AtomicBool, answer: &Sender<Result<(), MediaError>>) -> Sound {
    let format = WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM as u16,
        nChannels: 1,
        nSamplesPerSec: RATE,
        nAvgBytesPerSec: RATE * 2,
        nBlockAlign: 2,
        wBitsPerSample: 16,
        cbSize: 0,
    };
    let mut device = HWAVEIN::default();
    // SAFETY: указатели ведут на живые локальные значения, обратного вызова
    // нет, поэтому система не хранит их после возврата.
    let code = unsafe {
        waveInOpen(
            Some(&raw mut device),
            WAVE_MAPPER,
            &raw const format,
            None,
            None,
            CALLBACK_NULL,
        )
    };
    if let Err(error) = checked(code) {
        let _ = answer.send(Err(error));
        return Sound::default();
    }
    let mut data = vec![[0_u8; SIZE]; BUFFERS];
    let mut headers: Vec<WAVEHDR> = data
        .iter_mut()
        .map(|part| WAVEHDR {
            lpData: PSTR(part.as_mut_ptr()),
            dwBufferLength: SIZE as u32,
            ..WAVEHDR::default()
        })
        .collect();
    // До закрытия устройства к буферам и заголовкам обращаемся только через
    // этот указатель: ими одновременно владеет система.
    let first = headers.as_mut_ptr();
    let mut result = Ok(());
    for index in 0..BUFFERS {
        // SAFETY: `index` меньше длины `headers`. Заголовки и буферы не
        // перемещаются и живут до `waveInClose` в конце функции.
        let code = unsafe {
            let header = first.add(index);
            match waveInPrepareHeader(device, header, HEADER) {
                0 => waveInAddBuffer(device, header, HEADER),
                code => code,
            }
        };
        result = result.and_then(|()| checked(code));
    }
    let started = Instant::now();
    // SAFETY: устройство открыто выше и ещё не закрыто.
    result = result.and_then(|()| checked(unsafe { waveInStart(device) }));
    let is_running = result.is_ok();
    let _ = answer.send(result);
    let limit = LONGEST_MINUTES * 60 * RATE as usize * 2;
    let (mut bytes, mut late) = (Vec::new(), 0.0);
    let mut next = 0;
    while is_running && !is_over.load(Ordering::Relaxed) && bytes.len() < limit {
        // SAFETY: `next` меньше BUFFERS, заголовок жив. Флаг меняет система,
        // поэтому он читается как изменчивая память.
        let is_done = unsafe {
            let flags = (&raw const (*first.add(next)).dwFlags).read_unaligned();
            flags & WHDR_DONE != 0
        };
        if !is_done {
            std::thread::sleep(Duration::from_millis(10));
            continue;
        }
        if bytes.is_empty() {
            let own = SIZE as f64 / 2.0 / f64::from(RATE) * 1000.0;
            late = started.elapsed().as_secs_f64() * 1000.0 - own;
        }
        // SAFETY: система вернула буфер, до `waveInAddBuffer` он только наш.
        let code = unsafe {
            take(first.add(next), &mut bytes);
            waveInAddBuffer(device, first.add(next), HEADER)
        };
        if code != 0 {
            break;
        }
        next = (next + 1) % BUFFERS;
    }
    // SAFETY: `waveInReset` возвращает все буферы, после него система их не
    // пишет. Заголовки освобождаются до закрытия устройства.
    unsafe {
        waveInReset(device);
        for step in 0..BUFFERS {
            let header = first.add((next + step) % BUFFERS);
            if is_running && bytes.len() < limit {
                take(header, &mut bytes);
            }
            waveInUnprepareHeader(device, header, HEADER);
        }
        waveInClose(device);
    }
    drop(headers);
    drop(data);
    Sound::new(&bytes, late)
}

/// Забирает записанное из буфера.
///
/// # Safety
///
/// Заголовок и его буфер живы, и система сейчас в них не пишет.
unsafe fn take(header: *mut WAVEHDR, output: &mut Vec<u8>) {
    // SAFETY: по условию функции. Число байт не больше длины буфера.
    unsafe {
        let own = header.read_unaligned();
        let count = (own.dwBytesRecorded as usize).min(SIZE);
        output.extend_from_slice(std::slice::from_raw_parts(own.lpData.0, count));
        (&raw mut (*header).dwBytesRecorded).write_unaligned(0);
    }
}

fn checked(code: u32) -> Result<(), MediaError> {
    if code == 0 {
        return Ok(());
    }
    let mut text = [0_u16; 256];
    // SAFETY: буфер живой, его длину передаёт сама привязка.
    let known = unsafe { waveInGetErrorTextW(code, &mut text) } == 0;
    let end = text.iter().position(|unit| *unit == 0).unwrap_or(0);
    let text = String::from_utf16_lossy(&text[..end]);
    Err(MediaError::Refused(match known {
        true => text.trim().to_owned(),
        false => code.to_string(),
    }))
}
