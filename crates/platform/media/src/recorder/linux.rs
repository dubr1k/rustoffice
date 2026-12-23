//! Запись программой звуковой службы: `parec` у PulseAudio и PipeWire,
//! `arecord` у ALSA.

use std::io::{ErrorKind, Read};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread::JoinHandle;
use std::time::Instant;

use crate::sound::RATE;
use crate::{LONGEST_MINUTES, MediaError, Sound};

pub(crate) struct Recorder {
    child: Child,
    reader: Option<JoinHandle<Sound>>,
}

impl Recorder {
    pub fn start(_: &Path) -> Result<Self, MediaError> {
        for (program, arguments) in programs() {
            let child = Command::new(program)
                .args(arguments)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn();
            match child {
                Ok(child) => return Ok(Self::read(child)),
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                Err(error) => return Err(MediaError::Refused(error.to_string())),
            }
        }
        Err(MediaError::NoService)
    }

    /// Читает звук отдельно от окна: иначе труба переполнится.
    fn read(mut child: Child) -> Self {
        let started = Instant::now();
        let reader = child.stdout.take().map(|mut stream| {
            std::thread::spawn(move || {
                let limit = LONGEST_MINUTES * 60 * RATE as usize * 2;
                let (mut bytes, mut part) = (Vec::new(), [0; 8192]);
                let mut late = 0.0;
                while bytes.len() < limit {
                    let count = match stream.read(&mut part) {
                        Ok(0) => break,
                        Ok(count) => count,
                        Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                        Err(_) => break,
                    };
                    if bytes.is_empty() {
                        let own = count as f64 / 2.0 / f64::from(RATE) * 1000.0;
                        late = started.elapsed().as_secs_f64() * 1000.0 - own;
                    }
                    bytes.extend_from_slice(&part[..count]);
                }
                Sound::new(&bytes, late)
            })
        });
        Self { child, reader }
    }

    pub fn finish(mut self) -> Result<Sound, MediaError> {
        self.stop();
        let sound = self.reader.take().and_then(|reader| reader.join().ok());
        // Программа, которой отказала звуковая служба, не выдаёт ничего.
        sound
            .filter(|sound| sound.duration() > 0)
            .ok_or_else(|| MediaError::Refused(String::new()))
    }

    fn stop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.stop();
    }
}

fn programs() -> [(&'static str, Vec<String>); 2] {
    let own = |all: &[&str]| all.iter().map(|&text| text.to_owned()).collect();
    let rate = RATE.to_string();
    [
        (
            "parec",
            own(&[
                "--format=s16le",
                &format!("--rate={rate}"),
                "--channels=1",
                "--latency-msec=50",
                "--client-name=RustOffice",
            ]),
        ),
        (
            "arecord",
            own(&["-q", "-t", "raw", "-f", "S16_LE", "-r", &rate, "-c", "1"]),
        ),
    ]
}
