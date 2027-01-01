//! Прогон в настоящем окне.

use eframe::{NativeOptions, egui};
use ro_desktop::{App, Start};
use ro_i18n::Language;

use crate::run::Plan;
use crate::script::Script;

struct Bench {
    app: App,
    script: Script,
    phases: crate::phases::Phases,
}

impl eframe::App for Bench {
    /// Предыдущий кадр передан графическому движку. Начинается подготовка следующего.
    fn raw_input_hook(&mut self, _: &egui::Context, input: &mut egui::RawInput) {
        self.phases.finish();
        // Настоящая мышь и фокус других окон не должны менять результат.
        input.focused = true;
        input.events.clear();
        input.dropped_files.clear();
        match self.script.before(&self.app) {
            Some(events) => {
                input.events = events;
                self.phases
                    .begin(self.script.probe().filter(|_| !input.events.is_empty()));
            }
            None => {
                self.phases.report();
                let is_valid = self.script.report();
                // Документы изменены, а вопрос о сохранении здесь не нужен.
                std::process::exit(i32::from(!is_valid));
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.app.show_observed(ui, |phase| self.phases.enter(phase));
        if let Some(marker) = &self.script.marker {
            marker.paint(ui.ctx());
        }
        self.phases.leave();
        self.script.after(ui.ctx());
    }
}

pub fn run(mut plan: Plan, surface: &str) {
    let cycles = surface == "cycles";
    let motion = matches!(surface, "motion" | "latency");
    let mut options = NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("RustOffice — измерения")
            // Сценарий сам подаёт события и не требует фокуса клавиатуры ОС.
            .with_active(false)
            .with_inner_size([1280.0, 820.0]),
        ..NativeOptions::default()
    };
    // Оба теста движения повторяют режим приложения. В остальных сценариях
    // измеряем собственную скорость работы, без ожидания дисплея.
    options.glow_options.vsync = motion
        && (std::env::var_os("RUSTOFFICE_BENCH_FORCE_VSYNC").is_some()
            || ro_desktop::launch::wait_for_refresh());
    if motion {
        eprintln!("OpenGL vsync: {}", options.glow_options.vsync);
    }
    let mut script = Script::new(&plan);
    script.paced = motion;
    if surface == "latency" {
        script.marker = Some(Default::default());
    }
    let files = if cycles {
        std::mem::take(&mut plan.files)
    } else {
        Vec::new()
    };
    let start = Start {
        folder: Some(plan.folder),
        language: Language::Russian,
        files: plan.files,
        has_system_clipboard: false,
    };
    let create = |context: &eframe::CreationContext<'_>| {
        let app = App::new_native(context, start)?;
        if cycles {
            return Ok(Box::new(crate::cycles::Cycles {
                app,
                files,
                limit: crate::cycles::limit(
                    std::env::var("RUSTOFFICE_BENCH_CYCLES").ok().as_deref(),
                )?,
                completed: 0,
                opening: false,
                progress: crate::cycles::Progress::start(context.egui_ctx.clone())?,
                ready: None,
            }) as Box<dyn eframe::App>);
        }
        Ok(Box::new(Bench {
            app,
            script,
            phases: Default::default(),
        }) as Box<dyn eframe::App>)
    };
    if let Err(error) = eframe::run_native("RustOffice", options, Box::new(create)) {
        eprintln!("{error}");
        std::process::exit(1);
    }
    // Успешный прогон cycles завершается из последнего замера.
    if cycles {
        eprintln!("Окно закрыто до завершения всех циклов");
        std::process::exit(1);
    }
}
