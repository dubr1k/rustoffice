//! Операции, которые принимают CLI, MCP и предложения ИИ.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Formatting, RuleEdit, ShapeEffects, StyleSettings};

/// Версия контракта. Меняется только при несовместимых правках.
pub const SCHEMA_VERSION: &str = "1.0";

/// Как продолжить ряд ячеек.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Series {
    Auto,
    Copy,
    Linear,
    Growth,
    Days,
    Weekdays,
    Months,
    Years,
}

/// Отчёт по модели данных. Поля записаны как `Таблица[Столбец]`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReportPlan {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub columns: Vec<String>,
    pub values: Vec<PlanValue>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub filters: Vec<PlanFilter>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub without_totals: bool,
}

/// Мера модели или формула DAX с подписью.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanValue {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub formula: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanFilter {
    pub column: String,
    pub values: Vec<String>,
}

/// Какие границы диапазона меняются.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CellSides {
    #[default]
    All,
    Outline,
    Inside,
    Left,
    Right,
    Top,
    Bottom,
}

/// Вид линии границы. `None` убирает её.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CellLine {
    None,
    #[default]
    Thin,
    Medium,
    Thick,
    Dashed,
    Dotted,
    Hair,
    Double,
}

/// Что показывает перекрёстная ссылка DOCX.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReferenceShow {
    /// Текст цели целиком.
    Text,
    /// Слово и номер подписи.
    Label,
    Number,
    Page,
}

/// Вид списка DOCX.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ListKind {
    None,
    Bullets,
    Dashes,
    Checks,
    Numbers,
    Parentheses,
    Russian,
    Latin,
    Roman,
    Outline,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnnotationShape {
    Highlight,
    Rectangle,
    Note,
    Underline,
    Strikeout,
    /// Надпись поверх страницы.
    Text,
    /// Отметка: содержимое под ней удалит операция `redact`.
    Redaction,
}

/// Куда сдвинуть закладку.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BookmarkMove {
    Up,
    Down,
    Inside,
    Outside,
}

impl From<BookmarkMove> for ro_pdf::BookmarkStep {
    fn from(step: BookmarkMove) -> Self {
        match step {
            BookmarkMove::Up => Self::Up,
            BookmarkMove::Down => Self::Down,
            BookmarkMove::Inside => Self::Inside,
            BookmarkMove::Outside => Self::Outside,
        }
    }
}

/// Когда начинается эффект.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EffectStart {
    Click,
    With,
    After,
}

/// Чем эффект показывает текст.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextStep {
    Word,
    Letter,
}

/// Куда перенести фигуру среди слоёв.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LayerOrder {
    Front,
    Forward,
    Backward,
    Back,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecognizedWord {
    pub text: String,
    /// `x, y, ширина, высота` в пунктах от левого верхнего угла страницы.
    pub rect: [f32; 4],
    #[serde(default)]
    pub confidence: f32,
    #[serde(default)]
    pub line: u32,
}

/// Условие автофильтра на одном столбце.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FilterBy {
    /// Календарная группа. Без неё значения сравниваются целиком.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    pub column: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<String>,
    /// Вид условия вместо перечня значений.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// Вторая граница у `between`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value2: Option<String>,
    /// Второе сравнение, которое тоже должно выполняться.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub and: Option<FilterTest>,
    /// Второе сравнение, которого достаточно вместо первого.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub or: Option<FilterTest>,
}

/// Второе сравнение того же столбца.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FilterTest {
    pub when: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
}

/// Столбец сортировки.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SortBy {
    /// Буквы столбца листа: `B`.
    pub column: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub descending: bool,
}

/// Значение поля формы.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum FieldValue {
    /// Флажок включён или выключен.
    Flag(bool),
    Number(serde_json::Number),
    /// Текст, вариант списка или состояние переключателя.
    Text(String),
    /// Несколько вариантов списка.
    Many(Vec<String>),
}

/// Что остаётся разрешённым в документе с ограничением правки.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Restriction {
    ReadOnly,
    Comments,
    TrackedChanges,
    Forms,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Edit {
    /// Заменяет одно вхождение текста.
    ReplaceText {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<String>,
        find: String,
        with: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        occurrence: Option<usize>,
    },
    /// Заменяет весь текст объекта.
    SetText {
        at: String,
        text: String,
    },
    /// Добавляет абзацы или строки после указанного места.
    InsertAfter {
        at: String,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        style: Option<String>,
    },
    /// Удаляет абзац, строки, содержимое ячеек или пометку.
    Delete {
        at: String,
    },
    Format(Formatting),
    /// Назначает стиль абзацам, а символьный стиль — их тексту.
    SetStyle {
        at: String,
        style: String,
        /// Часть абзаца для символьного стиля.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        find: Option<String>,
    },
    /// Создаёт стиль DOCX.
    AddStyle(StyleSettings),
    /// Меняет свойства стиля и всех, кто на нём основан.
    EditStyle(StyleSettings),
    DeleteStyle {
        style: String,
    },
    /// Включает или убирает номера у стилей заголовков.
    NumberHeadings {
        enabled: bool,
    },
    /// Вид, уровень и нумерация списка DOCX.
    SetList {
        at: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        kind: Option<ListKind>,
        /// Уровень с единицы.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        level: Option<u8>,
        /// С какого номера начать нумерацию заново.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        start: Option<u32>,
        /// Продолжить предыдущий такой же список.
        #[serde(
            default,
            rename = "continue",
            skip_serializing_if = "std::ops::Not::not"
        )]
        continues: bool,
    },
    /// Назначает тексту абзаца адрес. Без `url` ссылка убирается.
    SetLink {
        at: String,
        /// Часть абзаца. Без неё меняется весь абзац.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        find: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        url: Option<String>,
        /// Подсказка под указателем, только в книге.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tip: Option<String>,
    },
    /// Ставит поле после `find` или в конец абзаца.
    InsertField {
        at: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        find: Option<String>,
        /// Код поля, как в Word: `DATE \\@ "dd.MM.yyyy"`.
        code: String,
    },
    /// Ставит перед абзацем оглавление или список подписей `label`.
    InsertContents {
        at: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        levels: Option<u8>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
    },
    /// Ставит подпись с номером под абзацем или над таблицей.
    InsertCaption {
        at: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        above: bool,
    },
    /// Ставит ссылку на абзац или закладку `to`.
    InsertReference {
        at: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        find: Option<String>,
        to: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        show: Option<ReferenceShow>,
    },
    /// Отмечает термин предметного указателя. Пустой `entry` снимает отметки.
    MarkIndexEntry {
        at: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        find: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        entry: Option<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        everywhere: bool,
    },
    /// Ставит перед абзацем предметный указатель.
    InsertIndex {
        at: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        columns: Option<u8>,
    },
    /// Ставит в текст элемент управления.
    InsertControl(Box<crate::ControlFields>),
    /// Меняет настройки элемента управления.
    SetControl(Box<crate::ControlFields>),
    /// Добавляет источник литературы или меняет его поля.
    SetSource(Box<crate::SourceFields>),
    /// Ставит ссылку на источник.
    InsertCitation {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        note: Option<crate::CitationNote>,
        at: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        find: Option<String>,
        source: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pages: Option<String>,
    },
    /// Ставит перед абзацем список литературы. Без `at` меняет только стиль.
    InsertBibliography {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cited_only: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        style: Option<crate::CitationStyle>,
    },
    /// Пересчитывает все поля документа.
    UpdateFields {},
    /// Отмечает закладкой часть абзаца. Без `at` закладка снимается.
    SetAnchor {
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        find: Option<String>,
    },
    /// Ставит знак сноски после `find` или в конец абзаца.
    AddFootnote {
        at: String,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        find: Option<String>,
        /// Концевая сноска вместо обычной.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        endnote: bool,
    },
    /// Меняет текст сноски. Без `text` сноска удаляется вместе со знаком.
    SetFootnote {
        /// Адрес из поля `notes`: `f2` или `e1`.
        note: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
    },
    /// Меняет формулу внутри абзаца.
    SetEquation {
        at: String,
        /// Строчная запись по правилам LaTeX.
        latex: String,
        /// Номер формулы в абзаце, если их несколько.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        number: Option<usize>,
    },
    /// Ставит новую формулу после `find` или в конец абзаца.
    InsertEquation {
        at: String,
        /// Строчная запись по правилам LaTeX.
        latex: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        find: Option<String>,
    },
    /// Включает или выключает запись исправлений.
    TrackChanges {
        enabled: bool,
        /// Подпись исправлений, которые сделают следующие правки запроса.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        author: Option<String>,
    },
    /// Ограничивает правку DOCX.
    Protect {
        mode: Restriction,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        password: Option<String>,
    },
    /// Снимает ограничение правки.
    Unprotect {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        password: Option<String>,
    },
    /// Защищает лист книги.
    ProtectSheet {
        at: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        allow: Option<Vec<crate::AllowedAction>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        password: Option<String>,
    },
    UnprotectSheet {
        at: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        password: Option<String>,
    },
    /// Подбирает число, при котором формула даёт нужный результат.
    GoalSeek {
        at: String,
        value: f64,
        input: String,
    },
    /// Сохраняет значения ячеек под именем.
    SetScenario {
        at: String,
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        values: Option<Vec<Vec<serde_json::Value>>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
    },
    ShowScenario {
        at: String,
        name: String,
    },
    RemoveScenario {
        at: String,
        name: String,
    },
    /// Добавляет лист со значениями и результатами всех сценариев.
    ScenarioReport {
        at: String,
        results: Vec<String>,
    },
    /// Преобразует весь диапазон и записывает значения на отдельный лист.
    TransformRange {
        at: String,
        name: String,
        plan: Box<ro_sheets::Transform>,
    },
    /// Создаёт запрос Power Query или заменяет его текст.
    SetQuery {
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
        /// Таблица или имя книги, которые запрос прочитает.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        over: Option<String>,
    },
    RenameQuery {
        at: String,
        name: String,
    },
    RemoveQuery {
        at: String,
    },
    /// Вычисляет запрос и загружает ответ таблицей. Файлы из `files` читает
    /// тот, кто принимает запрос.
    LoadQuery {
        at: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sheet: Option<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        files: Vec<String>,
        #[serde(skip)]
        inputs: Vec<crate::QueryInput>,
    },
    RefreshQueries {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        files: Vec<String>,
        #[serde(skip)]
        inputs: Vec<crate::QueryInput>,
    },
    /// Таблица модели данных. Источник ровно один.
    SetModelTable {
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sheet: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        query: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        formula: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        date_column: Option<String>,
    },
    /// Переносит модель Power Pivot этой книги в модель RustOffice.
    UsePowerPivot {},
    RemoveModelTable {
        at: String,
    },
    /// Вычисляемый столбец. Без формулы удаляется.
    SetModelColumn {
        at: String,
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        formula: Option<String>,
        /// Столбец, по которому идёт порядок. Пусто — обычный порядок.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sort_by: Option<String>,
    },
    SetMeasure {
        at: String,
        name: String,
        formula: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        format: Option<String>,
    },
    RemoveMeasure {
        at: String,
    },
    /// Цель и пороги показателя KPI. Пороги в процентах от цели.
    SetKpi {
        at: String,
        goal: String,
        low: u32,
        high: u32,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        lower_is_better: bool,
    },
    RemoveKpi {
        at: String,
    },
    SetRelation {
        from: String,
        to: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        inactive: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        both_ways: bool,
    },
    RemoveRelation {
        from: String,
        to: String,
    },
    /// Сводный отчёт по модели на новом листе.
    ModelReport {
        name: String,
        plan: Box<ReportPlan>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        files: Vec<String>,
        #[serde(skip)]
        inputs: Vec<crate::QueryInput>,
    },
    /// Пересчёт отчётов и функций CUBE по свежим данным модели.
    RefreshModel {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        files: Vec<String>,
        #[serde(skip)]
        inputs: Vec<crate::QueryInput>,
    },
    /// Ответ DAX на новом листе.
    LoadDax {
        name: String,
        text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        files: Vec<String>,
        #[serde(skip)]
        inputs: Vec<crate::QueryInput>,
    },
    /// Вставляет диапазон другой книги. Файл читает тот, кто принимает запрос.
    ImportCells {
        at: String,
        workbook: String,
        source_revision: String,
        from: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        linked: bool,
        #[serde(skip)]
        source: Option<ro_sheets::SourceBook>,
    },
    /// Обновляет сохранённые значения связи с другой книгой.
    UpdateLink {
        at: String,
        workbook: String,
        source_revision: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        relink: bool,
        #[serde(skip)]
        source: Option<ro_sheets::SourceBook>,
    },
    BreakLink {
        at: String,
    },
    /// Запрещает менять состав и имена листов.
    ProtectStructure {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        password: Option<String>,
    },
    UnprotectStructure {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        password: Option<String>,
    },
    /// Решает исправления. Без отбора — все исправления документа.
    ResolveRevision {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        /// Абзацы, в которых решают исправления.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        author: Option<String>,
        accept: bool,
    },
    /// Записывает значения начиная с левой верхней ячейки.
    SetCells {
        at: String,
        values: Vec<Vec<Value>>,
        /// Распознавать строки так, как если бы их набрали с клавиатуры.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        interpret: bool,
    },
    /// Копирует ячейку на диапазон, сдвигая относительные ссылки.
    Fill {
        from: String,
        to: String,
        /// Продолжить ряд вместо копирования.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        series: Option<Series>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        step: Option<f64>,
    },
    SetName {
        name: String,
        formula: String,
    },
    /// Вставляет пустые строки на место названных. Прежние сдвигаются вниз.
    InsertRows {
        at: String,
    },
    DeleteRows {
        at: String,
    },
    /// Вставляет пустые столбцы на место названных. Прежние сдвигаются вправо.
    InsertColumns {
        at: String,
    },
    DeleteColumns {
        at: String,
    },
    /// Сортирует строки диапазона. Первый ключ главный.
    Sort {
        at: String,
        keys: Vec<SortBy>,
        /// Первая строка диапазона — заголовки, она остаётся на месте.
        header: bool,
    },
    /// Отбор по одному значению. Первая строка остаётся заголовком.
    Filter {
        at: String,
        column: String,
        value: String,
    },
    FilterValues {
        at: String,
        criteria: Vec<FilterBy>,
    },
    ClearFilter {
        at: String,
    },
    /// Добавляет пустой лист.
    AddSheet {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        /// После какого листа. Без имени — в конец.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after: Option<String>,
    },
    /// Копирует лист и ставит копию сразу за ним.
    CopySheet {
        at: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
    },
    DeleteSheet {
        at: String,
    },
    /// Переносит лист на место с этим номером, считая и скрытые листы.
    MoveSheet {
        at: String,
        to: usize,
    },
    RenameSheet {
        at: String,
        name: String,
    },
    /// Ширина столбцов и высота строк в пунктах.
    SetSize {
        at: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        width: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        height: Option<f64>,
    },
    Recalculate {
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        all: bool,
    },
    /// Положение фигуры в пунктах.
    SetFrame {
        at: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        x: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        y: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        width: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        height: Option<f64>,
        /// Градусы по часовой стрелке.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rotation: Option<f64>,
    },
    SetHidden {
        at: String,
        hidden: bool,
    },
    /// Закрепляет первые строки и столбцы листа. Нули снимают закрепление.
    FreezePanes {
        at: String,
        #[serde(default)]
        rows: u32,
        #[serde(default)]
        columns: u32,
    },
    /// Добавляет слайд с заполнителями макета.
    AddSlide {
        /// После какого слайда. Без адреса — в конец.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after: Option<String>,
        /// Название или вид макета.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        layout: Option<String>,
        /// Заголовок нового слайда.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        /// Текст нового слайда. Новая строка — новый абзац.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
    },
    /// Копирует слайд или фигуру.
    Duplicate {
        at: String,
    },
    /// Переносит слайд на место с этим номером.
    MoveSlide {
        at: String,
        to: usize,
        /// Секция, в пределах которой остаётся место.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        section: Option<String>,
    },
    /// Собирает слайды в исходном порядке перед промежутком с номером gap.
    TransferSlides {
        slides: Vec<String>,
        gap: usize,
        copy: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        section: Option<String>,
    },
    /// Копирует выбранные слайды и их секции из другой презентации.
    ImportSlides {
        presentation: String,
        source_revision: String,
        slides: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after: Option<String>,
        #[serde(skip)]
        clip: Option<Box<ro_slides::Clip>>,
    },
    /// Добавляет макет с заголовком и колонтитулами образца за макетом `at`
    /// или в конец макетов образца `at`.
    AddLayout {
        at: String,
        name: String,
    },
    RenameLayout {
        at: String,
        name: String,
    },
    /// Кладёт на макет заполнитель. Без `rect` место задаёт образец.
    AddPlaceholder {
        at: String,
        holder: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rect: Option<[f64; 4]>,
    },
    /// Начинает секцию с указанного слайда.
    AddSection {
        at: String,
        name: String,
    },
    RenameSection {
        at: String,
        name: String,
    },
    /// Переносит секцию вместе со слайдами.
    MoveSection {
        at: String,
        to: usize,
    },
    /// Убирает секцию, слайды остаются.
    DeleteSection {
        at: String,
    },
    /// Произвольный показ: слайды в своём порядке, возможно с повторами.
    AddCustomShow {
        name: String,
        slides: Vec<String>,
    },
    ChangeCustomShow {
        at: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        slides: Option<Vec<String>>,
    },
    /// Убирает показ, слайды остаются.
    DeleteCustomShow {
        at: String,
    },
    /// Настройка показа. Не указанное сохраняется.
    SetShowOptions {
        #[serde(default, rename = "loop", skip_serializing_if = "Option::is_none")]
        loops: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        use_timings: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        play_voice: Option<bool>,
        /// Адрес произвольного показа или `all`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        show: Option<String>,
    },
    /// Меняет место фигуры среди слоёв.
    SetLayer {
        at: String,
        order: LayerOrder,
    },
    /// Кладёт на слайд фигуру или надпись.
    AddShape {
        at: String,
        /// Имя фигуры DrawingML, `text` для надписи или `arrow` для стрелки.
        shape: String,
        rect: [f64; 4],
        #[serde(default, skip_serializing_if = "String::is_empty")]
        text: String,
    },
    /// Кладёт на слайд таблицу с готовыми значениями.
    AddTable {
        at: String,
        values: Vec<Vec<Value>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rect: Option<[f64; 4]>,
    },
    /// Меняет форму, заливку, линию или тень фигуры.
    SetLook {
        at: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        shape: Option<String>,
        /// `#RRGGBB`, имя цвета темы или `none`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fill: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        line: Option<String>,
        /// Толщина линии в пунктах.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        width: Option<f64>,
        /// Штрихи линии.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        dash: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        shadow: Option<bool>,
    },
    /// Меняет эффекты и объём фигуры.
    SetShapeEffects(ShapeEffects),
    SetLayout {
        at: String,
        layout: String,
    },
    /// Фон слайда. `none` возвращает фон макета.
    SetBackground {
        at: String,
        fill: String,
    },
    /// Эффект фигуры. Без варианта и времени берутся обычные.
    AddEffect {
        at: String,
        effect: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        option: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        start: Option<EffectStart>,
        /// Секунды.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        duration: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        delay: Option<f64>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        by_paragraph: bool,
        /// Текст идёт по словам или по буквам.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by_text: Option<TextStep>,
        /// Секунды между соседними словами или буквами.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        interval: Option<f64>,
        /// Фигура, щелчок по которой запускает эффект.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        trigger: Option<String>,
        /// Точки своего пути в пунктах от середины фигуры.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        path: Vec<[f64; 2]>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        smooth: bool,
    },
    /// Убирает эффекты фигуры или всего слайда.
    ClearEffects {
        at: String,
    },
    /// Переход к слайду. `none` убирает его.
    SetTransition {
        at: String,
        transition: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        option: Option<String>,
        /// Секунды.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        duration: Option<f64>,
        /// Через сколько секунд слайд сменится сам.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on_click: Option<bool>,
    },
    /// Готовая тема: цвета и шрифты всех слайдов того же образца.
    SetTheme {
        at: String,
        theme: String,
    },
    SetNotes {
        at: String,
        text: String,
    },
    /// Начинает обсуждение слайда, фигуры или текста.
    AddComment {
        at: String,
        /// Часть абзаца Writer, о которой идёт речь.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        find: Option<String>,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        author: Option<String>,
    },
    ReplyComment {
        at: String,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        author: Option<String>,
    },
    ResolveComment {
        at: String,
        resolved: bool,
    },
    InsertGfmTable {
        at: String,
        rows: usize,
        columns: usize,
    },
    SetGfmCell {
        at: String,
        row: usize,
        column: usize,
        text: String,
    },
    InsertGfmRow {
        at: String,
        row: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        before: Option<bool>,
    },
    DeleteGfmRow {
        at: String,
        row: usize,
    },
    InsertGfmColumn {
        at: String,
        column: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        before: Option<bool>,
    },
    DeleteGfmColumn {
        at: String,
        column: usize,
    },
    AlignGfmColumn {
        at: String,
        column: usize,
        alignment: String,
    },
    SetTask {
        at: String,
        done: bool,
    },
    /// Сведения о файле: название, автор и другие.
    SetProperties(crate::PropertyEdit),
    /// Записывает код VBA. Без `lines` — весь модуль, которого может ещё не
    /// быть.
    SetMacro {
        module: String,
        code: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        lines: Option<String>,
        /// Вид нового модуля.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        kind: Option<String>,
    },
    RenameMacro {
        module: String,
        name: String,
    },
    /// Удаляет модуль, а `*` — весь проект.
    DeleteMacro {
        module: String,
    },
    /// Удаляет скрытые данные перечисленных видов.
    RemoveHidden {
        what: Vec<String>,
    },
    Annotate {
        page: usize,
        shape: AnnotationShape,
        rect: [f32; 4],
        text: String,
        #[serde(default)]
        author: String,
        /// `#RRGGBB`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<String>,
        /// Кегль надписи.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        size: Option<f32>,
    },
    /// Безвозвратно удаляет область страницы PDF. Без страницы и области
    /// удаляет содержимое под отметками, которые уже стоят.
    Redact {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        page: Option<usize>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rect: Option<[f32; 4]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        matching_lines: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        white_fill: Option<bool>,
    },
    /// Рисует на странице PDF линии через точки.
    Draw {
        page: usize,
        strokes: Vec<Vec<[f32; 2]>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        width: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        opacity: Option<u8>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<String>,
        #[serde(default)]
        text: String,
        #[serde(default)]
        author: String,
    },
    /// Меняет вид и место пометки PDF или заменяет изображение.
    SetAnnotation {
        at: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        size: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rect: Option<[f32; 4]>,
        /// Путь к новому изображению. Файл читает тот, кто принимает запрос.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        image: Option<String>,
        #[serde(skip)]
        picture: Option<ro_pdf::Picture>,
    },
    /// Меняет единым абзацем несколько соседних строк PDF, начиная с at.
    SetParagraph {
        at: String,
        lines: usize,
        #[serde(default)]
        column: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        next_column: Option<String>,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        width: Option<f32>,
        #[serde(default)]
        font: ro_pdf::ParagraphFont,
    },
    /// Меняет место и вид строки или изображения самой страницы PDF.
    SetContent {
        at: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        size: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rect: Option<[f32; 4]>,
        /// Путь к новому изображению. Файл читает тот, кто принимает запрос.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        image: Option<String>,
        #[serde(skip)]
        picture: Option<ro_pdf::Picture>,
    },
    /// Правит колонтитул Writer обычными операциями. Адреса внутри него
    /// свои: `p1` — его первый абзац.
    EditBand {
        /// `footer` или `p5/footer` для раздела с абзацем p5.
        at: String,
        edits: Vec<Edit>,
    },
    /// Ставит номер страницы в конец абзаца колонтитула.
    AddPageNumber {
        at: String,
        /// Число страниц вместо номера.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        total: bool,
    },
    /// Заполняет поле формы PDF или элемент управления DOCX. Пустое значение
    /// очищает его.
    FillField {
        /// Номер `f3` или полное имя поля PDF, адрес `control:1`, тег или
        /// название элемента DOCX.
        at: String,
        value: FieldValue,
    },
    /// Область перехода на сайт или страницу этого же PDF.
    AddPdfLink {
        page: usize,
        rect: [f32; 4],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        url: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to_page: Option<usize>,
    },
    /// Меняет область или цель ссылки PDF по адресу из read.
    SetPdfLink {
        at: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rect: Option<[f32; 4]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        url: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to_page: Option<usize>,
    },
    /// Добавляет видимые колонтитулы в PDF. Метки дерева страниц не меняются.
    AddPageLabels {
        at: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        renumber: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        top: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        align: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        edge_margin: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        side_margin: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        start: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        digits: Option<u8>,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        prefix: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        suffix: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        numbering: Option<String>,
    },
    /// Поворачивает страницы PDF по часовой стрелке.
    RotatePage {
        at: String,
        degrees: u16,
    },
    /// Переставляет страницы PDF: первая из них получает номер `to`.
    MovePage {
        at: String,
        to: usize,
    },
    /// Оставляет только названные страницы PDF в названном порядке.
    KeepPages {
        pages: Vec<usize>,
    },
    /// Вставляет копии выбранных страниц PDF после последней из них.
    DuplicatePages {
        pages: Vec<usize>,
    },
    /// Вставляет пустую страницу PDF под номером `to` или в конец.
    AddPage {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<usize>,
        /// Ширина и высота в пунктах.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        size: Option<[f32; 2]>,
    },
    /// Добавляет закладку PDF на страницу `page`: внутрь `parent`, следом за
    /// `after` или в конец списка.
    AddBookmark {
        text: String,
        page: usize,
        /// Высота на странице в пунктах от её верхнего края.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        y: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent: Option<String>,
    },
    /// Направляет закладку PDF на другое место.
    SetBookmark {
        at: String,
        page: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        y: Option<f32>,
    },
    /// Сдвигает закладку PDF вместе с вложенными.
    MoveBookmark {
        at: String,
        to: BookmarkMove,
    },
    /// Вставляет страницы другого файла PDF. Файл читает тот, кто принимает
    /// запрос.
    ImportPages {
        document: String,
        source_revision: String,
        /// Без списка вставляются все страницы.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pages: Option<Vec<usize>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<usize>,
        #[serde(skip)]
        source: Option<std::sync::Arc<ro_pdf::Import>>,
    },
    /// Вставляет рисунок в конец абзаца Writer.
    InsertPicture {
        at: String,
        image: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        text: String,
        #[serde(skip)]
        picture: Option<ro_pdf::Picture>,
    },
    /// Меняет файл внутри существующей рамки, сохраняя описание рисунка.
    ReplacePicture {
        at: String,
        image: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        occurrence: Option<usize>,
        #[serde(default)]
        fit: ro_writer::shapes::PictureFit,
        #[serde(skip)]
        picture: Option<ro_pdf::Picture>,
    },
    /// Переносит рисунок листа, меняет его размер и описание.
    SetPicture {
        at: String,
        /// Ячейка под левым верхним углом.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        width: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        height: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
    },
    /// Кладёт на лист фигуру или надпись.
    InsertShape(Box<crate::ShapeFields>),
    /// Меняет вид, текст и место фигуры.
    SetShape(Box<crate::ShapeFields>),
    /// Диаграмма по данным листа.
    InsertChart(Box<crate::ChartFields>),
    /// Меняет данные, вид и место диаграммы.
    SetChart(Box<crate::ChartFields>),
    /// Кладёт на страницу PNG или JPEG из файла.
    AddImage {
        page: usize,
        /// Путь к изображению. Файл читает тот, кто принимает запрос: у этого
        /// пакета нет доступа к диску.
        image: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rect: Option<[f32; 4]>,
        /// Описание изображения для программ экранного доступа.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        text: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        author: String,
        #[serde(skip)]
        picture: Option<ro_pdf::Picture>,
    },
    /// Правило условного форматирования XLSX.
    ConditionalFormat(Box<RuleEdit>),
    /// Проверка данных XLSX.
    SetValidation(Box<crate::ValidationEdit>),
    /// Параметры печати листа XLSX.
    SetPrint(Box<crate::PrintEdit>),
    /// Делает из ячеек таблицу Excel. Одна ячейка означает область вокруг неё.
    CreateTable {
        at: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        /// Есть ли в первой строке заголовки.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        header: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        style: Option<String>,
    },
    /// Меняет имя, область, итоги и вид таблицы Excel.
    SetTable(Box<crate::TableSettings>),
    /// Превращает таблицу Excel в обычные ячейки.
    RemoveTable {
        at: String,
    },
    /// Строит сводную таблицу.
    CreatePivot(Box<crate::PivotFields>),
    /// Меняет поля, значения и вид сводной таблицы.
    SetPivot(Box<crate::PivotSettings>),
    /// Перечитывает источник сводных таблиц.
    RefreshPivots {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<String>,
    },
    /// Ставит срез по полю сводной.
    CreateSlicer(Box<crate::SlicerFields>),
    /// Меняет отбор, связи, вид и место среза.
    SetSlicer(Box<crate::SlicerSettings>),
    /// Удаляет сводную таблицу вместе с её ячейками.
    RemovePivot {
        at: String,
    },
    /// Снимает проверку данных с диапазона или листа.
    RemoveValidation {
        at: String,
    },
    /// Удаляет правило листа или снимает все правила с диапазона.
    RemoveConditionalFormat {
        at: String,
        /// Номер правила листа с единицы.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rule: Option<usize>,
    },
    /// Границы диапазона XLSX.
    SetBorders {
        at: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sides: Option<CellSides>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        line: Option<CellLine>,
        /// `#RRGGBB`, без поля — автоматический.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<String>,
    },
    AlignTableCells {
        at: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<String>,
        horizontal: crate::TextAlign,
        vertical: crate::CellAlign,
    },
    /// Одна сторона или все границы простой таблицы DOCX.
    SetTableBorders {
        at: String,
        visible: bool,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "border_name"
        )]
        side: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        width_pt: Option<f64>,
    },
    /// Повторяет первые `rows` строк таблицы DOCX на каждой странице.
    SetHeaderRows {
        at: String,
        rows: u32,
    },
    /// Объединяет ячейки таблицы DOCX или слайда от `at` до `to`.
    MergeCells {
        at: String,
        to: String,
        /// Разрешает удалить данные всех ячеек XLSX, кроме первой.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        discard: bool,
    },
    SplitCell {
        at: String,
    },
    /// Кладёт на слайд звук или видео. Файл читает тот, кто принимает запрос.
    AddMedia {
        at: String,
        media: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rect: Option<[f64; 4]>,
        /// Описание для программ чтения с экрана.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        text: String,
        #[serde(skip)]
        recording: Option<ro_slides::Recording>,
    },
    /// Распознаёт область страницы, без области — все сканы страницы, без
    /// страницы — все сканы документа. Выполняется службой OCR до правки.
    Recognize {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        page: Option<usize>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rect: Option<[f32; 4]>,
        /// Языки Tesseract, например rus+eng, либо auto для выбора по области.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        languages: Option<String>,
        /// Прочитанные слои и страницы с нуля.
        #[serde(skip)]
        layers: Vec<(usize, ro_pdf::OcrLayer)>,
    },
    /// Добавляет уже распознанный и проверенный текст.
    AddTextLayer {
        page: usize,
        rect: [f32; 4],
        #[serde(default)]
        language: String,
        words: Vec<RecognizedWord>,
    },
}

impl Edit {
    /// Имя операции в запросах.
    pub fn name(&self) -> &'static str {
        match self {
            Self::ReplaceText { .. } => "replace_text",
            Self::SetParagraph { .. } => "set_paragraph",
            Self::SetText { .. } => "set_text",
            Self::InsertAfter { .. } => "insert_after",
            Self::Delete { .. } => "delete",
            Self::Format(_) => "format",
            Self::SetStyle { .. } => "set_style",
            Self::AddStyle(_) => "add_style",
            Self::EditStyle(_) => "edit_style",
            Self::DeleteStyle { .. } => "delete_style",
            Self::NumberHeadings { .. } => "number_headings",
            Self::SetList { .. } => "set_list",
            Self::SetLink { .. } => "set_link",
            Self::InsertField { .. } => "insert_field",
            Self::InsertContents { .. } => "insert_contents",
            Self::InsertCaption { .. } => "insert_caption",
            Self::InsertReference { .. } => "insert_reference",
            Self::MarkIndexEntry { .. } => "mark_index_entry",
            Self::InsertIndex { .. } => "insert_index",
            Self::InsertControl(_) => "insert_control",
            Self::SetControl(_) => "set_control",
            Self::SetSource(_) => "set_source",
            Self::InsertCitation { .. } => "insert_citation",
            Self::InsertBibliography { .. } => "insert_bibliography",
            Self::UpdateFields {} => "update_fields",
            Self::SetAnchor { .. } => "set_anchor",
            Self::AddFootnote { .. } => "add_footnote",
            Self::SetFootnote { .. } => "set_footnote",
            Self::SetEquation { .. } => "set_equation",
            Self::InsertEquation { .. } => "insert_equation",
            Self::TrackChanges { .. } => "track_changes",
            Self::Protect { .. } => "protect",
            Self::Unprotect { .. } => "unprotect",
            Self::GoalSeek { .. } => "goal_seek",
            Self::SetQuery { .. } => "set_query",
            Self::RenameQuery { .. } => "rename_query",
            Self::RemoveQuery { .. } => "remove_query",
            Self::LoadQuery { .. } => "load_query",
            Self::RefreshQueries { .. } => "refresh_queries",
            Self::SetModelTable { .. } => "set_model_table",
            Self::UsePowerPivot {} => "use_power_pivot",
            Self::RemoveModelTable { .. } => "remove_model_table",
            Self::SetModelColumn { .. } => "set_model_column",
            Self::SetMeasure { .. } => "set_measure",
            Self::RemoveMeasure { .. } => "remove_measure",
            Self::SetKpi { .. } => "set_kpi",
            Self::RemoveKpi { .. } => "remove_kpi",
            Self::SetRelation { .. } => "set_relation",
            Self::RemoveRelation { .. } => "remove_relation",
            Self::ModelReport { .. } => "model_report",
            Self::RefreshModel { .. } => "refresh_model",
            Self::LoadDax { .. } => "load_dax",
            Self::ImportCells { .. } => "import_cells",
            Self::UpdateLink { .. } => "update_link",
            Self::BreakLink { .. } => "break_link",
            Self::SetScenario { .. } => "set_scenario",
            Self::ShowScenario { .. } => "show_scenario",
            Self::RemoveScenario { .. } => "remove_scenario",
            Self::ScenarioReport { .. } => "scenario_report",
            Self::TransformRange { .. } => "transform_range",
            Self::ProtectSheet { .. } => "protect_sheet",
            Self::UnprotectSheet { .. } => "unprotect_sheet",
            Self::ProtectStructure { .. } => "protect_structure",
            Self::UnprotectStructure { .. } => "unprotect_structure",
            Self::ResolveRevision { .. } => "resolve_revision",
            Self::SetCells { .. } => "set_cells",
            Self::Fill { .. } => "fill",
            Self::SetName { .. } => "set_name",
            Self::InsertRows { .. } => "insert_rows",
            Self::DeleteRows { .. } => "delete_rows",
            Self::InsertColumns { .. } => "insert_columns",
            Self::DeleteColumns { .. } => "delete_columns",
            Self::Sort { .. } => "sort",
            Self::Filter { .. } => "filter",
            Self::FilterValues { .. } => "filter_values",
            Self::ClearFilter { .. } => "clear_filter",
            Self::AddSheet { .. } => "add_sheet",
            Self::CopySheet { .. } => "copy_sheet",
            Self::DeleteSheet { .. } => "delete_sheet",
            Self::MoveSheet { .. } => "move_sheet",
            Self::RenameSheet { .. } => "rename_sheet",
            Self::SetSize { .. } => "set_size",
            Self::Recalculate { .. } => "recalculate",
            Self::SetFrame { .. } => "set_frame",
            Self::SetHidden { .. } => "set_hidden",
            Self::FreezePanes { .. } => "freeze_panes",
            Self::AddSlide { .. } => "add_slide",
            Self::Duplicate { .. } => "duplicate",
            Self::MoveSlide { .. } => "move_slide",
            Self::TransferSlides { .. } => "transfer_slides",
            Self::ImportSlides { .. } => "import_slides",
            Self::AddSection { .. } => "add_section",
            Self::RenameSection { .. } => "rename_section",
            Self::AddLayout { .. } => "add_layout",
            Self::RenameLayout { .. } => "rename_layout",
            Self::AddPlaceholder { .. } => "add_placeholder",
            Self::MoveSection { .. } => "move_section",
            Self::DeleteSection { .. } => "delete_section",
            Self::AddCustomShow { .. } => "add_custom_show",
            Self::ChangeCustomShow { .. } => "change_custom_show",
            Self::DeleteCustomShow { .. } => "delete_custom_show",
            Self::SetShowOptions { .. } => "set_show_options",
            Self::SetLayer { .. } => "set_layer",
            Self::AddShape { .. } => "add_shape",
            Self::AddTable { .. } => "add_table",
            Self::SetLook { .. } => "set_look",
            Self::SetShapeEffects(_) => "set_shape_effects",
            Self::SetLayout { .. } => "set_layout",
            Self::SetBackground { .. } => "set_background",
            Self::AddEffect { .. } => "add_effect",
            Self::ClearEffects { .. } => "clear_effects",
            Self::SetTransition { .. } => "set_transition",
            Self::SetTheme { .. } => "set_theme",
            Self::SetNotes { .. } => "set_notes",
            Self::AddComment { .. } => "add_comment",
            Self::ReplyComment { .. } => "reply_comment",
            Self::ResolveComment { .. } => "resolve_comment",
            Self::SetGfmCell { .. } => "set_gfm_cell",
            Self::InsertGfmTable { .. } => "insert_gfm_table",
            Self::InsertGfmRow { .. } => "insert_gfm_row",
            Self::DeleteGfmRow { .. } => "delete_gfm_row",
            Self::InsertGfmColumn { .. } => "insert_gfm_column",
            Self::DeleteGfmColumn { .. } => "delete_gfm_column",
            Self::AlignGfmColumn { .. } => "align_gfm_column",
            Self::SetTask { .. } => "set_task",
            Self::SetProperties(_) => "set_properties",
            Self::SetMacro { .. } => "set_macro",
            Self::RenameMacro { .. } => "rename_macro",
            Self::DeleteMacro { .. } => "delete_macro",
            Self::RemoveHidden { .. } => "remove_hidden",
            Self::Annotate { .. } => "annotate",
            Self::Redact { .. } => "redact",
            Self::Draw { .. } => "draw",
            Self::SetAnnotation { .. } => "set_annotation",
            Self::SetContent { .. } => "set_content",
            Self::EditBand { .. } => "edit_band",
            Self::AddPageNumber { .. } => "add_page_number",
            Self::FillField { .. } => "fill_field",
            Self::AddPdfLink { .. } => "add_pdf_link",
            Self::SetPdfLink { .. } => "set_pdf_link",
            Self::AddPageLabels { .. } => "add_page_labels",
            Self::RotatePage { .. } => "rotate_page",
            Self::MovePage { .. } => "move_page",
            Self::KeepPages { .. } => "keep_pages",
            Self::DuplicatePages { .. } => "duplicate_pages",
            Self::AddPage { .. } => "add_page",
            Self::ImportPages { .. } => "import_pages",
            Self::AddBookmark { .. } => "add_bookmark",
            Self::SetBookmark { .. } => "set_bookmark",
            Self::MoveBookmark { .. } => "move_bookmark",
            Self::ReplacePicture { .. } => "replace_picture",
            Self::InsertPicture { .. } => "insert_picture",
            Self::SetPicture { .. } => "set_picture",
            Self::InsertShape(_) => "insert_shape",
            Self::SetShape(_) => "set_shape",
            Self::InsertChart(_) => "insert_chart",
            Self::SetChart(_) => "set_chart",
            Self::AddImage { .. } => "add_image",
            Self::AddMedia { .. } => "add_media",
            Self::ConditionalFormat(_) => "conditional_format",
            Self::SetValidation(_) => "set_validation",
            Self::SetPrint(_) => "set_print",
            Self::CreateTable { .. } => "create_table",
            Self::SetTable(_) => "set_table",
            Self::RemoveTable { .. } => "remove_table",
            Self::CreatePivot(_) => "create_pivot",
            Self::SetPivot(_) => "set_pivot",
            Self::RefreshPivots { .. } => "refresh_pivots",
            Self::RemovePivot { .. } => "remove_pivot",
            Self::CreateSlicer(_) => "create_slicer",
            Self::SetSlicer(_) => "set_slicer",
            Self::RemoveValidation { .. } => "remove_validation",
            Self::RemoveConditionalFormat { .. } => "remove_conditional_format",
            Self::SetBorders { .. } => "set_borders",
            Self::AlignTableCells { .. } => "align_table_cells",
            Self::SetTableBorders { .. } => "set_table_borders",
            Self::SetHeaderRows { .. } => "set_header_rows",
            Self::MergeCells { .. } => "merge_cells",
            Self::SplitCell { .. } => "split_cell",
            Self::Recognize { .. } => "recognize",
            Self::AddTextLayer { .. } => "add_text_layer",
        }
    }
}

pub(crate) const BORDER_SIDES: [&str; 6] =
    ["top", "left", "bottom", "right", "inside_h", "inside_v"];

// Пропуск поля означает всю таблицу. Явный null не должен расширять область правки.
fn border_name<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Option<String>, D::Error> {
    String::deserialize(input).map(Some)
}
