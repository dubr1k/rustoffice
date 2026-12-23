//! Повторное открытие и закрытие одного набора в живом окне.
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Key, Modifiers, RawInput, Ui};
use ro_desktop::App;

use crate::{measure::memory, steps::key};

#[derive(Debug)]
struct File(PathBuf);

impl egui::DroppedFile for File {
    fn path(&self) -> &Path {
        &self.0
    }
    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|error| error.to_string())
    }
}

pub struct Cycles {
    pub app: App,
    pub files: Vec<PathBuf>,
    pub limit: usize,
    pub completed: usize,
    pub opening: bool,
    pub since: Instant,
    pub ready: Option<Instant>,
}

impl eframe::App for Cycles {
    fn raw_input_hook(&mut self, _: &egui::Context, input: &mut RawInput) {
        input.focused = true;
        input.events.clear();
        input.dropped_files.clear();
        assert!(
            self.since.elapsed() < Duration::from_secs(60),
            "вкладки не открылись или не закрылись"
        );
        let count = self.app.window().tabs().len();
        if !self.opening && count > 0 {
            input.events = key(Key::W, Modifiers::COMMAND);
            return;
        }
        if self.opening && count != self.files.len() {
            return;
        }
        // Даём фоновым заданиям и кэшам кадра завершиться.
        if self.ready.get_or_insert_with(Instant::now).elapsed() < Duration::from_secs(1) {
            return;
        }
        let (rss, peak) = memory().expect("нет данных RSS");
        println!("{} {} {rss} {peak}", self.completed, count);
        if self.opening {
            self.completed += 1;
        } else {
            if self.completed == self.limit {
                std::process::exit(0);
            }
            for path in &self.files {
                input.dropped_files.push(Arc::new(File(path.clone())));
            }
        }
        self.opening = !self.opening;
        self.ready = None;
        self.since = Instant::now();
    }

    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.app.show(ui);
        ui.ctx().request_repaint_after(Duration::from_millis(16));
    }
}

pub fn limit(value: Option<&str>) -> Result<usize, &'static str> {
    value
        .unwrap_or("20")
        .parse::<usize>()
        .ok()
        .filter(|n| (1..=10_000).contains(n))
        .ok_or("RUSTOFFICE_BENCH_CYCLES должен быть целым числом от 1 до 10000")
}

#[cfg(test)]
mod tests {
    use super::limit;

    #[test]
    fn bounded_cycles_keep_the_original_default() {
        assert_eq!(limit(None), Ok(20));
        for n in [1, 100, 10_000] {
            assert_eq!(limit(Some(&n.to_string())), Ok(n));
        }
        for invalid in ["", "0", "-1", "10001", "два"] {
            assert!(limit(Some(invalid)).is_err());
        }
    }
}
