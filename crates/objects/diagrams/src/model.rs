//! Модель диаграммы: что нарисовано, но не где.

#[derive(Debug, Clone, PartialEq)]
pub enum Diagram {
    Flow(Flow),
    Sequence(Sequence),
    Pie(Pie),
}

/// Куда ведут связи блок-схемы.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Direction {
    #[default]
    Down,
    Up,
    Right,
    Left,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NodeShape {
    #[default]
    Box,
    Round,
    Stadium,
    Subroutine,
    Cylinder,
    Circle,
    DoubleCircle,
    Diamond,
    Hexagon,
    /// Наклон вправо и влево.
    Parallelogram,
    ParallelogramBack,
    /// Широкое основание снизу и сверху.
    Trapezoid,
    TrapezoidBack,
    Flag,
    /// Начало и конец схемы состояний.
    Start,
    Finish,
    /// Черта, на которой состояния расходятся и сходятся.
    Bar,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    pub id: String,
    pub label: String,
    pub shape: NodeShape,
    /// Группа, в которой лежит узел.
    pub group: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Stroke {
    #[default]
    Solid,
    Dotted,
    Thick,
    /// Связь влияет на места узлов, но не видна.
    Hidden,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum End {
    #[default]
    None,
    Arrow,
    /// Незакрашенная стрелка: сообщение без ожидания ответа.
    Open,
    Circle,
    Cross,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub from: usize,
    pub to: usize,
    pub label: String,
    pub stroke: Stroke,
    pub tail: End,
    pub head: End,
    /// Сколько рядов связь проходит самое меньшее.
    pub length: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub id: String,
    pub title: String,
    pub parent: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Flow {
    pub direction: Direction,
    pub nodes: Vec<Node>,
    pub links: Vec<Link>,
    pub groups: Vec<Group>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub from: usize,
    pub to: usize,
    pub text: String,
    pub is_dotted: bool,
    pub tail: End,
    pub head: End,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteSide {
    Left,
    Right,
    Over,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub side: NoteSide,
    pub from: usize,
    pub to: usize,
    pub text: String,
}

/// Рамка вокруг части сообщений.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    /// Слово из записи: `loop`, `alt`, `opt`.
    pub kind: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Message(Message),
    Note(Note),
    Open(Block),
    /// Следующая часть рамки с её условием.
    Next(String),
    Close,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Sequence {
    pub title: String,
    /// Подпись участника и признак человека.
    pub people: Vec<(String, bool)>,
    pub steps: Vec<Step>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Pie {
    pub title: String,
    /// Показывать ли сами числа.
    pub shows_values: bool,
    pub parts: Vec<(String, f64)>,
}
