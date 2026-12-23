//! Переходы по щелчку во время показа.

use crate::SlideId;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Link {
    /// Адрес в сети или почта. Открывается только по согласию пользователя.
    Address(String),
    Slide(SlideId),
    Next,
    Previous,
    First,
    Last,
    /// Произвольный показ. С признаком — после него вернуться к этому слайду.
    Show(u32, bool),
    /// Закончить показ.
    End,
    /// Программы, макросы и чужие файлы: сохраняются, но не запускаются.
    Blocked,
}
