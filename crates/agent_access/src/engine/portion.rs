//! Ответ ограниченного размера с продолжением.

use ro_storage::Fingerprint;
use serde::Serialize;

use crate::Failure;
use crate::cursor::{Cursor, Position};

const USUAL_BYTES: usize = 32 * 1024;

pub(super) fn limit(requested: Option<usize>) -> Result<usize, Failure> {
    let bytes = requested.unwrap_or(USUAL_BYTES);
    if (1024..=1 << 20).contains(&bytes) {
        Ok(bytes)
    } else {
        Err(Failure::invalid(
            "max_bytes — от 1024 до 1048576",
            "max_bytes must be between 1024 and 1048576",
        ))
    }
}

/// Бронируем место под самый длинный курсор до обхода документа.
pub(super) fn reserve_cursor(revision: &Fingerprint, query: &[&str]) -> String {
    Cursor::new(
        revision,
        query,
        Position {
            item: usize::MAX,
            offset: usize::MAX,
        },
    )
    .to_string()
}

pub(super) fn size(value: &impl Serialize) -> usize {
    serde_json::to_string(value).map_or(usize::MAX, |text| text.len())
}

fn too_small() -> Failure {
    Failure::invalid(
        "для ответа не хватает места, увеличьте max_bytes или запросите меньше полей",
        "the response does not fit, increase max_bytes or request fewer fields",
    )
}

/// Накопитель ответа. Элементы до начальной позиции пропускаются.
pub(super) struct Portion<T> {
    items: Vec<T>,
    start: Position,
    seen: usize,
    left: usize,
    next: Option<Position>,
}

impl<T: Serialize> Portion<T> {
    pub fn new(start: Position, bytes: usize, empty: &impl Serialize) -> Result<Self, Failure> {
        // Один байт оставляем под перевод строки в CLI.
        let left = bytes
            .checked_sub(size(empty).saturating_add(1))
            .ok_or_else(too_small)?;
        Ok(Self {
            items: Vec::new(),
            start,
            seen: 0,
            left,
            next: None,
        })
    }

    /// Добавляет элемент, построенный только при необходимости. `build`
    /// получает символ, с которого продолжать, и место в байтах и возвращает
    /// часть элемента и символ продолжения. `false` останавливает обход.
    pub fn push(&mut self, build: impl FnOnce(usize, usize) -> (T, Option<usize>)) -> bool {
        let index = self.seen;
        self.seen += 1;
        if index < self.start.item {
            return true;
        }
        let offset = match index == self.start.item {
            true => self.start.offset,
            false => 0,
        };
        let comma = usize::from(!self.items.is_empty());
        let room = self.left.saturating_sub(comma);
        let (item, rest) = build(offset, room);
        let bytes = size(&item);
        if bytes > room || rest == Some(offset) {
            self.next = Some(Position {
                item: index,
                offset,
            });
            return false;
        }
        self.left = room - bytes;
        self.items.push(item);
        if let Some(offset) = rest {
            self.next = Some(Position {
                item: index,
                offset,
            });
            return false;
        }
        true
    }

    pub fn finish(
        self,
        revision: &Fingerprint,
        query: &[&str],
    ) -> Result<(Vec<T>, Option<String>), Failure> {
        if self.items.is_empty() && self.next.is_some() {
            // Адрес или неделимые свойства не вмещаются даже на пустой странице.
            // Курсор на тот же элемент зациклил бы чтение.
            return Err(too_small());
        }
        let cursor = self
            .next
            .map(|at| Cursor::new(revision, query, at).to_string());
        Ok((self.items, cursor))
    }
}
