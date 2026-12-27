//! Срок ожидания кадра проверяется и тогда, когда окно перестало получать события.
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

type Step = (usize, &'static str);

pub struct Progress(Sender<Step>);

impl Progress {
    pub fn start(ctx: egui::Context) -> std::io::Result<Self> {
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new().spawn(move || {
            let stalled = watch(
                rx,
                Duration::from_secs(5),
                Duration::from_secs(55),
                |step| {
                    eprintln!(
                        "Нет замера за 5 с, запрошен кадр. Фаза: {}, завершено циклов: {}",
                        step.1, step.0
                    );
                    // Запрос кадра может ждать блокировку контекста. Контроль
                    // времени не должен ждать вместе с ним.
                    let ctx = ctx.clone();
                    let _ = std::thread::Builder::new().spawn(move || ctx.request_repaint());
                },
            );
            if let Some((completed, phase)) = stalled {
                eprintln!("За 60 с не завершено {phase} вкладок. Циклов завершено: {completed}");
                std::process::exit(1);
            }
        })?;
        Ok(Self(tx))
    }

    pub fn next(&self, completed: usize, opening: bool) {
        let phase = if opening {
            "открытие"
        } else {
            "закрытие"
        };
        // Фаза закрытия начинается, когда все документы очередного цикла открыты.
        let closed = if opening {
            completed
        } else {
            completed.saturating_sub(1)
        };
        self.0
            .send((closed, phase))
            .expect("остановлен контроль замеров");
    }
}

fn watch(
    rx: Receiver<Step>,
    first: Duration,
    remaining: Duration,
    mut wake: impl FnMut(Step),
) -> Option<Step> {
    let mut last = (0, "начальное состояние");
    loop {
        last = match rx.recv_timeout(first) {
            Ok(step) => step,
            Err(RecvTimeoutError::Disconnected) => return None,
            Err(RecvTimeoutError::Timeout) => {
                wake(last);
                match rx.recv_timeout(remaining) {
                    Ok(step) => step,
                    Err(RecvTimeoutError::Disconnected) => return None,
                    Err(RecvTimeoutError::Timeout) => return Some(last),
                }
            }
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_frame_after_last_close_is_a_timeout() {
        let (tx, rx) = mpsc::channel();
        let progress = Progress(tx);
        progress.next(499, true);
        progress.next(500, false);
        let failure = watch(rx, Duration::ZERO, Duration::ZERO, |step| {
            assert_eq!(step, (499, "закрытие"));
        });
        assert_eq!(failure, Some((499, "закрытие")));
    }

    #[test]
    fn resumed_frames_reset_deadline_and_shutdown_stops_monitor() {
        let (tx, rx) = mpsc::channel();
        let mut sender = Some(tx);
        let result = watch(rx, Duration::ZERO, Duration::ZERO, |_| {
            sender.take().unwrap().send((1, "открытие")).unwrap();
        });
        assert_eq!(result, None);
        assert!(sender.is_none());
    }
}
