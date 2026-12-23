//! Рабочее место макроса: окна сообщений и часы. Документ сюда не входит.

use std::sync::Arc;

use ro_basic::{InputBox, MessageBox, Paused, Reached};

use crate::form::{Deed, Shown};

/// Что макросу показывает окно программы.
pub trait Desk {
    /// Номер нажатой кнопки, как у `MsgBox`.
    fn message(&mut self, message: &MessageBox) -> i32;

    /// `None` — пользователь отказался отвечать.
    fn input(&mut self, input: &InputBox) -> Option<String>;

    /// Строка `Debug.Print`.
    fn print(&mut self, line: &str);

    /// Местное время числом дат VBA.
    fn now(&mut self) -> f64;

    /// Показывает открытые формы в новом виде. Без форм список пуст.
    fn show_forms(&mut self, _: Arc<Shown>) {}

    /// Действие в показанных формах. `waits` — ждать его. `None` — действий нет
    /// или работу остановили.
    fn attend(&mut self, _: bool) -> Option<Deed> {
        None
    }

    /// Остановиться ли на этой строке. Вызывается на каждой.
    fn reached(&mut self, _: &Reached<'_>) -> bool {
        false
    }

    /// Показать ли состояние при ошибке, которую код не перехватывает.
    fn catches(&self) -> bool {
        false
    }

    /// Показывает остановленный макрос. Он ждёт, пока вызов не вернётся.
    fn pause(&mut self, _: &Paused) {}
}
