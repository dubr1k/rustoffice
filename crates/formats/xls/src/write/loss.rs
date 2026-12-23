//! Чего книга Excel 97–2003 не хранит.

use std::collections::BTreeSet;

use ro_i18n::Phrase;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Loss {
    Tables,
    Formula,
    LocalizedAddins,
    /// Ошибки, которых прежний Excel не знал.
    Error,
    Name,
    Look,
    Rule,
    Bar,
    Validation,
    Filter,
    Comment,
    Picture,
    Figure,
    Diagram,
    Chart,
    Clipped,
}

#[derive(Debug, Default)]
pub struct Losses {
    kinds: BTreeSet<Loss>,
}

impl Losses {
    pub fn add(&mut self, loss: Loss) {
        self.kinds.insert(loss);
    }

    pub fn phrases(&self) -> Vec<Phrase> {
        self.kinds.iter().copied().map(phrase).collect()
    }
}

fn phrase(loss: Loss) -> Phrase {
    match loss {
        Loss::Tables => Phrase::new(
            "Таблицы Excel стали обычными диапазонами",
            "Excel tables became plain ranges",
        ),
        Loss::Formula => Phrase::new(
            "Часть формул записана значениями: Excel 97–2003 таких формул не хранит",
            "Some formulas are written as values: Excel 97–2003 cannot store them",
        ),
        Loss::LocalizedAddins => Phrase::new(
            "Функции «Пакета анализа» записаны для русского Excel. Для LibreOffice выберите XLSX или экспорт XLS на английском языке",
            "Analysis ToolPak names target Russian Excel. For LibreOffice, use XLSX or export XLS in English",
        ),
        Loss::Error => Phrase::new(
            "Новые ошибки формул записаны как #VALUE!",
            "Newer formula errors are written as #VALUE!",
        ),
        Loss::Name => Phrase::new(
            "Часть имён потеряла формулы: Excel 97–2003 их не хранит",
            "Some names lost their formulas: Excel 97–2003 cannot store them",
        ),
        Loss::Look => Phrase::new(
            "Часть оформления упрощена: в книге слишком много шрифтов, форматов или стилей",
            "Some formatting was simplified: the workbook has too many fonts, formats or styles",
        ),
        Loss::Rule => Phrase::new(
            "Часть правил условного форматирования не перенесена",
            "Some conditional formatting rules were not carried over",
        ),
        Loss::Bar => Phrase::new(
            "Гистограммы в ячейках записаны без отрицательных и сплошных полос",
            "Data bars are written without negative and solid bars",
        ),
        Loss::Validation => Phrase::new(
            "Часть проверок данных не перенесена",
            "Some data validation rules were not carried over",
        ),
        Loss::Filter => Phrase::new(
            "Условия части столбцов автофильтра не перенесены, скрытые строки остались скрытыми",
            "Some AutoFilter conditions were not carried over, the hidden rows stay hidden",
        ),
        Loss::Comment => Phrase::new(
            "Обсуждения стали обычными примечаниями",
            "Threaded comments became plain notes",
        ),
        Loss::Picture => Phrase::new(
            "Часть рисунков не перенесена",
            "Some pictures were not carried over",
        ),
        Loss::Figure => Phrase::new("Вид части фигур упрощён", "Some shapes were simplified"),
        Loss::Diagram => Phrase::new(
            "Схемы стали группами фигур",
            "Diagrams became groups of shapes",
        ),
        Loss::Chart => Phrase::new(
            "Часть рядов диаграмм записана не полностью",
            "Some chart series are not written in full",
        ),
        Loss::Clipped => Phrase::new(
            "Оформление и объекты за 65 536-й строкой и 256-м столбцом не перенесены",
            "Formatting and objects beyond row 65,536 and column 256 were not carried over",
        ),
    }
}
