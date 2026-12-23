//! Когда начинается каждый эффект.

use ro_slides::{Effect, ShapeId, Start};

/// Эффекты одного щелчка. Начало каждого — в миллисекундах от щелчка.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Step {
    pub effects: Vec<(usize, u32)>,
    /// Когда закончится последний эффект. Бесконечные считаются одним кругом.
    pub length: u32,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Schedule {
    /// Первый шаг начинается вместе со слайдом и бывает пустым, остальные ждут
    /// щелчка.
    pub steps: Vec<Step>,
    /// Шаги, которые запускает щелчок по фигуре.
    pub triggers: Vec<(ShapeId, Vec<Step>)>,
}

impl Schedule {
    /// `length` сообщает время эффекта, `None` — он идёт до смены слайда.
    pub fn new(effects: &[Effect], length: &dyn Fn(&Effect) -> Option<u32>) -> Self {
        let main = effects.iter().enumerate();
        let main = main.filter(|(_, effect)| effect.trigger.is_none());
        let mut triggers: Vec<ShapeId> = Vec::new();
        for trigger in effects.iter().filter_map(|effect| effect.trigger) {
            if !triggers.contains(&trigger) {
                triggers.push(trigger);
            }
        }
        let own = |trigger: ShapeId| {
            let all = effects.iter().enumerate();
            let own = all.filter(|(_, effect)| effect.trigger == Some(trigger));
            let mut steps = steps(own, length);
            // Без щелчка по фигуре её шаги не начинаются.
            if steps.first().is_some_and(|step| step.effects.is_empty()) {
                steps.remove(0);
            }
            (trigger, steps)
        };
        Self {
            steps: steps(main, length),
            triggers: triggers.into_iter().map(own).collect(),
        }
    }
}

fn steps<'a>(
    effects: impl Iterator<Item = (usize, &'a Effect)>,
    length: &dyn Fn(&Effect) -> Option<u32>,
) -> Vec<Step> {
    let mut output = vec![Step::default()];
    // От какого места отсчитываются эффекты «вместе с предыдущим».
    let mut base = 0_u32;
    for (index, effect) in effects {
        if effect.start == Start::Click {
            output.push(Step::default());
            base = 0;
        }
        let Some(step) = output.last_mut() else {
            continue;
        };
        if effect.start == Start::After {
            base = step.length;
        }
        let begin = base.saturating_add(effect.delay);
        let length = length(effect).unwrap_or_else(|| effect.duration());
        step.effects.push((index, begin));
        step.length = step.length.max(begin.saturating_add(length));
    }
    output
}

#[cfg(test)]
mod tests {
    use ro_slides::{Action, Change};

    use super::*;

    fn effect(start: Start, delay: u32, duration: u32) -> Effect {
        let fade = Change::Filter {
            name: "fade".into(),
            is_out: false,
        };
        Effect {
            start,
            delay,
            actions: vec![Action::new(fade, 0, duration)],
            ..Effect::default()
        }
    }

    #[test]
    fn effects_follow_clicks_and_each_other() {
        let effects = [
            effect(Start::With, 100, 200),
            effect(Start::Click, 0, 500),
            effect(Start::With, 300, 400),
            effect(Start::After, 50, 100),
            effect(Start::With, 0, 100),
            effect(Start::Click, 0, 10),
            Effect {
                trigger: Some(ShapeId(7)),
                ..effect(Start::Click, 0, 30)
            },
        ];
        let schedule = Schedule::new(&effects, &Effect::length);
        let begins: Vec<Vec<(usize, u32)>> = schedule
            .steps
            .iter()
            .map(|step| step.effects.clone())
            .collect();
        assert_eq!(
            begins,
            [
                vec![(0, 100)],
                vec![(1, 0), (2, 300), (3, 750), (4, 700)],
                vec![(5, 0)]
            ]
        );
        assert_eq!(schedule.steps[1].length, 850);
        assert_eq!(schedule.triggers.len(), 1);
        assert_eq!(schedule.triggers[0].1[0].effects, [(6, 0)]);
    }
}
