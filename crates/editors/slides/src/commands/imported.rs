//! Секции в буфере обмена хранят только название и число выбранных слайдов.
//! Ссылки на части XML имеют смысл только внутри исходного файла.

use std::collections::{BTreeSet, HashSet};

use crate::{Presentation, Section, Sections, free_section_id};

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Heading {
    name: String,
    count: usize,
}

impl Presentation {
    /// Неполная секция даёт заголовок только своим выбранным слайдам.
    pub(super) fn headings(&self, indices: &BTreeSet<usize>) -> Vec<Heading> {
        let mut start = 0;
        self.sections
            .iter()
            .filter_map(|section| {
                let end = start + section.count;
                let count = indices.range(start..end).count();
                start = end;
                (count > 0).then(|| Heading {
                    name: section.name.clone(),
                    count,
                })
            })
            .collect()
    }

    /// Разделяем секцию назначения, если вставка пришлась на её середину.
    /// Её исходное расширение остаётся у первой половины.
    pub(super) fn insert_headings(
        &self,
        at: usize,
        incoming: &[Heading],
        default: &str,
    ) -> Option<Sections> {
        if incoming.is_empty() {
            return None;
        }
        let mut taken: HashSet<_> = self
            .sections
            .iter()
            .map(|section| section.id.to_ascii_uppercase())
            .collect();
        let mut fresh = |name: &str, count: usize| {
            let mut id = free_section_id(&format!("{}/{name}", taken.len()), &[]);
            while !taken.insert(id.clone()) {
                id = free_section_id(&id, &[]);
            }
            Section {
                name: name.into(),
                count,
                id,
                source: None,
            }
        };
        let mut groups = self.sections.to_vec();
        if groups.is_empty() && !self.slides.is_empty() {
            groups.push(fresh(default, self.slides.len()));
        }
        let mut start = 0;
        let mut split = groups.len();
        for (index, group) in groups.iter_mut().enumerate() {
            let end = start + group.count;
            if start == at {
                split = index;
                break;
            }
            if at < end {
                group.count = at - start;
                let tail = fresh(&group.name, end - at);
                split = index + 1;
                groups.insert(split, tail);
                break;
            }
            start = end;
        }
        groups.splice(
            split..split,
            incoming.iter().map(|own| fresh(&own.name, own.count)),
        );
        Some(groups.into())
    }
}
