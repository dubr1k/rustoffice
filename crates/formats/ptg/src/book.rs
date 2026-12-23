//! Номера, которыми формула ссылается на книгу: листы, имена и таблицы.

use ro_calc::syntax::{SheetSpec, StructuredRef};

/// Имена таблицы и её столбцов.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TableNames {
    pub name: String,
    pub columns: Vec<String>,
}

/// Книга, из которой формула читается.
pub trait Names: Sync {
    /// Листы по номеру внешней ссылки. `None` внутри — лист удалён.
    fn sheets(&self, link: u16) -> Option<Option<SheetSpec>>;

    /// Имя по номеру с единицы и лист, если имя принадлежит другому листу.
    fn name(&self, index: u32) -> Option<(Option<SheetSpec>, String)>;

    /// Имя чужой книги или функция надстройки.
    fn outer_name(&self, link: u16, index: u32) -> Option<(Option<SheetSpec>, String)>;

    fn table(&self, id: u32) -> Option<&TableNames>;
}

/// Куда ведёт записанное имя.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameLink {
    /// Номер имени книги с единицы.
    Own(u32),
    /// Внешняя ссылка и номер имени в ней с единицы.
    Outer(u16, u32),
}

/// Таблица и столбцы, на которые указывает ссылка.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Listed {
    pub link: u16,
    pub id: u32,
    /// Первый и последний столбцы. `None` означает все столбцы.
    pub columns: Option<(u16, u16)>,
}

/// Книга, в которую формула записывается. Недостающие ссылки и имена она
/// заводит сама.
pub trait Registry: Send {
    fn link(&mut self, sheets: &SheetSpec) -> Option<u16>;

    fn name(&mut self, sheets: Option<&SheetSpec>, name: &str) -> Option<NameLink>;

    /// Функция, у которой нет своего номера: новая или пользовательская.
    fn function(&mut self, name: &str) -> Option<NameLink>;

    fn table(&mut self, reference: &StructuredRef) -> Option<Listed>;
}
