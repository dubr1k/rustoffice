//! Настройки, ход загрузки и явное решение об установке.
use super::{
    Mode, State, Updates,
    release::{REPO, VERSION},
};
use egui::{Context, Frame, Id, Modal, ProgressBar, RichText, ScrollArea, Ui};
use ro_i18n::{Language, tr};
use std::path::Path;
use std::sync::atomic::Ordering::Relaxed;

impl crate::App {
    pub(crate) fn show_updates(&mut self, ctx: &Context) {
        let Some(page) = &mut self.updates_page else {
            return;
        };
        let l = self.window.language;
        let frame = Frame::popup(&ctx.global_style()).inner_margin(18.);
        let shown = Modal::new(Id::unique("updates"))
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width(578_f32.min(ctx.content_rect().width() - 60.));
                ui.spacing_mut().item_spacing.y = 7.;
                ui.label(
                    RichText::new(l.pick("Обновления RustOffice", "RustOffice Updates"))
                        .size(18.)
                        .strong(),
                );
                ui.weak(tr!(
                    l,
                    "Установлена версия {VERSION} · GitHub Releases",
                    "Installed version {VERSION} · GitHub Releases"
                ));
                ui.separator();
                ScrollArea::vertical()
                    .max_height((ctx.content_rect().height() - 175.).clamp(96., 720.))
                    .show(ui, |ui| {
                        self.shared.updates.controls(
                            ui,
                            l,
                            &mut self.shared.settings.updates,
                            self.folder.as_deref(),
                        );
                        self.shared
                            .updates
                            .changelog(ui, &mut self.shared.kit, page);
                    });
                ui.separator();
                ui.horizontal(|ui| {
                    if ui
                        .link(l.pick("Все выпуски на GitHub", "All releases on GitHub"))
                        .clicked()
                    {
                        let _ = ro_host::open_link(REPO);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.button(l.pick("Закрыть", "Close")).clicked()
                    })
                    .inner
                })
                .inner
            });
        if shown.should_close() || shown.inner {
            self.updates_page = None;
            self.wants_focus = true;
        }
    }
}

impl Updates {
    fn controls(&mut self, ui: &mut Ui, l: Language, mode: &mut Mode, folder: Option<&Path>) {
        let old = *mode;
        let supported = self.supported();
        ui.add_enabled_ui(supported, |ui| {
            ui.radio_value(
                mode,
                Mode::Install,
                l.pick(
                    "Скачивать и устанавливать при выходе",
                    "Download and install on exit",
                ),
            );
        });
        if !supported {
            ui.weak(l.pick(
                "Для этой копии доступно только скачивание. Установите архив вручную.",
                "This copy supports downloads only. Install the archive manually.",
            ));
        }
        ui.radio_value(
            mode,
            Mode::Download,
            l.pick("Только скачивать", "Download only"),
        );
        ui.radio_value(mode, Mode::Manual, l.pick("Вручную", "Manual"));
        if *mode != old {
            self.cancel();
            self.next = None;
            self.install =
                supported && *mode == Mode::Install && matches!(self.state, State::Ready(..));
            ui.ctx().request_repaint();
        }
        ui.weak(match mode {
            Mode::Install => l.pick(
                "Проверка при запуске и раз в сутки. Сохраните документы и выйдите как обычно.",
                "Checks at startup and daily. Save your documents and quit normally.",
            ),
            Mode::Download => l.pick(
                "Проверка при запуске и раз в сутки. Приложение не заменяется без вашего согласия.",
                "Checks at startup and daily. Installation requires your approval.",
            ),
            Mode::Manual => l.pick(
                "Обращаться к GitHub только по вашей команде.",
                "Contact GitHub only when you request it.",
            ),
        });
        ui.separator();
        if let Some(work) = &self.work {
            if let Some(size) = work.size {
                let bytes = work.progress.bytes.load(Relaxed);
                ui.label(tr!(
                    l,
                    "Загрузка и проверка архива",
                    "Downloading and verifying archive"
                ));
                ui.add(ProgressBar::new(bytes as f32 / size as f32).show_percentage());
            } else {
                ui.label(l.pick("Проверяю наличие обновлений…", "Checking for updates…"));
            }
            if ui.button(l.pick("Отменить", "Cancel")).clicked() {
                self.cancel();
            }
            return;
        }
        match &self.state {
            State::Idle => (),
            State::Failed(e) => {
                ui.label(e.message(l));
            }
            State::Current => {
                ui.label(l.pick("Обновлений нет.", "You’re up to date."));
            }
            State::Available(pkg) => {
                let version = &pkg.version;
                let mb = pkg.size.div_ceil(1048576);
                ui.strong(tr!(
                    l,
                    "Доступна версия {version} · {mb} МиБ",
                    "Version {version} available · {mb} MiB"
                ));
                if ui.button(l.pick("Скачать", "Download")).clicked() {
                    self.fetch(ui.ctx(), folder);
                }
            }
            State::Ready(pkg, path) => {
                let version = &pkg.version;
                ui.strong(tr!(
                    l,
                    "Версия {version} скачана и проверена",
                    "Version {version} downloaded and verified"
                ));
                ui.label(path.display().to_string());
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .button(l.pick("Открыть папку", "Show in folder"))
                        .clicked()
                        && let Some(parent) = path.parent()
                    {
                        let program = if cfg!(target_os = "macos") {
                            "/usr/bin/open"
                        } else if cfg!(windows) {
                            "explorer.exe"
                        } else {
                            "xdg-open"
                        };
                        let _ = std::process::Command::new(program).arg(parent).spawn();
                    }
                    let action = if self.install {
                        l.pick("Отменить установку", "Cancel installation")
                    } else {
                        l.pick("Установить при выходе", "Install on exit")
                    };
                    if supported && ui.button(action).clicked() {
                        self.install ^= true;
                    }
                });
                if self.install {
                    ui.label(l.pick(
                        "Обновление установится после выхода из RustOffice.",
                        "The update will install when you quit RustOffice.",
                    ));
                    return;
                }
            }
        }
        if ui
            .button(l.pick("Проверить обновления", "Check for updates"))
            .clicked()
        {
            self.begin(ui.ctx(), None);
        }
    }
}
