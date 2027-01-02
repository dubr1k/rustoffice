//! Наборы, которые операция заменяет целиком: объекты листа, правила, связи.

use ro_calc::Range;
use ro_session::{Carried, Order, merged};

use super::{Edit, sheet_of, written};
use crate::Operation;

pub(super) fn carry(own: &Edit, over: &Edit, order: Order) -> Carried<Operation> {
    use Operation as O;
    if std::mem::discriminant(&own.forward) != std::mem::discriminant(&over.forward)
        || sheet_of(&own.forward) != sheet_of(&over.forward)
    {
        return Carried::Same;
    }
    macro_rules! set {
        ($kind:ident, $field:ident, $sheet:expr, $mine:expr, $key:expr) => {{
            let (O::$kind { $field: theirs, .. }, O::$kind { $field: base, .. }) =
                (&over.forward, &over.back)
            else {
                return Carried::Same;
            };
            let (all, has_clash) = merged(base, $mine, theirs, $key);
            Carried::merged(
                O::$kind {
                    sheet: *$sheet,
                    $field: all,
                },
                has_clash,
            )
        }};
    }
    match &own.forward {
        O::SetMerged {
            sheet,
            merged: mine,
        } => {
            let (O::SetMerged { merged: theirs, .. }, O::SetMerged { merged: base, .. }) =
                (&over.forward, &over.back)
            else {
                return Carried::Same;
            };
            let (all, _) = merged(base, mine, theirs, |own: &Range| *own);
            let is_crossed = |(at, own): (usize, &Range)| {
                all[..at]
                    .iter()
                    .any(|other| other.intersection(own).is_some())
            };
            match all.iter().enumerate().any(is_crossed) {
                true => Carried::rejected(),
                false => Carried::one(O::SetMerged {
                    sheet: *sheet,
                    merged: all,
                }),
            }
        }
        // У правил и проверок нет номеров: узнаётся только всё правило.
        O::SetRules { sheet, rules } => set!(SetRules, rules, sheet, rules, Clone::clone),
        O::SetValidations { sheet, validations } => {
            set!(
                SetValidations,
                validations,
                sheet,
                validations,
                Clone::clone
            )
        }
        O::SetLinks { sheet, links } => set!(SetLinks, links, sheet, links, |own| own.range),
        O::SetComments { sheet, comments } => {
            set!(SetComments, comments, sheet, comments, |own| own
                .thread
                .id())
        }
        O::SetPictures { sheet, pictures } => {
            set!(SetPictures, pictures, sheet, pictures, |own| own.id)
        }
        O::SetFigures { sheet, figures } => {
            set!(SetFigures, figures, sheet, figures, |own| own.id)
        }
        O::SetCharts { sheet, charts } => set!(SetCharts, charts, sheet, charts, |own| own.id),
        O::SetPivots { sheet, pivots } => set!(SetPivots, pivots, sheet, pivots, |own| own.id),
        O::SetSlicers { sheet, slicers } => {
            set!(SetSlicers, slicers, sheet, slicers, |own| own.id)
        }
        O::SetScenarios { sheet, scenarios } => {
            set!(SetScenarios, scenarios, sheet, scenarios, |own| own
                .name
                .to_lowercase())
        }
        O::SetBookLinks(mine) => {
            let (O::SetBookLinks(theirs), O::SetBookLinks(base)) = (&over.forward, &over.back)
            else {
                return Carried::Same;
            };
            let (all, has_clash) = merged(base, mine, theirs, |own| own.target.clone());
            // Формулы называют книги по порядку: переставлять их нельзя.
            let is_in_order = all.iter().zip(theirs).all(|(a, b)| a.target == b.target);
            match is_in_order {
                true => Carried::merged(O::SetBookLinks(all), has_clash),
                false => Carried::rejected(),
            }
        }
        O::SetHiddenLines {
            sheet,
            line,
            hidden,
        } => {
            let (
                O::SetHiddenLines {
                    line: other,
                    hidden: theirs,
                    ..
                },
                O::SetHiddenLines { hidden: base, .. },
            ) = (&over.forward, &over.back)
            else {
                return Carried::Same;
            };
            if line != other {
                return Carried::Same;
            }
            let shown = |index: &u32| base.contains(index) && !hidden.contains(index);
            let added = hidden.difference(base).copied();
            let all = theirs.iter().copied().chain(added);
            Carried::one(O::SetHiddenLines {
                sheet: *sheet,
                line: *line,
                hidden: all.filter(|index| !shown(index)).collect(),
            })
        }
        O::SetProperties(_)
        | O::SetMacros(_)
        | O::SetSources(_)
        | O::SetCube(_)
        | O::RenameSheet { .. }
        | O::SetVisibility { .. }
        | O::SetFrozen { .. }
        | O::SetPrint { .. }
        | O::ProtectSheet { .. }
        | O::ProtectStructure(_) => written(own, over, order),
        _ => Carried::Same,
    }
}
