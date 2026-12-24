//! Только главный поток AppKit. Обратные вызовы кладут команды в очередь.
//! Состояние редакторов принадлежит приложению на всём протяжении кадра.

mod accent;
pub use accent::accent_color;
mod delegate;
mod display;
mod documents;
pub use display::variable_refresh;
mod memory;
mod printing;
pub use printing::show_print_panel;
mod menu;
mod toolbar;
pub use memory::release_unused_memory;

use std::io;
use std::sync::mpsc::{self, Receiver};

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSApplication, NSToolbar, NSView};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use ro_i18n::Language;
use ro_shell::{Command, Window};

use self::delegate::Delegate;
pub use self::documents::OpenDocuments;
use self::menu::Menus;

pub struct Controls {
    // Делегат живёт дольше кнопок и меню, поскольку AppKit хранит слабые ссылки.
    menus: Menus,
    bar: Retained<NSToolbar>,
    before_focus: Option<bool>,
    target: Retained<Delegate>,
    commands: Receiver<Command>,
    language: Language,
}

/// Заимствует NSView на время создания панели. Не меняет делегат окна winit.
pub fn attach(
    host: &impl HasWindowHandle,
    state: &Window,
    wake: impl Fn() + 'static,
) -> io::Result<Controls> {
    let mtm = MainThreadMarker::new().ok_or_else(|| io::Error::other("AppKit main thread"))?;
    let handle = host.window_handle().map_err(io::Error::other)?;
    let RawWindowHandle::AppKit(raw) = handle.as_raw() else {
        return Err(io::Error::other("AppKit NSView"));
    };
    // SAFETY: заимствование WindowHandle гарантирует живой NSView в этом
    // блоке. Доступ только с главного потока, сам указатель не сохраняем.
    let view = unsafe { raw.ns_view.cast::<NSView>().as_ref() };
    let window = view.window().ok_or_else(|| io::Error::other("NSWindow"))?;
    let app = NSApplication::sharedApplication(mtm);
    let menu = app.mainMenu().ok_or_else(|| io::Error::other("NSMenu"))?;
    let (send, commands) = mpsc::channel();
    let target = Delegate::new(mtm, state.language, send, wake);
    let menus = Menus::install(&menu, &target)?;
    let bar = toolbar::install(&window, &target);
    let mut controls = Controls {
        menus,
        bar,
        before_focus: None,
        target,
        commands,
        language: state.language,
    };
    controls.sync(state, |cmd| {
        cmd.is_available(state.active().map(|t| &t.document))
    });
    Ok(controls)
}

impl Controls {
    pub fn pending(&self) -> impl Iterator<Item = Command> + '_ {
        self.commands.try_iter()
    }

    pub fn toolbar_visible(&self) -> bool {
        self.bar.isVisible()
    }

    /// Проверка доступности общая с редактором, включая фокус полей ввода.
    pub fn sync(&mut self, state: &Window, enabled: impl Fn(&Command) -> bool) {
        if state.panels.focus && state.active_id().is_some() {
            self.before_focus
                .get_or_insert_with(|| self.bar.isVisible());
            if self.bar.isVisible() {
                self.bar.setVisible(false);
            }
        } else if let Some(visible) = self.before_focus.take() {
            self.bar.setVisible(visible);
        }
        let relabel = self.language != state.language;
        if relabel {
            self.language = state.language;
            self.target.set_language(state.language);
        }
        let changed = self.menus.sync(state, relabel, &enabled);
        if changed || relabel {
            toolbar::sync(&self.bar, state.language, relabel, &enabled);
        }
    }
}

impl Drop for Controls {
    fn drop(&mut self) {
        self.bar.setDelegate(None);
    }
}
