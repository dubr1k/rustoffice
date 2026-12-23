//! Что не удалось перенести из одного формата в другой.

use std::collections::{BTreeSet, HashSet};

use ro_calc::Cell;
use ro_i18n::Phrase;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Loss {
    /// Формула, вместо которой осталось её последнее значение.
    Formula,
    Name,
    Rule,
    /// Оформление правил, которое появилось в Excel 2010.
    RuleDetail,
    Validation,
    ColumnFormula,
    Pivot,
    Query,
    Slicer,
    Sparkline,
    Control,
    MacroSheet,
    Scenario,
    CustomView,
    RichValue,
    Revisions,
    Signature,
    Outer,
    Other,
}

/// Потери по видам и ячейки, где вместо формулы осталось значение.
#[derive(Debug, Default)]
pub struct Lost {
    kinds: BTreeSet<Loss>,
    pub cells: HashSet<(usize, Cell)>,
}

impl Lost {
    pub fn add(&mut self, loss: Loss) {
        self.kinds.insert(loss);
    }

    pub fn formula(&mut self, sheet: usize, cell: Cell) {
        self.cells.insert((sheet, cell));
        self.add(Loss::Formula);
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
        Loss::Name => Phrase::new(
            "Имена с непонятными формулами не перенесены",
            "Defined names with unreadable formulas were not carried over",
        ),
        Loss::Rule => Phrase::new(
            "Часть правил условного форматирования не перенесена",
            "Some conditional formatting rules were not carried over",
        ),
        Loss::RuleDetail => Phrase::new(
            "Гистограммы и значки правил показаны в виде Excel 2007",
            "Data bars and icon sets are shown the Excel 2007 way",
        ),
        Loss::Validation => Phrase::new(
            "Часть проверок данных не перенесена",
            "Some data validation rules were not carried over",
        ),
        Loss::ColumnFormula => Phrase::new(
            "Часть столбцов таблиц осталась без общей формулы",
            "Some table columns lost their shared formula",
        ),
        Loss::Pivot => Phrase::new(
            "Сводные таблицы стали обычными ячейками",
            "Pivot tables became ordinary cells",
        ),
        Loss::Query => Phrase::new(
            "Подключения и запросы к внешним данным не перенесены",
            "External data connections and queries were not carried over",
        ),
        Loss::Slicer => Phrase::new("Срезы не перенесены", "Slicers were not carried over"),
        Loss::Sparkline => Phrase::new(
            "Спарклайны не перенесены",
            "Sparklines were not carried over",
        ),
        Loss::Control => Phrase::new(
            "Элементы управления и внедрённые объекты не перенесены",
            "Controls and embedded objects were not carried over",
        ),
        Loss::MacroSheet => Phrase::new(
            "Листы макросов и диалогов показаны пустыми",
            "Macro and dialog sheets are shown empty",
        ),
        Loss::Scenario => Phrase::new("Сценарии не перенесены", "Scenarios were not carried over"),
        Loss::CustomView => Phrase::new(
            "Представления книги не перенесены",
            "Custom views were not carried over",
        ),
        Loss::RichValue => Phrase::new(
            "У ячеек со связанными данными остался только показанный текст",
            "Cells with linked data kept only the displayed text",
        ),
        Loss::Revisions => Phrase::new(
            "Журнал правок книги не перенесён",
            "The workbook change history was not carried over",
        ),
        Loss::Signature => Phrase::new(
            "Цифровая подпись снята: она относилась к исходному файлу",
            "The digital signature was removed: it belonged to the original file",
        ),
        Loss::Outer => Phrase::new(
            "Часть связей с внешними программами не перенесена",
            "Some links to other programs were not carried over",
        ),
        Loss::Other => Phrase::new(
            "Часть данных листа не перенесена",
            "Some sheet data was not carried over",
        ),
    }
}
