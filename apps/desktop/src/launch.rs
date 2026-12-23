//! Открытие окна и выбор способа отрисовки.
//!
//! Окно рисуется через OpenGL. В Windows без драйвера видеокарты, то есть в
//! виртуальной машине, на сервере и часто через удалённый рабочий стол,
//! доступен только OpenGL 1.1, а интерфейсу нужен 2.0. Тогда окно открывается
//! через Direct3D 12: у Windows 10 и 11 есть программный растеризатор WARP.

use std::cell::RefCell;
use std::error::Error;
use std::rc::Rc;

use eframe::{CreationContext, NativeOptions};
use ro_i18n::{Language, tr};

/// Переменная окружения: `opengl` или `directx`. Нужна для испытаний и если
/// драйвер работает неверно. Действует только в Windows.
#[cfg(windows)]
const VARIABLE: &str = "RUSTOFFICE_RENDERER";

/// Способ отрисовки.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Surface {
    OpenGl,
    #[cfg(windows)]
    Direct3d,
}

type Created = Result<Box<dyn eframe::App>, Box<dyn Error + Send + Sync>>;

/// Открывает окно и возвращается, когда его закрыли. `create` получает `state`
/// ровно один раз, после того как система отрисовки готова. Поэтому при
/// неудаче с OpenGL состояние переходит следующей попытке целым.
pub fn open<S>(
    state: S,
    viewport: egui::ViewportBuilder,
    create: impl Fn(&CreationContext<'_>, S) -> Created,
) -> eframe::Result {
    let state = Rc::new(RefCell::new(Some(state)));
    let create = &create;
    let mut last = Ok(());
    for surface in surfaces() {
        let holder = Rc::clone(&state);
        let build = move |context: &CreationContext<'_>| {
            let state = holder.borrow_mut().take().ok_or("окно уже создано")?;
            create(context, state)
        };
        last = eframe::run_native(
            "RustOffice",
            options(surface, viewport.clone()),
            Box::new(build),
        );
        // Успех или сбой уже работавшего окна: повторять нечего.
        if last.is_ok() || state.borrow().is_none() {
            break;
        }
    }
    last
}

/// Сообщает, что окно не открылось. У программы с окном в Windows нет
/// консоли, поэтому там причина показывается системным окном.
pub fn report(error: &eframe::Error, language: Language) {
    let text = tr!(
        language,
        "Не удалось открыть окно RustOffice: {error}",
        "Could not open the RustOffice window: {error}"
    );
    eprintln!("{text}");
    #[cfg(windows)]
    {
        let advice = language.pick(
            "Обновите драйвер видеокарты или запустите программу на компьютере с Windows 10 или 11.",
            "Update the graphics driver or run the program on Windows 10 or 11.",
        );
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title("RustOffice")
            .set_description(format!("{text}\n\n{advice}"))
            .show();
    }
}

/// Способы отрисовки в порядке попыток.
fn surfaces() -> Vec<Surface> {
    #[cfg(windows)]
    {
        order(std::env::var(VARIABLE).ok().as_deref())
    }
    #[cfg(not(windows))]
    {
        vec![Surface::OpenGl]
    }
}

#[cfg(windows)]
fn order(wanted: Option<&str>) -> Vec<Surface> {
    match wanted.map(str::to_ascii_lowercase).as_deref() {
        Some("directx") => vec![Surface::Direct3d],
        Some("opengl") => vec![Surface::OpenGl],
        _ => vec![Surface::OpenGl, Surface::Direct3d],
    }
}

/// Одна политика обмена буферов для окна приложения и теста прокрутки.
pub fn wait_for_refresh() -> bool {
    #[cfg(target_os = "macos")]
    return !ro_macos::variable_refresh();
    #[cfg(not(target_os = "macos"))]
    true
}

fn options(surface: Surface, viewport: egui::ViewportBuilder) -> NativeOptions {
    let options = NativeOptions {
        viewport,
        ..NativeOptions::default()
    };
    #[cfg(target_os = "macos")]
    let options = {
        let mut options = options;
        // На ProMotion блокирующий обмен буферов OpenGL объединяет соседние
        // события прокрутки. Окно по-прежнему обновляется только по запросу.
        options.glow_options.vsync = wait_for_refresh();
        options
    };
    match surface {
        #[cfg(not(windows))]
        Surface::OpenGl => options,
        #[cfg(windows)]
        Surface::OpenGl => NativeOptions {
            renderer: eframe::Renderer::Glow,
            ..options
        },
        #[cfg(windows)]
        Surface::Direct3d => NativeOptions {
            renderer: eframe::Renderer::Wgpu,
            ..options
        },
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn direct3d_follows_opengl_unless_chosen() {
        assert_eq!(order(None), [Surface::OpenGl, Surface::Direct3d]);
        assert_eq!(order(Some("нет такого")), order(None));
        assert_eq!(order(Some("DirectX")), [Surface::Direct3d]);
        assert_eq!(order(Some("opengl")), [Surface::OpenGl]);
    }
}
