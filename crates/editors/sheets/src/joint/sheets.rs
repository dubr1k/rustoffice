//! Состав и порядок листов.

use ro_session::{Carried, Order, Places};

use super::Edit;
use crate::Operation;

pub(super) fn carry(own: &Edit, over: &Edit, order: Order) -> Option<Carried<Operation>> {
    use Operation as O;
    let places = match (&over.forward, &over.back) {
        (O::AttachSheet(content), _) => Places::Added {
            at: content.index(),
            count: 1,
        },
        (O::DetachSheet { .. }, O::AttachSheet(content)) => Places::Removed {
            at: content.index(),
            count: 1,
        },
        (O::MoveSheet { to, .. }, O::MoveSheet { to: from, .. }) => Places::Moved {
            from: *from,
            to: *to,
        },
        _ => Places::Same,
    };
    Some(match (&own.forward, &over.forward) {
        (O::AttachSheet(content), _) => {
            let index = places.gap(content.index(), order);
            let is_taken = match &over.forward {
                O::AttachSheet(theirs) => same(theirs.name(), content.name()),
                O::RenameSheet { name, .. } => same(name, content.name()),
                _ => false,
            };
            // Имя уходит тому, чья правка в общем порядке раньше.
            let is_renamed = is_taken && order == Order::Second;
            if index == content.index() && !is_renamed {
                return None;
            }
            let mut content = content.clone();
            content.place(index);
            if is_renamed {
                content.rename();
            }
            Carried::one(O::AttachSheet(content))
        }
        (O::MoveSheet { sheet, .. }, O::MoveSheet { sheet: other, .. }) if sheet == other => {
            super::written(own, over, order)
        }
        (O::MoveSheet { sheet, to, is_undo }, _) if places != Places::Same => {
            Carried::one(O::MoveSheet {
                sheet: *sheet,
                to: places.item(*to).unwrap_or(*to),
                is_undo: *is_undo,
            })
        }
        _ => return None,
    })
}

fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}
