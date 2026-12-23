//! SmartArt: узлы с уровнями и их рисунок. Созданную здесь схему раскладывает
//! приложение, у схемы из Office показывается рисунок, сохранённый в файле.

mod layout;
mod outline;

use std::borrow::Cow;

use ro_i18n::Phrase;
use ro_shapes::{Color, Fill, Slot};

use crate::{FigureChange, Part};

/// Больше узлов в схеме не читается и не создаётся.
pub const MOST_NODES: usize = 500;

const FOREIGN: Phrase = Phrase::new(
    "в схеме из Office меняется только текст узлов, узлы добавляют и вид меняют в самом Office",
    "in a diagram made by Office only the text of its nodes can be changed, add nodes and change the look in Office",
);
const ONLY: Phrase = Phrase::new(
    "у схемы меняются вид, цвет и текст узлов",
    "a diagram takes a kind, a color and the text of its nodes",
);
const KIND: Phrase = Phrase::new(
    "вид схемы: list, process, cycle или hierarchy",
    "the diagram kind is list, process, cycle or hierarchy",
);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum DiagramKind {
    #[default]
    List,
    Process,
    Cycle,
    Hierarchy,
}

impl DiagramKind {
    pub const ALL: [Self; 4] = [Self::List, Self::Process, Self::Cycle, Self::Hierarchy];

    pub fn name(self) -> &'static str {
        match self {
            Self::List => "list",
            Self::Process => "process",
            Self::Cycle => "cycle",
            Self::Hierarchy => "hierarchy",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }

    pub fn title(self) -> Phrase {
        match self {
            Self::List => Phrase::new("Список", "List"),
            Self::Process => Phrase::new("Процесс", "Process"),
            Self::Cycle => Phrase::new("Цикл", "Cycle"),
            Self::Hierarchy => Phrase::new("Иерархия", "Hierarchy"),
        }
    }
}

/// Узел схемы. Порядок и уровни образуют дерево.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct Node {
    pub text: String,
    pub level: usize,
    /// Номер узла в данных схемы из файла.
    pub id: String,
    /// Текст с оформлением частей или без известного места на рисунке.
    pub is_locked: bool,
    /// Где узел стоит на рисунке: номер части и номер абзаца в ней.
    pub spots: Vec<(usize, usize)>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum DiagramLook {
    /// Схема, которую раскладывает приложение.
    Own { kind: DiagramKind, color: Color },
    /// Рисунок из файла в долях его рамки.
    Drawn(Vec<Part>),
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Diagram {
    pub nodes: Vec<Node>,
    pub look: DiagramLook,
}

impl Diagram {
    /// Новая схема с тремя пустыми узлами.
    pub fn new(kind: DiagramKind) -> Self {
        let level = |index: usize| usize::from(kind == DiagramKind::Hierarchy && index > 0);
        let nodes = (0..3).map(|index| Node {
            level: level(index),
            ..Node::default()
        });
        Self {
            nodes: nodes.collect(),
            look: DiagramLook::Own {
                kind,
                color: Color::theme(Slot::Accent1),
            },
        }
    }

    /// Вид схемы, созданной здесь.
    pub fn kind(&self) -> Option<DiagramKind> {
        match self.look {
            DiagramLook::Own { kind, .. } => Some(kind),
            DiagramLook::Drawn(_) => None,
        }
    }

    pub fn color(&self) -> Option<&Color> {
        match &self.look {
            DiagramLook::Own { color, .. } => Some(color),
            DiagramLook::Drawn(_) => None,
        }
    }

    /// Фигуры схемы в долях рамки размером `size` пунктов.
    pub fn parts(&self, size: (f64, f64)) -> Cow<'_, [Part]> {
        match &self.look {
            DiagramLook::Own { kind, color } => {
                Cow::Owned(layout::parts(*kind, color, &self.nodes, size))
            }
            DiagramLook::Drawn(parts) => Cow::Borrowed(parts),
        }
    }

    /// Одинаковы ли схемы для читателя: рисунок следует из узлов.
    pub fn is_same(&self, other: &Self) -> bool {
        let pairs = self.nodes.iter().zip(&other.nodes);
        self.nodes.len() == other.nodes.len()
            && pairs
                .into_iter()
                .all(|(a, b)| a.text == b.text && a.level == b.level)
    }

    /// Схема после правки. Текст — узлы по строкам, уровень задаёт отступ
    /// табуляцией.
    pub fn changed(&self, change: &FigureChange) -> Result<Self, Phrase> {
        let known = FigureChange {
            text: change.text.clone(),
            fill: change.fill.clone(),
            geometry: change.geometry.clone(),
            ..FigureChange::default()
        };
        if known != *change {
            return Err(ONLY);
        }
        let mut next = self.clone();
        if change.fill.is_some() || change.geometry.is_some() {
            let DiagramLook::Own { kind, color } = &mut next.look else {
                return Err(FOREIGN);
            };
            if let Some(name) = &change.geometry {
                *kind = DiagramKind::parse(name).ok_or(KIND)?;
            }
            match &change.fill {
                Some(Fill::Solid(wanted)) => *color = wanted.clone(),
                Some(_) => return Err(ONLY),
                None => {}
            }
        }
        if let Some(text) = &change.text {
            next.set_outline(text)?;
        }
        Ok(next)
    }
}
