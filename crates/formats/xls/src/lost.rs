//! Что не удалось перенести.

use std::collections::BTreeSet;

use ro_i18n::Phrase;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Loss {
    /// Формула, вместо которой осталось её последнее значение.
    Formula,
    Outer,
    DataTable,
    Name,
    Rule,
    Validation,
    Pivot,
    Query,
    Scenario,
    ScenarioLayout,
    MacroSheet,
    ChartSheet,
    Chart,
    Control,
    Picture,
    Figure,
    Fill,
    Protection,
    Damaged,
}

#[derive(Debug, Default)]
pub struct Lost {
    kinds: BTreeSet<Loss>,
}

impl Lost {
    pub fn add(&mut self, loss: Loss) {
        self.kinds.insert(loss);
    }

    pub fn contains(&self, loss: Loss) -> bool {
        self.kinds.contains(&loss)
    }

    pub fn phrases(&self) -> Vec<Phrase> {
        self.kinds.iter().copied().map(phrase).collect()
    }
}

fn phrase(loss: Loss) -> Phrase {
    match loss {
        Loss::Formula => Phrase::new(
            "Вместо части формул остались их последние значения",
            "Some formulas were replaced with their last values",
        ),
        Loss::Outer => Phrase::new(
            "Ссылки на другие книги не перенесены, в ячейках остались значения",
            "Links to other workbooks were not carried over, the cells keep their values",
        ),
        Loss::DataTable => Phrase::new(
            "Таблицы данных «что если» перенесены значениями",
            "What-if data tables were carried over as values",
        ),
        Loss::Name => Phrase::new(
            "Имена с непонятными формулами не перенесены",
            "Defined names with unreadable formulas were not carried over",
        ),
        Loss::Rule => Phrase::new(
            "Часть правил условного форматирования не перенесена",
            "Some conditional formatting rules were not carried over",
        ),
        Loss::Validation => Phrase::new(
            "Часть проверок данных не перенесена",
            "Some data validation rules were not carried over",
        ),
        Loss::Pivot => Phrase::new(
            "Сводные таблицы перенесены значениями",
            "Pivot tables were carried over as values",
        ),
        Loss::Query => Phrase::new(
            "Подключения и запросы к внешним данным не перенесены",
            "External data connections and queries were not carried over",
        ),
        Loss::Scenario => Phrase::new(
            "Часть сценариев повреждена или выходит за пределы редактора и не перенесена",
            "Some scenarios are damaged or exceed editor limits and were not carried over",
        ),
        Loss::ScenarioLayout => Phrase::new(
            "Отдельные числовые форматы и диапазоны результатов для отчёта по сценариям не переносятся",
            "Custom scenario number formats and result ranges for scenario reports are not carried over",
        ),
        Loss::MacroSheet => Phrase::new(
            "Листы макросов и диалогов не перенесены",
            "Macro and dialog sheets were not carried over",
        ),
        Loss::ChartSheet => Phrase::new(
            "Листы с диаграммами стали обычными листами с диаграммой",
            "Chart sheets became ordinary sheets with a chart",
        ),
        Loss::Chart => Phrase::new(
            "Часть диаграмм не перенесена: их вид программа не поддерживает",
            "Some charts were not carried over: their type is not supported",
        ),
        Loss::Control => Phrase::new(
            "Элементы управления и внедрённые объекты не перенесены",
            "Controls and embedded objects were not carried over",
        ),
        Loss::Figure => Phrase::new(
            "Часть фигур не перенесена: они записаны в формате Excel 95",
            "Some shapes were not carried over: they are stored in the Excel 95 format",
        ),
        Loss::Picture => Phrase::new(
            "Часть рисунков не перенесена: их данные повреждены или неизвестны",
            "Some pictures were not carried over: their data is damaged or unknown",
        ),
        Loss::Fill => Phrase::new(
            "Заливка фигур рисунком заменена цветом",
            "Picture fills of shapes were replaced with a color",
        ),
        Loss::Protection => Phrase::new(
            "Защита окна или общей книги и особые разрешения для диапазонов не переносятся",
            "Window and shared workbook protection and range permissions are not carried over",
        ),
        Loss::Damaged => Phrase::new(
            "Часть данных повреждена и пропущена",
            "Some data is damaged and was skipped",
        ),
    }
}
