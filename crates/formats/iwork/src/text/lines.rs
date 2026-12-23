//! Оформление абзацев и списков.

use crate::file::{File, Message};
use crate::ids;
use crate::paint::Ink;
use crate::style::{Style, switched};

/// Где у стиля лежат свойства абзаца.
const PARAGRAPH: u64 = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Right,
    Center,
    Justify,
    /// По направлению письма.
    Natural,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Leading {
    /// Доля обычной высоты строки.
    Times(f64),
    AtLeast(f64),
    Exactly(f64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabAlign {
    Left,
    Center,
    Right,
    Decimal,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Tab {
    pub place: f64,
    pub align: TabAlign,
    pub leader: Option<char>,
}

/// Известные свойства абзаца. Длины — в пунктах.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Paragraph {
    pub align: Option<Align>,
    /// Отступ первой строки от края, а не от остальных строк.
    pub first: Option<f64>,
    pub left: Option<f64>,
    pub right: Option<f64>,
    pub before: Option<f64>,
    pub after: Option<f64>,
    pub leading: Option<Leading>,
    pub tabs: Option<Vec<Tab>>,
    pub fill: Option<Option<Ink>>,
    pub page_break: Option<bool>,
    pub keep_next: Option<bool>,
    pub keep_lines: Option<bool>,
    pub widows: Option<bool>,
    /// Уровень структуры с единицы, ноль — обычный текст.
    pub outline: Option<u64>,
}

impl Paragraph {
    pub fn read(own: Message) -> Self {
        let leading = own.message(13).and_then(|own| {
            let amount = own.float(2).filter(|own| (0.0..5000.0).contains(own))?;
            Some(match own.number(1) {
                Some(1) => Leading::AtLeast(amount),
                Some(2) => Leading::Exactly(amount),
                // Потолок и промежуток между строками Office не знает.
                Some(3 | 4) => Leading::Times(1.0),
                _ => Leading::Times(amount),
            })
        });
        Self {
            align: own.number(1).map(|kind| match kind {
                0 => Align::Left,
                1 => Align::Right,
                2 => Align::Center,
                3 => Align::Justify,
                _ => Align::Natural,
            }),
            first: own.float(7),
            left: own.float(11),
            right: own.float(19),
            before: own.float(21),
            after: own.float(20),
            leading: leading.filter(|_| own.flag(12) != Some(true)),
            tabs: own
                .message(25)
                .map(|own| own.messages(1).filter_map(tab).collect()),
            fill: switched(own, 5, |own| own.message(6).and_then(Ink::read)),
            page_break: own.flag(14),
            keep_next: own.flag(10),
            keep_lines: own.flag(9),
            widows: own.flag(26),
            outline: own.number(27),
        }
    }

    pub fn over(self, base: Self) -> Self {
        Self {
            align: self.align.or(base.align),
            first: self.first.or(base.first),
            left: self.left.or(base.left),
            right: self.right.or(base.right),
            before: self.before.or(base.before),
            after: self.after.or(base.after),
            leading: self.leading.or(base.leading),
            tabs: self.tabs.or(base.tabs),
            fill: self.fill.or(base.fill),
            page_break: self.page_break.or(base.page_break),
            keep_next: self.keep_next.or(base.keep_next),
            keep_lines: self.keep_lines.or(base.keep_lines),
            widows: self.widows.or(base.widows),
            outline: self.outline.or(base.outline),
        }
    }

    pub fn of(style: &Style) -> Self {
        let steps = style.steps().iter();
        steps.fold(Self::default(), |own, step| {
            own.over(Self::step(step.message))
        })
    }

    pub fn step(style: Message) -> Self {
        style.message(PARAGRAPH).map(Self::read).unwrap_or_default()
    }
}

fn tab(own: Message) -> Option<Tab> {
    Some(Tab {
        place: own.float(1)?,
        align: match own.number(2) {
            Some(1) => TabAlign::Center,
            Some(2) => TabAlign::Right,
            Some(3) => TabAlign::Decimal,
            _ => TabAlign::Left,
        },
        leader: own.text(3).and_then(|text| text.trim().chars().next()),
    })
}

/// Вид номеров списка.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Digits {
    Decimal,
    UpperRoman,
    LowerRoman,
    UpperLetter,
    LowerLetter,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Label {
    None,
    Text(String),
    /// Вид номера и знаки до и после него.
    Number(Digits, &'static str, &'static str),
}

/// Уровень списка. Отступы — в пунктах от края текста.
#[derive(Debug, Clone, PartialEq)]
pub struct Level {
    pub label: Label,
    /// Где стоит отметка и на сколько текст правее неё.
    pub indent: f64,
    pub text_indent: f64,
    /// Номер включает номера верхних уровней: `1.2.3`.
    pub is_tiered: bool,
}

/// Уровней списка в iWork девять.
pub const LEVELS: usize = 9;

/// Уровни списка по его стилю. Пустой вектор — это не список.
pub fn levels(file: &File, id: u64) -> Vec<Level> {
    let style = Style::read(file, Some(id), ids::LIST_STYLE, &[1]);
    // Повторяемые поля предков действуют, только если своих нет совсем.
    let first = |has: &dyn Fn(Message) -> bool| {
        let mut own = style.steps().iter().map(|own| own.message);
        own.find(|own| has(*own)).unwrap_or_default()
    };
    let kinds = first(&|own| own.has(11)).numbers(11);
    let texts = first(&|own| own.has(12)).floats(12);
    let places = first(&|own| own.has(13)).floats(13);
    let numbers = first(&|own| own.has(15)).numbers(15);
    let strings = first(&|own| own.has(16)).texts(16);
    let tiers = first(&|own| own.has(25)).numbers(25);
    if kinds.iter().all(|kind| *kind == 0) {
        return Vec::new();
    }
    let level = |at: usize| Level {
        label: match kinds.get(at).or(kinds.last()) {
            None | Some(0) => Label::None,
            Some(3) => number(numbers.get(at).copied().unwrap_or(0)),
            Some(2) => {
                let text = strings.get(at).map_or("•", |text| text.trim());
                Label::Text(if text.is_empty() { "•" } else { text }.to_owned())
            }
            // Картинка вместо знака.
            _ => Label::Text("•".to_owned()),
        },
        indent: places.get(at).copied().unwrap_or(18.0 * at as f64),
        text_indent: texts.get(at).copied().unwrap_or(18.0).max(0.0),
        is_tiered: tiers.get(at).is_some_and(|own| *own != 0),
    };
    (0..LEVELS).map(level).collect()
}

fn number(kind: u64) -> Label {
    let digits = match kind / 3 {
        1 => Digits::UpperRoman,
        2 => Digits::LowerRoman,
        3 => Digits::UpperLetter,
        4 => Digits::LowerLetter,
        // Восточные виды номеров заменяются обычными числами.
        _ => Digits::Decimal,
    };
    let (before, after) = match kind % 3 {
        _ if kind == 48 => ("", ""),
        1 => ("(", ")"),
        2 => ("", ")"),
        _ => ("", "."),
    };
    Label::Number(digits, before, after)
}
