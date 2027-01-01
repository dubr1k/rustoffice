//! Чего презентация PowerPoint 97–2003 не хранит.

use std::collections::BTreeSet;

use ro_i18n::Phrase;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Loss {
    Table,
    CoveredRow,
    CellText,
    Picture,
    Drawn,
    Look,
    Circle,
    Text,
    Animation,
    Transition,
    Track,
    Link,
    Comment,
    Section,
}

/// Замечания без повторов.
#[derive(Debug, Default)]
pub struct Losses(BTreeSet<Loss>);

impl Losses {
    pub fn fill(&mut self, fill: &ro_slides::shapes::Fill) {
        use ro_slides::shapes::{Fill, GradientKind};
        if let Fill::Gradient(gradient) = fill
            && matches!(gradient.kind, GradientKind::Circle { .. })
        {
            self.add(Loss::Circle);
        }
    }

    pub fn add(&mut self, loss: Loss) {
        self.0.insert(loss);
    }

    pub fn phrases(&self) -> Vec<Phrase> {
        self.0.iter().map(|loss| loss.phrase()).collect()
    }
}

impl Loss {
    fn phrase(self) -> Phrase {
        match self {
            Self::Table => Phrase::new(
                "Таблицы без однозначной сетки или за пределами размера стали группами фигур с текстом",
                "Tables with ambiguous or oversized grids became groups of shapes with text",
            ),
            Self::CoveredRow => Phrase::new(
                "При переносе PPT в другие редакторы строки, целиком закрытые объединением, могут слиться с соседними, а таблицы стать группами фигур",
                "Other editors may collapse PPT rows fully covered by merged cells or convert these tables to groups of shapes",
            ),
            Self::CellText => Phrase::new(
                "Текст скрытых объединением ячеек в PPT не записан",
                "Text in cells covered by a merge was not saved in PPT",
            ),
            Self::Picture => Phrase::new(
                "Рисунки неизвестного вида пропущены",
                "Pictures of an unknown kind were left out",
            ),
            Self::Drawn => Phrase::new(
                "Диаграммы, схемы SmartArt и внедрённые объекты стали фигурами или рисунками",
                "Charts, SmartArt diagrams and embedded objects became shapes or pictures",
            ),
            Self::Circle => Phrase::new(
                "В PPT круговой градиент станет прямоугольным. Проверьте форму перехода и положение центра",
                "PPT changes circular gradients to rectangular gradients. Check the transition shape and centre",
            ),
            Self::Look => Phrase::new(
                "Часть оформления фигур и рисунков упрощена: свечение, объём, узоры, размытие тени, обрезка по фигуре, яркость и контраст",
                "Some shape and picture formatting was simplified: glow, 3D, patterns, shadow blur, cropping to a shape, brightness and contrast",
            ),
            Self::Text => Phrase::new(
                "Зачёркивание, капитель, дробный кегль и уровни списка глубже пятого не записаны",
                "Strikethrough, small caps, fractional font sizes and list levels below the fifth were not written",
            ),
            Self::Animation => Phrase::new(
                "Анимация фигур не записана",
                "Shape animation was not written",
            ),
            Self::Transition => Phrase::new(
                "Часть переходов заменена растворением",
                "Some transitions were replaced with a fade",
            ),
            Self::Track => Phrase::new(
                "Звук и видео стали рисунками",
                "Audio and video became pictures",
            ),
            Self::Link => Phrase::new(
                "Часть действий по щелчку не записана",
                "Some click actions were not written",
            ),
            Self::Comment => Phrase::new(
                "Ответы на примечания записаны отдельными примечаниями",
                "Comment replies were written as separate comments",
            ),
            Self::Section => Phrase::new(
                "Секции презентации не записаны",
                "Presentation sections were not written",
            ),
        }
    }
}
