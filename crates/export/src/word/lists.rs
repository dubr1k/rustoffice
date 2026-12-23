//! Списки: маркированные общие, у каждого нумерованного свой счёт.

use ro_writer::{Document, List, ListLevel, NumberStyle, Operation};

/// Больше Word в номере пункта не показывает.
const MAX_START: u64 = 32_767;

pub(super) struct Lists {
    /// Маркированный список шаблона.
    bullets: Option<String>,
    /// Уровни нумерованного списка.
    levels: Vec<ListLevel>,
    next_list: u32,
    next_definition: u32,
}

impl Lists {
    pub fn new(document: &Document) -> Self {
        let known = &document.numbering;
        let of = |style: NumberStyle| {
            let mut lists = known.lists.iter();
            lists.find(move |(_, list)| {
                list.levels
                    .first()
                    .is_some_and(|level| level.style == style)
            })
        };
        let ids = known.lists.keys();
        let own = known.lists.values().map(|list| &list.definition);
        Self {
            bullets: of(NumberStyle::Bullet).map(|(id, _)| id.clone()),
            levels: of(NumberStyle::Decimal).map_or(Vec::new(), |(_, list)| list.levels.clone()),
            next_list: free(ids),
            next_definition: free(known.definitions.iter().chain(own)),
        }
    }

    /// Список для пунктов этого уровня. `first` — номер первого пункта.
    pub fn open(
        &mut self,
        first: Option<u64>,
        level: u8,
        operations: &mut Vec<Operation>,
    ) -> String {
        let Some(first) = first else {
            return self.bullets.clone().unwrap_or_default();
        };
        let mut levels = self.levels.clone();
        if let Some(level) = levels.get_mut(usize::from(level)) {
            level.start = first.min(MAX_START) as u32;
        }
        let list = List {
            definition: self.next_definition.to_string(),
            levels,
            ..List::default()
        };
        let id = self.next_list.to_string();
        self.next_list += 1;
        self.next_definition += 1;
        operations.push(Operation::PutList(id.clone(), Some(Box::new(list))));
        id
    }
}

fn free<'a>(known: impl Iterator<Item = &'a String>) -> u32 {
    let numbers = known.filter_map(|id| id.parse::<u32>().ok());
    numbers.max().map_or(1, |last| last.saturating_add(1))
}
