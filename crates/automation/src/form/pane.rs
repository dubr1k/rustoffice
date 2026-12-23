//! Открытая форма: то, что видит окно программы и меняет код.

use ro_macros::{Control, ControlKind, Form};

/// Столько строк в списке хватает и на большие справочники.
pub(super) const MAX_ROWS: usize = 100_000;

/// Элемент формы. Вложенные стоят в том же списке и помнят владельца.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    /// Свойства. Вложенных элементов здесь нет.
    pub control: Control,
    pub parent: Option<usize>,
    /// Строки списка, в каждой значения столбцов.
    pub rows: Vec<Vec<String>>,
    /// Выбранные строки по возрастанию.
    pub chosen: Vec<usize>,
    /// Код убрал элемент.
    pub is_gone: bool,
}

/// Форма в нынешнем виде.
#[derive(Debug, Clone, PartialEq)]
pub struct Pane {
    /// Имя формы в проекте.
    pub name: String,
    pub caption: String,
    pub width: f64,
    pub height: f64,
    pub background: Option<[u8; 3]>,
    pub tag: String,
    pub is_enabled: bool,
    pub is_shown: bool,
    /// Пока форма открыта, остальные ждут.
    pub is_modal: bool,
    pub items: Vec<Item>,
    /// Элемент, в котором сейчас ввод.
    pub focus: Option<usize>,
}

/// Все открытые формы. Последняя лежит сверху.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Shown {
    /// Номер формы и её вид.
    pub panes: Vec<(usize, Pane)>,
    /// Последнее действие, которое формы уже учли.
    pub seen: u64,
}

/// Действие пользователя в форме.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Deed {
    /// Порядковый номер: по нему окно узнаёт, что действие учтено.
    pub number: u64,
    pub pane: usize,
    pub act: Act,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Act {
    /// Щелчок. Без элемента — по самой форме.
    Press(Option<usize>),
    DoublePress(Option<usize>),
    /// Новый текст поля.
    Type(usize, String),
    /// Выбранные строки списка.
    Choose(usize, Vec<usize>),
    /// Новое положение полосы прокрутки или счётчика.
    Turn(usize, i32),
    /// Страница или вкладка.
    Page(usize, usize),
    Focus(usize),
    /// Клавиша, которая не вводит текст: её номер и сочетание Shift — 1,
    /// Ctrl — 2, Alt — 4.
    Key(usize, i32, i32),
    Close,
}

impl Item {
    pub fn new(control: Control, parent: Option<usize>) -> Self {
        Self {
            control,
            parent,
            rows: Vec::new(),
            chosen: Vec::new(),
            is_gone: false,
        }
    }

    /// Нажат ли флажок. `None` — третье состояние.
    pub fn is_on(&self) -> Option<bool> {
        match self.control.value.as_str() {
            "1" => Some(true),
            "" if self.control.kind == ControlKind::CheckBox => None,
            _ => Some(false),
        }
    }

    /// Первая выбранная строка.
    pub fn index(&self) -> Option<usize> {
        self.chosen.first().copied()
    }

    /// Столбец, который видно в поле: первый не скрытый.
    pub(super) fn text_column(&self) -> usize {
        let own = &self.control;
        let mut all = 0..usize::from(own.columns.max(1));
        let is_seen = |at: &usize| own.widths.get(*at).copied().flatten() != Some(0.0);
        all.find(is_seen).unwrap_or(0)
    }

    pub(super) fn cell(&self, row: usize, column: usize) -> Option<&str> {
        let own = self.rows.get(row)?;
        Some(own.get(column).map_or("", String::as_str))
    }

    /// Выбирает строку. В поле со списком встаёт её текст.
    pub(super) fn choose(&mut self, row: Option<usize>) {
        self.chosen = row.into_iter().collect();
        if self.control.kind == ControlKind::ComboBox {
            let text = row.and_then(|row| self.cell(row, self.text_column()));
            self.control.value = text.unwrap_or_default().to_owned();
        }
    }

    /// Текст поля со списком. Совпавшая строка становится выбранной.
    pub(super) fn write(&mut self, text: String) {
        if self.control.kind == ControlKind::ComboBox {
            let column = self.text_column();
            let own = (0..self.rows.len()).find(|row| self.cell(*row, column) == Some(&text));
            self.chosen = own.into_iter().collect();
        }
        self.control.value = text;
    }
}

impl Pane {
    pub(super) fn new(name: &str, form: &Form) -> Self {
        let mut own = Self {
            name: name.to_owned(),
            caption: form.caption.clone(),
            width: form.width,
            height: form.height,
            background: form.background,
            tag: String::new(),
            is_enabled: true,
            is_shown: false,
            is_modal: true,
            items: Vec::new(),
            focus: None,
        };
        for control in &form.controls {
            own.add(control, None);
        }
        own
    }

    pub(super) fn add(&mut self, control: &Control, parent: Option<usize>) -> usize {
        let at = self.items.len();
        let mut flat = control.clone();
        flat.children = Vec::new();
        self.items.push(Item::new(flat, parent));
        for child in &control.children {
            self.add(child, Some(at));
        }
        at
    }

    pub(super) fn find(&self, name: &str) -> Option<usize> {
        let own = |item: &Item| !item.is_gone && item.control.name.to_lowercase() == name;
        self.items.iter().position(own)
    }

    /// Вложенные элементы по порядку.
    pub fn inside(&self, parent: Option<usize>) -> impl Iterator<Item = (usize, &Item)> {
        let all = self.items.iter().enumerate();
        all.filter(move |(_, own)| own.parent == parent && !own.is_gone)
    }

    /// Виден ли элемент вместе с владельцами и можно ли с ним работать.
    pub fn is_live(&self, mut at: usize) -> bool {
        let mut is_live = self.is_enabled;
        // Владелец всегда стоит в списке раньше.
        while let Some(own) = self.items.get(at).filter(|_| is_live) {
            is_live = !own.is_gone && own.control.is_visible && own.control.is_enabled;
            match own.parent {
                Some(parent) if parent < at => at = parent,
                _ => return is_live,
            }
        }
        false
    }

    /// Переключатели, которые гаснут вместе с включением этого.
    pub(super) fn rivals(&self, at: usize) -> Vec<usize> {
        let Some(own) = self.items.get(at) else {
            return Vec::new();
        };
        let rivals = self.inside(own.parent).filter(|(other, item)| {
            *other != at
                && item.control.kind == ControlKind::OptionButton
                && item.control.group == own.control.group
                && item.is_on() == Some(true)
        });
        rivals.map(|(other, _)| other).collect()
    }
}
