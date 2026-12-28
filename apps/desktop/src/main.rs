//! Запуск окна RustOffice by dubr1k.

// В Windows программа с окном не открывает консоль.
#![cfg_attr(windows, windows_subsystem = "windows")]

use std::process::ExitCode;

use eframe::egui;
use ro_desktop::{App, Start, Windows, launch};

/// Приложение внутри цикла событий eframe.
struct Program(Windows);

impl eframe::App for Program {
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.0.finish_updates();
    }
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.0.show(ui);
    }
}

fn main() -> ExitCode {
    let start = Start {
        folder: ro_host::state_folder(),
        language: ro_host::language(),
        files: std::env::args_os().skip(1).map(Into::into).collect(),
        has_system_clipboard: true,
    };
    // Повторный запуск передаёт файлы открытому окну. RUSTOFFICE_NEW_WINDOW
    // открывает отдельное окно, например для замеров.
    #[cfg(not(target_os = "macos"))]
    let incoming = match &start.folder {
        Some(folder) if std::env::var_os("RUSTOFFICE_NEW_WINDOW").is_none() => {
            match ro_desktop::instance::start(folder, &start.files) {
                ro_desktop::instance::Handoff::Forwarded => return ExitCode::SUCCESS,
                ro_desktop::instance::Handoff::Primary(listener) => Some(listener),
                ro_desktop::instance::Handoff::Alone => None,
            }
        }
        _ => None,
    };
    let language = start.language;
    #[cfg(target_os = "macos")]
    let files = ro_macos::OpenDocuments::listen();
    #[cfg(target_os = "macos")]
    let state = (start, files);
    #[cfg(not(target_os = "macos"))]
    let state = (start, incoming);
    let create = |context: &eframe::CreationContext<'_>, (start, source)| {
        let app = App::new_native(context, start)?;
        #[cfg(target_os = "macos")]
        let app = app.with_open_documents(&context.egui_ctx, source?);
        #[cfg(not(target_os = "macos"))]
        let app = match source {
            Some(listener) => app.with_incoming(&context.egui_ctx, listener),
            None => app,
        };
        Ok(Box::new(Program(Windows::new(app))) as Box<dyn eframe::App>)
    };
    match launch::open(state, ro_desktop::frame(), create) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            launch::report(&error, language);
            ExitCode::FAILURE
        }
    }
}
