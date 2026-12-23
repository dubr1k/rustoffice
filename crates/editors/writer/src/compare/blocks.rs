//! Абзацы и таблицы одного места документа и их сопоставление.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use ro_difference::compare;

use super::ReadResource;
use super::content::{Content, Token};
use crate::{Document, FieldPart, InlineObject, ParagraphId, Place};

/// Доля общих слов, с которой абзац считается изменённым, а не новым.
const ALIKE: f32 = 0.4;
/// Больше пар в одном отличающемся участке по словам не сверяется.
const MAX_PAIRS: usize = 40_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Block {
    Paragraph(ParagraphId),
    /// Первый абзац таблицы. Номер таблицы сдвигается, а абзац остаётся.
    Table(ParagraphId),
    /// Поле, которое занимает несколько абзацев. Оглавление и указатель
    /// собираются заново, поэтому их текст не сверяется.
    Fixed(ParagraphId),
}

impl Block {
    pub fn first(self) -> ParagraphId {
        match self {
            Self::Paragraph(id) | Self::Table(id) | Self::Fixed(id) => id,
        }
    }
}

/// Блок и слова в нём.
pub(super) struct Entry {
    pub block: Block,
    hash: u64,
    words: HashMap<u64, usize>,
    count: usize,
}

impl Entry {
    fn new(block: Block) -> Self {
        Self {
            block,
            hash: 0,
            words: HashMap::new(),
            count: 0,
        }
    }

    /// Доля общих слов.
    fn likeness(&self, other: &Self) -> f32 {
        match (self.block, other.block) {
            (Block::Fixed(_), Block::Fixed(_)) => return 1.0,
            // Пустой абзац проще заполнить, чем удалить и добавить новый.
            (Block::Paragraph(_), Block::Paragraph(_)) if self.count * other.count == 0 => {
                return ALIKE;
            }
            (Block::Paragraph(_), Block::Paragraph(_)) | (Block::Table(_), Block::Table(_)) => {}
            _ => return 0.0,
        }
        if self.count + other.count == 0 {
            return 1.0;
        }
        let shared = self.words.iter();
        let shared: usize = shared
            .map(|(word, count)| (*count).min(other.words.get(word).copied().unwrap_or(0)))
            .sum();
        2.0 * shared as f32 / (self.count + other.count) as f32
    }
}

/// Таблица, которая стоит прямо в этом месте и содержит абзац.
pub(super) fn table_in(document: &Document, place: Place, own: Place) -> Option<usize> {
    let mut own = own;
    while let Place::Cell { table, .. } = own {
        let outer = document.tables.get(table as usize)?.place;
        if outer == place {
            return Some(table as usize);
        }
        own = outer;
    }
    None
}

/// Блоки одного места по порядку.
pub(super) fn entries(document: &Document, place: Place, resource: ReadResource<'_>) -> Vec<Entry> {
    let mut output: Vec<Entry> = Vec::new();
    let mut table = None;
    let mut depth = 0_usize;
    for paragraph in document.paragraphs() {
        let was_open = depth > 0;
        for edge in paragraph
            .content
            .objects()
            .iter()
            .filter_map(InlineObject::edge)
        {
            match edge {
                FieldPart::Open => depth += 1,
                _ => depth = depth.saturating_sub(1),
            }
        }
        if was_open || depth > 0 {
            let own = table_in(document, place, paragraph.place);
            let is_known = output
                .last()
                .is_some_and(|entry| matches!(entry.block, Block::Fixed(_)));
            if !(was_open && is_known) && (paragraph.place == place || own.is_some()) {
                output.push(Entry::new(Block::Fixed(paragraph.id)));
            }
            continue;
        }
        let block = match paragraph.place == place {
            true => {
                table = None;
                Block::Paragraph(paragraph.id)
            }
            false => match table_in(document, place, paragraph.place) {
                None => continue,
                Some(number) if table == Some(number) => {
                    mix(output.last_mut(), paragraph.place);
                    add(output.last_mut(), paragraph, document, resource);
                    continue;
                }
                Some(number) => {
                    table = Some(number);
                    Block::Table(paragraph.id)
                }
            },
        };
        output.push(Entry::new(block));
        add(output.last_mut(), paragraph, document, resource);
    }
    output
}

/// Тот же текст в другой ячейке — другая таблица.
fn mix(entry: Option<&mut Entry>, place: Place) {
    if let (Some(entry), Place::Cell { row, column, .. }) = (entry, place) {
        let mut hash = DefaultHasher::new();
        (entry.hash, row, column).hash(&mut hash);
        entry.hash = hash.finish();
    }
}

fn add(
    entry: Option<&mut Entry>,
    paragraph: &crate::Paragraph,
    document: &Document,
    resource: ReadResource<'_>,
) {
    let Some(entry) = entry else { return };
    let content = Content::of(paragraph, document, resource);
    let mut hash = DefaultHasher::new();
    (entry.hash, content.hash()).hash(&mut hash);
    entry.hash = hash.finish();
    for token in &content.tokens {
        if matches!(token, Token::Text(text) if text.trim().is_empty()) {
            continue;
        }
        let mut hash = DefaultHasher::new();
        token.hash(&mut hash);
        *entry.words.entry(hash.finish()).or_default() += 1;
        entry.count += 1;
    }
}

/// Строки таблицы. Блок — первый абзац строки.
pub(super) fn table_rows(
    document: &Document,
    number: usize,
    resource: ReadResource<'_>,
) -> Vec<Entry> {
    let count = document.tables[number].rows as usize;
    let mut rows: Vec<Option<Entry>> = (0..count).map(|_| None).collect();
    for paragraph in document.paragraphs() {
        let Some(place) = place_in(document, number, paragraph.place) else {
            continue;
        };
        if let Some(slot) = rows.get_mut(place.0 as usize) {
            let entry = slot.get_or_insert_with(|| Entry::new(Block::Table(paragraph.id)));
            // Номер строки в отпечаток не входит: строки сдвигаются.
            entry.hash = entry.hash.rotate_left(7) ^ u64::from(place.1);
            add(Some(entry), paragraph, document, resource);
        }
    }
    rows.into_iter().flatten().collect()
}

/// Строка и столбец таблицы, в которых лежит место, в том числе внутри
/// вложенной таблицы.
pub(super) fn place_in(document: &Document, number: usize, own: Place) -> Option<(u32, u32)> {
    let mut own = own;
    while let Place::Cell { table, row, column } = own {
        if table as usize == number {
            return Some((row, column));
        }
        own = document.tables.get(table as usize)?.place;
    }
    None
}

/// Пара блоков, удалённый или новый блок.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Pair {
    Same(Block, Block),
    Changed(Block, Block),
    Removed(Block),
    Added(Block),
}

/// Порядок пар сохраняет порядок обоих документов. Удалённое идёт раньше
/// нового.
pub(super) fn align(old: &[Entry], new: &[Entry]) -> Vec<Pair> {
    let key = |entry: &Entry| (std::mem::discriminant(&entry.block), entry.hash);
    let (a, b): (Vec<_>, Vec<_>) = (old.iter().map(key).collect(), new.iter().map(key).collect());
    let mut output = Vec::new();
    for step in compare(&a, &b) {
        let (old, new) = (&old[step.old], &new[step.new]);
        if step.is_same {
            let pairs = old.iter().zip(new);
            output.extend(pairs.map(|(a, b)| Pair::Same(a.block, b.block)));
            continue;
        }
        let (mut i, mut j) = (0, 0);
        for (a, b) in alike(old, new).into_iter().chain([(old.len(), new.len())]) {
            output.extend(old[i..a].iter().map(|entry| Pair::Removed(entry.block)));
            output.extend(new[j..b].iter().map(|entry| Pair::Added(entry.block)));
            if let (Some(a), Some(b)) = (old.get(a), new.get(b)) {
                output.push(Pair::Changed(a.block, b.block));
            }
            (i, j) = (a + 1, b + 1);
        }
    }
    joined(output)
}

/// Если от абзацев между таблицами не осталось ни одного, последний прежний и
/// последний новый становятся одним: концом текста должен быть общий абзац,
/// иначе после принятия остался бы пустой.
fn joined(pairs: Vec<Pair>) -> Vec<Pair> {
    let is_text = |pair: &Pair| {
        matches!(
            pair,
            Pair::Same(Block::Paragraph(_), _)
                | Pair::Changed(Block::Paragraph(_), _)
                | Pair::Removed(Block::Paragraph(_))
                | Pair::Added(Block::Paragraph(_))
        )
    };
    let mut output = Vec::with_capacity(pairs.len());
    for part in pairs.chunk_by(|one, next| is_text(one) && is_text(next)) {
        let removed = part.iter().rposition(|own| matches!(own, Pair::Removed(_)));
        let added = part.iter().rposition(|own| matches!(own, Pair::Added(_)));
        let has_common = part
            .iter()
            .any(|own| matches!(own, Pair::Same(..) | Pair::Changed(..)));
        let (Some(removed), Some(added)) = (removed, added) else {
            output.extend_from_slice(part);
            continue;
        };
        let (Pair::Removed(old), Pair::Added(new)) = (part[removed], part[added]) else {
            continue;
        };
        if has_common {
            output.extend_from_slice(part);
            continue;
        }
        let rest = part.iter().enumerate();
        let rest = rest.filter(|(index, _)| *index != removed && *index != added);
        output.extend(rest.map(|(_, own)| *own));
        output.push(Pair::Changed(old, new));
    }
    output
}

/// Самые похожие пары участка в порядке документов.
fn alike(old: &[Entry], new: &[Entry]) -> Vec<(usize, usize)> {
    if old.is_empty() || new.is_empty() || old.len() * new.len() > MAX_PAIRS {
        return Vec::new();
    }
    let width = new.len() + 1;
    let mut near = vec![0.0_f32; old.len() * new.len()];
    let mut best = vec![0.0_f32; (old.len() + 1) * width];
    for i in (0..old.len()).rev() {
        for j in (0..new.len()).rev() {
            let likeness = old[i].likeness(&new[j]);
            near[i * new.len() + j] = likeness;
            let skip = best[(i + 1) * width + j].max(best[i * width + j + 1]);
            let take = match likeness >= ALIKE {
                true => best[(i + 1) * width + j + 1] + likeness,
                false => 0.0,
            };
            best[i * width + j] = skip.max(take);
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut output = Vec::new();
    while i < old.len() && j < new.len() {
        let likeness = near[i * new.len() + j];
        let take = best[(i + 1) * width + j + 1] + likeness;
        if likeness >= ALIKE && take >= best[i * width + j] {
            output.push((i, j));
            (i, j) = (i + 1, j + 1);
        } else if best[(i + 1) * width + j] >= best[i * width + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    output
}
