use super::Lane;
use crate::Model;

/// Применённая операция вместе с обратной.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Step<O> {
    pub forward: O,
    pub back: O,
}

impl<O> Step<O> {
    pub fn turned(self) -> Self {
        Self {
            forward: self.back,
            back: self.forward,
        }
    }
}

/// Место операции в общем порядке. Из двух вставок в одну точку раньше
/// стоит первая.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    First,
    Second,
}

impl Order {
    pub fn other(self) -> Self {
        match self {
            Self::First => Self::Second,
            Self::Second => Self::First,
        }
    }
}

/// Почему правки не сошлись.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Loss {
    /// Место правки удалили, она не применилась.
    Removed,
    /// Правка заменила чужую.
    Replaced,
    /// Строение изменилось так, что правка не применилась.
    Rejected,
}

/// Операция после переноса через чужую.
#[derive(Debug, Clone, PartialEq)]
pub enum Carried<O> {
    /// Чужая правка её не задела.
    Same,
    /// Новый вид. Пустой список — делать больше нечего.
    Moved(Vec<O>),
    /// Правки не сошлись. Список — то, что от своей осталось.
    Clash(Loss, Vec<O>),
}

impl<O> Carried<O> {
    pub fn one(operation: O) -> Self {
        Self::Moved(vec![operation])
    }

    pub fn none() -> Self {
        Self::Moved(Vec::new())
    }

    pub fn removed() -> Self {
        Self::Clash(Loss::Removed, Vec::new())
    }

    pub fn rejected() -> Self {
        Self::Clash(Loss::Rejected, Vec::new())
    }

    /// Правка остаётся как есть, но поверх чужой.
    pub fn over(operation: O) -> Self {
        Self::Clash(Loss::Replaced, vec![operation])
    }

    /// Результат слияния с признаком, что правки спорили.
    pub fn merged(operation: O, has_clash: bool) -> Self {
        match has_clash {
            true => Self::over(operation),
            false => Self::one(operation),
        }
    }
}

/// Модель, которую могут править несколько человек сразу.
pub trait Concurrent: Model<Operation: PartialEq> {
    /// Переносит `own` через операцию `over`, которую другой применил к тому
    /// же состоянию документа.
    fn carry(
        &self,
        own: &Step<Self::Operation>,
        over: &Step<Self::Operation>,
        order: Order,
    ) -> Carried<Self::Operation>;

    /// Выделение после чужой операции. `None` — оно не сдвинулось. Документ
    /// уже содержит правку.
    fn follow(
        &self,
        _selection: &Self::Selection,
        _over: &Step<Self::Operation>,
    ) -> Option<Self::Selection> {
        None
    }

    /// Удалила ли чужая операция место, на котором начат ввод.
    fn is_gone(&self, _selection: &Self::Selection, _over: &Step<Self::Operation>) -> bool {
        false
    }

    /// Задаёт промежуток номеров для нового содержимого.
    fn take_lane(&mut self, _lane: Lane) {}

    /// Применяет чужие операции так, чтобы вид документа у человека остался
    /// прежним.
    fn aside<T>(&mut self, work: impl FnOnce(&mut Self) -> T) -> T {
        work(self)
    }
}

type Steps<M> = Vec<Step<<M as Model>::Operation>>;

/// Итог встречи двух последовательностей.
pub(super) struct Crossed<M: Model> {
    pub own: Steps<M>,
    pub other: Steps<M>,
    /// Что не сошлось у своей стороны.
    pub losses: Vec<Loss>,
    /// Диапазоны в результате, а не в исходном списке. Разделившуюся
    /// замену можно отменить только целиком. У частичной потери адреса нет.
    pub replacements: Vec<Option<std::ops::Range<usize>>>,
}

/// Переносит свои шаги через чужие, а чужие через свои.
pub(super) fn cross<M: Concurrent>(
    model: &M,
    own: Steps<M>,
    other: Steps<M>,
    order: Order,
) -> Crossed<M> {
    let mut output = Crossed {
        own: Vec::with_capacity(own.len()),
        other,
        losses: Vec::new(),
        replacements: Vec::new(),
    };
    for step in own {
        let other = std::mem::take(&mut output.other);
        let before = output.losses.len();
        let met = cross_one(model, step, other, order, &mut output.losses);
        let losses = &output.losses[before..];
        if losses.contains(&Loss::Replaced) {
            let at = output.own.len();
            let complete = !met.0.is_empty() && losses.iter().all(|l| *l == Loss::Replaced);
            output
                .replacements
                .push(complete.then_some(at..at + met.0.len()));
        }
        output.own.extend(met.0);
        output.other = met.1;
    }
    output
}

fn cross_one<M: Concurrent>(
    model: &M,
    own: Step<M::Operation>,
    other: Steps<M>,
    order: Order,
    losses: &mut Vec<Loss>,
) -> (Steps<M>, Steps<M>) {
    let mut parts = vec![own];
    let mut output = Vec::with_capacity(other.len());
    for step in other {
        match parts.len() {
            // Своей правки не осталось, чужие проходят как есть.
            0 => output.push(step),
            1 => {
                let part = parts.remove(0);
                let before = losses.len();
                let mine = carry_step(model, &part, &step, order, losses);
                let mut reverse = Vec::new();
                let theirs = carry_step(model, &step, &part, order.other(), &mut reverse);
                // Если после нашего удаления чужая правка потеряла адрес,
                // замена затрагивает и автора удаления. При обратном порядке
                // отмена вставки не должна удалять уже отредактированный объект.
                if reverse.contains(&Loss::Removed)
                    && mine.as_ref().is_none_or(|steps| !steps.is_empty())
                    && before == losses.len()
                {
                    losses.push(Loss::Replaced);
                }
                // В истории отмены более ранняя операция не вправе заменять
                // позднюю чужую. Остальные шаги той же транзакции независимы.
                if order == Order::First && losses[before..].contains(&Loss::Replaced) {
                    output.push(step);
                    continue;
                }
                parts = mine.unwrap_or_else(|| vec![part]);
                output.extend(theirs.unwrap_or_else(|| vec![step]));
            }
            _ => {
                let mut rest = vec![step];
                let mut next = Vec::with_capacity(parts.len());
                for part in parts {
                    let met = cross_one(model, part, rest, order, losses);
                    next.extend(met.0);
                    rest = met.1;
                }
                parts = next;
                output.extend(rest);
            }
        }
    }
    (parts, output)
}

/// `None` — шаг остался прежним.
fn carry_step<M: Concurrent>(
    model: &M,
    own: &Step<M::Operation>,
    over: &Step<M::Operation>,
    order: Order,
    losses: &mut Vec<Loss>,
) -> Option<Steps<M>> {
    let forward = match model.carry(own, over, order) {
        Carried::Same => None,
        Carried::Moved(all) => Some(all),
        Carried::Clash(loss, all) => {
            losses.push(loss);
            Some(all)
        }
    };
    // Обратная операция сдвигается вместе с прямой. От неё нужны прежнее
    // значение и место, точную обратную даст применение.
    let turned = Step {
        forward: own.back.clone(),
        back: own.forward.clone(),
    };
    let back = match model.carry(&turned, over, order) {
        Carried::Same => None,
        Carried::Moved(all) | Carried::Clash(_, all) => all.into_iter().next(),
    };
    if forward.is_none() && back.is_none() {
        return None;
    }
    let forward = forward.unwrap_or_else(|| vec![own.forward.clone()]);
    let back = back.unwrap_or(turned.forward);
    let steps = forward.into_iter().map(|forward| Step {
        forward,
        back: back.clone(),
    });
    Some(steps.collect())
}
