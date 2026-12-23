//! Разделы: страница, колонки и колонтитулы.

use crate::Block;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageSetup {
    pub width: i32,
    pub height: i32,
    pub top: i32,
    pub bottom: i32,
    pub left: i32,
    pub right: i32,
    /// От края листа до колонтитулов.
    pub header: i32,
    pub footer: i32,
    pub gutter: i32,
    pub is_landscape: bool,
}

impl PageSetup {
    /// Американский лист Letter: его имеют в виду RTF и DOC, если размеры не
    /// указаны.
    pub const LETTER: Self = Self {
        width: 12_240,
        height: 15_840,
        top: 1440,
        bottom: 1440,
        left: 1800,
        right: 1800,
        header: 720,
        footer: 720,
        gutter: 0,
        is_landscape: false,
    };
}

impl Default for PageSetup {
    /// A4 с полями Word.
    fn default() -> Self {
        Self {
            width: 11_906,
            height: 16_838,
            top: 1134,
            bottom: 1134,
            left: 1701,
            right: 850,
            header: 708,
            footer: 708,
            gutter: 0,
            is_landscape: false,
        }
    }
}

/// С чего начинается раздел.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Start {
    #[default]
    NextPage,
    Continuous,
    EvenPage,
    OddPage,
}

/// Колонтитулы одного вида. `None` — как в предыдущем разделе.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Bands {
    pub every: Option<Vec<Block>>,
    pub first: Option<Vec<Block>>,
    pub even: Option<Vec<Block>>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Section {
    /// Сколько блоков документа лежит до конца этого раздела. У последнего
    /// раздела не учитывается.
    pub end: usize,
    pub start: Start,
    pub page: PageSetup,
    /// Число колонок, 0 и 1 — одна.
    pub columns: u32,
    pub gap: i32,
    pub headers: Bands,
    pub footers: Bands,
    /// У первой страницы свои колонтитулы.
    pub has_first: bool,
    /// С какого номера считаются страницы.
    pub number_from: Option<u32>,
}
