//! Проигрывание WAV программой звуковой службы. Общего для всех Linux
//! проигрывателя видео и сжатого звука у системы нет.

use std::io::{ErrorKind, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::Instant;

use crate::wave::Wave;
use crate::{Frame, MediaError, State};

/// Сколько отсчётов передаётся за раз.
const PART: usize = 4096;

pub(crate) struct Player {
    wave: Arc<Wave>,
    volume: f32,
    /// С какой секунды началось или продолжится проигрывание.
    from: f64,
    running: Option<(Child, Instant)>,
    is_over: bool,
    is_failed: bool,
}

impl Player {
    pub fn open(path: &Path, _: bool, _: Option<(u32, u32)>) -> Result<Self, MediaError> {
        let bytes = std::fs::read(path);
        let bytes = bytes.map_err(|error| MediaError::Refused(error.to_string()))?;
        Ok(Self {
            wave: Arc::new(Wave::read(&bytes).ok_or(MediaError::Unsupported)?),
            volume: 1.0,
            from: 0.0,
            running: None,
            is_over: false,
            is_failed: false,
        })
    }

    pub fn play(&mut self) -> Result<(), MediaError> {
        if self.running.is_some() {
            return Ok(());
        }
        let mut child = spawn(&self.wave)?;
        if let Some(mut input) = child.stdin.take() {
            let (wave, volume) = (Arc::clone(&self.wave), self.volume);
            let first = (self.from * f64::from(wave.rate)) as usize * usize::from(wave.channels);
            // Программа читает не быстрее, чем играет. Когда её остановят,
            // запись в закрытую трубу закончит поток.
            std::thread::spawn(move || {
                let rest = wave.samples.get(first..).unwrap_or_default();
                for part in rest.chunks(PART) {
                    let part = part.iter().map(|own| (f32::from(*own) * volume) as i16);
                    let bytes: Vec<u8> = part.flat_map(i16::to_le_bytes).collect();
                    if input.write_all(&bytes).is_err() {
                        return;
                    }
                }
            });
        }
        self.running = Some((child, Instant::now()));
        (self.is_over, self.is_failed) = (false, false);
        Ok(())
    }

    pub fn pause(&mut self) {
        self.from = self.position();
        self.stop();
    }

    fn stop(&mut self) {
        if let Some((mut child, _)) = self.running.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    pub fn seek(&mut self, time: f64) -> Result<(), MediaError> {
        let is_running = self.running.is_some();
        self.stop();
        self.from = time.min(self.wave.duration());
        self.is_over = false;
        match is_running {
            true => self.play(),
            false => Ok(()),
        }
    }

    pub fn set_volume(&mut self, volume: f32) {
        self.volume = volume;
    }

    pub fn state(&mut self) -> State {
        let ended = match &mut self.running {
            Some((child, _)) => child.try_wait().ok().flatten(),
            None => None,
        };
        if let Some(status) = ended {
            self.running = None;
            self.is_failed = !status.success();
            self.is_over = !self.is_failed;
            self.from = self.wave.duration();
        }
        match () {
            () if self.is_failed => State::Failed,
            () if self.is_over => State::Over,
            () if self.running.is_some() => State::Running,
            () => State::Paused,
        }
    }

    pub fn position(&self) -> f64 {
        let passed = self.running.as_ref();
        let passed = passed.map_or(0.0, |(_, since)| since.elapsed().as_secs_f64());
        (self.from + passed).min(self.wave.duration())
    }

    pub fn duration(&self) -> Option<f64> {
        Some(self.wave.duration())
    }

    pub fn frame(&mut self) -> Option<Frame> {
        None
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.stop();
    }
}

fn spawn(wave: &Wave) -> Result<Child, MediaError> {
    let (rate, channels) = (wave.rate.to_string(), wave.channels.to_string());
    let programs = [
        (
            "pacat",
            vec![
                "--playback".to_owned(),
                "--format=s16le".to_owned(),
                format!("--rate={rate}"),
                format!("--channels={channels}"),
                "--latency-msec=100".to_owned(),
                "--client-name=RustOffice".to_owned(),
            ],
        ),
        (
            "aplay",
            ["-q", "-t", "raw", "-f", "S16_LE", "-r", &rate, "-c"]
                .into_iter()
                .chain([channels.as_str()])
                .map(str::to_owned)
                .collect(),
        ),
    ];
    for (program, arguments) in programs {
        let child = Command::new(program)
            .args(arguments)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        match child {
            Ok(child) => return Ok(child),
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(MediaError::Refused(error.to_string())),
        }
    }
    Err(MediaError::Unsupported)
}
