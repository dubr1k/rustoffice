//! Контекст фильтра: какие строки таблиц видны выражению.
//!
//! Отбор по столбцу справочника действует и на таблицы, которые на него
//! ссылаются: их строки «расширены» столбцами справочников. Обратно отбор
//! идёт только по двусторонним связям.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use crate::dataset::{Dataset, NONE, Place};

/// Набор номеров значений.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Codes(Vec<u64>);

impl Codes {
    pub fn empty(count: usize) -> Self {
        Self(vec![0; count.div_ceil(64)])
    }

    pub fn insert(&mut self, code: u32) {
        if let Some(word) = self.0.get_mut(code as usize / 64) {
            *word |= 1 << (code % 64);
        }
    }

    pub fn has(&self, code: u32) -> bool {
        self.0
            .get(code as usize / 64)
            .is_some_and(|word| word >> (code % 64) & 1 == 1)
    }

    pub fn iter(&self) -> impl Iterator<Item = u32> {
        self.0.iter().enumerate().flat_map(|(at, word)| {
            (0..64)
                .filter(move |bit| word >> bit & 1 == 1)
                .map(move |bit| (at * 64) as u32 + bit)
        })
    }

    pub fn of(count: usize, codes: impl IntoIterator<Item = u32>) -> Self {
        let mut output = Self::empty(count);
        for code in codes {
            output.insert(code);
        }
        output
    }

    fn keep(&mut self, other: &Self) {
        for (own, other) in self.0.iter_mut().zip(&other.0) {
            *own &= other;
        }
    }
}

/// Сочетания номеров значений, по одному на столбец.
pub(crate) type Tuples = Rc<HashSet<Box<[u32]>>>;

#[derive(Debug, Clone)]
pub(crate) enum Filter {
    Values {
        column: Place,
        codes: Rc<Codes>,
    },
    /// Сочетания значений нескольких столбцов.
    Tuples {
        columns: Vec<Place>,
        rows: Tuples,
    },
    /// Строки таблицы вместе со столбцами её справочников. `removed` — столбцы,
    /// с которых отбор снят.
    Rows {
        table: usize,
        rows: Arc<Vec<u32>>,
        removed: Vec<Place>,
    },
}

/// Шаги от таблицы к справочнику: номера связей.
type Path = Vec<usize>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LinkState {
    pub is_active: bool,
    pub both_ways: bool,
}

/// Пути «многие к одному» для текущего состояния связей.
#[derive(Debug)]
pub(crate) struct Routes {
    pub links: Vec<LinkState>,
    /// Для каждой таблицы — достижимые справочники, начиная с неё самой.
    paths: Vec<Vec<(usize, Path)>>,
}

impl Routes {
    pub fn new(data: &Dataset, links: Vec<LinkState>) -> Self {
        let paths = (0..data.tables.len())
            .map(|start| {
                let mut found: Vec<(usize, Path)> = vec![(start, Vec::new())];
                let mut at = 0;
                while at < found.len() {
                    let (table, path) = found[at].clone();
                    for (index, link) in data.links.iter().enumerate() {
                        let is_new = !found.iter().any(|(own, _)| *own == link.to.0);
                        if links[index].is_active && link.from.0 == table && is_new {
                            let mut path = path.clone();
                            path.push(index);
                            found.push((link.to.0, path));
                        }
                    }
                    at += 1;
                }
                found
            })
            .collect();
        Self { links, paths }
    }

    pub fn initial(data: &Dataset) -> Self {
        let links = data.links.iter();
        let links = links
            .map(|own| LinkState {
                is_active: own.is_active,
                both_ways: own.both_ways,
            })
            .collect();
        Self::new(data, links)
    }

    /// Таблица и все её справочники.
    pub fn expanded(&self, table: usize) -> impl Iterator<Item = usize> {
        self.paths[table].iter().map(|(own, _)| *own)
    }

    pub fn path(&self, from: usize, to: usize) -> Option<&Path> {
        self.paths[from]
            .iter()
            .find(|(own, _)| *own == to)
            .map(|(_, path)| path)
    }

    /// Строка справочника, на которую указывает строка таблицы.
    pub fn follow(&self, data: &Dataset, from: usize, row: u32, to: usize) -> Option<u32> {
        let mut row = row;
        for link in self.path(from, to)? {
            if row == NONE {
                return Some(NONE);
            }
            let link = &data.links[*link];
            let code = data.column(link.from).codes[row as usize];
            row = link.target[code as usize];
        }
        Some(row)
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Context {
    pub filters: Vec<Filter>,
    pub routes: Rc<Routes>,
    visible: RefCell<HashMap<usize, Rc<Vec<u32>>>>,
}

impl Context {
    pub fn new(routes: Rc<Routes>, filters: Vec<Filter>) -> Self {
        Self {
            filters,
            routes,
            visible: RefCell::default(),
        }
    }

    pub fn with(&self, filters: Vec<Filter>) -> Self {
        Self::new(self.routes.clone(), filters)
    }

    /// Строки таблицы, которые прошли все отборы, по возрастанию.
    pub fn visible(&self, data: &Dataset, table: usize) -> Rc<Vec<u32>> {
        if let Some(rows) = self.visible.borrow().get(&table) {
            return rows.clone();
        }
        let has_both = self
            .routes
            .links
            .iter()
            .any(|own| own.is_active && own.both_ways);
        let rows = if has_both {
            self.spread(data, table)
        } else {
            Rc::new(self.direct(data, table))
        };
        self.visible.borrow_mut().insert(table, rows.clone());
        rows
    }

    /// Двусторонние связи: отборы расходятся, пока наборы строк меняются.
    fn spread(&self, data: &Dataset, wanted: usize) -> Rc<Vec<u32>> {
        let mut sets: Vec<Codes> = (0..data.tables.len())
            .map(|table| Codes::of(data.tables[table].rows, self.direct(data, table)))
            .collect();
        let mut is_changed = true;
        while is_changed {
            is_changed = false;
            for (index, link) in data.links.iter().enumerate() {
                let state = self.routes.links[index];
                if !state.is_active {
                    continue;
                }
                let (many, one) = (link.from.0, link.to.0);
                let codes = &data.column(link.from).codes;
                let is_full = sets[one].iter().count() == data.tables[one].rows;
                let kept = Codes::of(
                    data.tables[many].rows,
                    sets[many].iter().filter(|row| {
                        let target = link.target[codes[*row as usize] as usize];
                        if target == NONE {
                            is_full
                        } else {
                            sets[one].has(target)
                        }
                    }),
                );
                is_changed |= kept != sets[many];
                sets[many] = kept;
                // Без отбора на таблице фактов справочник не сужается.
                let is_narrow = sets[many].iter().count() < data.tables[many].rows;
                if state.both_ways && is_narrow {
                    let mut kept = Codes::of(
                        data.tables[one].rows,
                        sets[many]
                            .iter()
                            .map(|row| link.target[codes[row as usize] as usize]),
                    );
                    kept.keep(&sets[one]);
                    is_changed |= kept != sets[one];
                    sets[one] = kept;
                }
            }
        }
        let mut cache = self.visible.borrow_mut();
        for (table, set) in sets.iter().enumerate() {
            cache.insert(table, Rc::new(set.iter().collect()));
        }
        cache[&wanted].clone()
    }

    /// Отборы по самой таблице и её справочникам.
    fn direct(&self, data: &Dataset, table: usize) -> Vec<u32> {
        let count = data.tables[table].rows;
        // Условия по собственным столбцам и общие условия на строку.
        let mut own: Vec<(usize, Codes)> = Vec::new();
        let mut lists: Vec<Arc<Vec<u32>>> = Vec::new();
        let mut tests: Vec<(Vec<Place>, Tuples)> = Vec::new();
        for filter in &self.filters {
            match filter {
                Filter::Values { column, codes } => {
                    if let Some(condition) = self.reduced(data, table, column.0, |row| {
                        codes.has(code_at(data, *column, row))
                    }) {
                        own.extend(condition);
                    } else if column.0 == table {
                        own.push((column.1, (**codes).clone()));
                    }
                }
                Filter::Tuples { columns, rows } => {
                    let reachable: Vec<usize> = (0..columns.len())
                        .filter(|at| self.routes.path(table, columns[*at].0).is_some())
                        .collect();
                    if reachable.is_empty() {
                        continue;
                    }
                    let places = reachable.iter().map(|at| columns[*at]).collect();
                    if reachable.len() == columns.len() {
                        tests.push((places, rows.clone()));
                    } else {
                        let rows = rows.iter();
                        let part = rows
                            .map(|row| reachable.iter().map(|at| row[*at]).collect())
                            .collect();
                        tests.push((places, Rc::new(part)));
                    }
                }
                Filter::Rows {
                    table: source,
                    rows,
                    removed,
                } => {
                    if !removed.is_empty() {
                        tests.extend(self.partial(data, table, *source, rows, removed));
                    } else if *source == table {
                        lists.push(rows.clone());
                    } else if let Some(near) = self.nearby(data, table, *source, rows) {
                        own.push(near);
                    } else if self.routes.path(table, *source).is_some() {
                        let set = Codes::of(data.tables[*source].rows, rows.iter().copied());
                        let has_blank = rows.contains(&NONE);
                        own.extend(
                            self.reduced(data, table, *source, |row| {
                                if row == NONE { has_blank } else { set.has(row) }
                            })
                            .into_iter()
                            .flatten(),
                        );
                    } else if self.routes.path(*source, table).is_some() {
                        let images = rows
                            .iter()
                            .filter_map(|row| self.routes.follow(data, *source, *row, table));
                        let set = Codes::of(count, images.filter(|row| *row != NONE));
                        lists.push(Arc::new(set.iter().collect()));
                    }
                }
            }
        }
        if own.is_empty() && lists.is_empty() && tests.is_empty() {
            return (0..count as u32).collect();
        }
        let columns = &data.tables[table].columns;
        // Самое узкое условие перебираем по указателю, остальными проверяем.
        let cost = |at: usize| -> usize {
            let (column, codes): &(usize, Codes) = &own[at];
            codes
                .iter()
                .map(|code| columns[*column].rows_of(code).len())
                .sum()
        };
        let narrow = (0..own.len()).map(|at| (cost(at), at)).min();
        let shortest = lists.iter().min_by_key(|own| own.len());
        let candidates: Vec<u32> = match (narrow, shortest) {
            (_, Some(list)) if narrow.is_none_or(|(cost, _)| list.len() <= cost) => {
                list.iter().copied().filter(|row| *row != NONE).collect()
            }
            (Some((cost, at)), _) if cost < count / 4 => {
                let (column, codes) = &own[at];
                let mut rows = Vec::with_capacity(cost);
                for code in codes.iter() {
                    rows.extend_from_slice(columns[*column].rows_of(code));
                }
                rows.sort_unstable();
                rows
            }
            _ => (0..count as u32).collect(),
        };
        let lists: Vec<Codes> = lists
            .iter()
            .map(|list| Codes::of(count, list.iter().copied()))
            .collect();
        let mut tuple = Vec::new();
        candidates
            .into_iter()
            .filter(|row| {
                own.iter()
                    .all(|(column, codes)| codes.has(columns[*column].codes[*row as usize]))
                    && lists.iter().all(|list| list.has(*row))
                    && tests.iter().all(|(places, rows)| {
                        tuple.clear();
                        tuple.extend(
                            places
                                .iter()
                                .map(|place| self.code(data, table, *row, *place)),
                        );
                        rows.contains(&tuple[..])
                    })
            })
            .collect()
    }

    /// Номер значения в строке таблицы или её справочника.
    pub fn code(&self, data: &Dataset, table: usize, row: u32, place: Place) -> u32 {
        match self.routes.follow(data, table, row, place.0) {
            Some(row) => code_at(data, place, row),
            None => 0,
        }
    }

    /// Условие на справочник превращает в условие на свой столбец связи.
    /// `None` — таблица справочника не видит или это она сама.
    fn reduced(
        &self,
        data: &Dataset,
        table: usize,
        source: usize,
        test: impl Fn(u32) -> bool,
    ) -> Option<Option<(usize, Codes)>> {
        let Some(path) = self.routes.path(table, source) else {
            return Some(None);
        };
        let first = &data.links[*path.first()?];
        let count = data.column(first.from).values.len();
        let allowed = (0..count as u32).filter(|code| {
            let row = first.target[*code as usize];
            let row = if row == NONE {
                NONE
            } else {
                self.routes
                    .follow(data, first.to.0, row, source)
                    .unwrap_or(NONE)
            };
            test(row)
        });
        Some(Some((first.from.1, Codes::of(count, allowed))))
    }

    /// Несколько строк соседнего справочника: номера ключей берём из словаря,
    /// не перебирая его целиком.
    fn nearby(
        &self,
        data: &Dataset,
        table: usize,
        source: usize,
        rows: &[u32],
    ) -> Option<(usize, Codes)> {
        let path = self.routes.path(table, source)?;
        if path.len() != 1 || rows.len() > 16 || rows.contains(&NONE) {
            return None;
        }
        let link = &data.links[path[0]];
        let (many, one) = (data.column(link.from), data.column(link.to));
        let codes = rows.iter().filter_map(|row| many.code(one.value(*row)));
        Some((link.from.1, Codes::of(many.values.len(), codes)))
    }

    /// Отбор по строкам, с части столбцов которого фильтр уже снят.
    fn partial(
        &self,
        data: &Dataset,
        table: usize,
        source: usize,
        rows: &[u32],
        removed: &[Place],
    ) -> Option<(Vec<Place>, Tuples)> {
        let shared = self
            .routes
            .expanded(source)
            .filter(|own| self.routes.path(table, *own).is_some());
        let places: Vec<Place> = shared
            .flat_map(|own| (0..data.tables[own].columns.len()).map(move |at| (own, at)))
            .filter(|place| !removed.contains(place))
            .collect();
        if places.is_empty() {
            return None;
        }
        let tuples = rows
            .iter()
            .map(|row| {
                places
                    .iter()
                    .map(|place| self.code(data, source, *row, *place))
                    .collect()
            })
            .collect();
        Some((places, Rc::new(tuples)))
    }

    /// Видна ли пустая строка справочника, на которую ссылаются строки без пары.
    pub fn shows_blank(&self, data: &Dataset, table: usize) -> bool {
        let mut orphans = data.links.iter().enumerate().filter(|(at, link)| {
            self.routes.links[*at].is_active && link.to.0 == table && link.has_orphans
        });
        if orphans.next().is_none() {
            return false;
        }
        let reaches = |own: usize| self.routes.path(table, own).is_some();
        self.filters.iter().all(|filter| match filter {
            Filter::Values { column, codes } => !reaches(column.0) || codes.has(0),
            Filter::Tuples { columns, rows } => {
                !columns.iter().any(|own| reaches(own.0))
                    || rows.iter().any(|row| {
                        row.iter()
                            .zip(columns)
                            .all(|(code, own)| *code == 0 || !reaches(own.0))
                    })
            }
            Filter::Rows {
                table: source,
                rows,
                ..
            } => {
                if *source == table {
                    rows.contains(&NONE)
                } else if self.routes.path(*source, table).is_some() {
                    rows.iter()
                        .any(|row| self.routes.follow(data, *source, *row, table) == Some(NONE))
                } else {
                    !reaches(*source)
                }
            }
        })
    }

    /// Различные значения столбца среди видимых строк.
    pub fn values(&self, data: &Dataset, place: Place, with_blank: bool) -> Vec<u32> {
        let column = data.column(place);
        let mut seen = Codes::empty(column.values.len());
        for row in self.visible(data, place.0).iter() {
            seen.insert(column.codes[*row as usize]);
        }
        if with_blank && self.shows_blank(data, place.0) {
            seen.insert(0);
        }
        let mut output: Vec<u32> = seen.iter().collect();
        output.sort_by(|a, b| {
            column.compare(&column.values[*a as usize], &column.values[*b as usize])
        });
        output
    }

    /// Убирает отбор с перечисленных столбцов.
    pub fn clear(&mut self, data: &Dataset, places: &[Place]) {
        let filters = std::mem::take(&mut self.filters);
        for filter in filters {
            match filter {
                Filter::Values { column, .. } if places.contains(&column) => {}
                Filter::Tuples { columns, rows }
                    if columns.iter().any(|own| places.contains(own)) =>
                {
                    let left: Vec<usize> = (0..columns.len())
                        .filter(|at| !places.contains(&columns[*at]))
                        .collect();
                    if !left.is_empty() {
                        self.filters.push(Filter::Tuples {
                            columns: left.iter().map(|at| columns[*at]).collect(),
                            rows: Rc::new(
                                rows.iter()
                                    .map(|row| left.iter().map(|at| row[*at]).collect())
                                    .collect(),
                            ),
                        });
                    }
                }
                Filter::Rows {
                    table,
                    rows,
                    mut removed,
                } => {
                    let all: Vec<Place> = self
                        .routes
                        .expanded(table)
                        .flat_map(|own| {
                            (0..data.tables[own].columns.len()).map(move |at| (own, at))
                        })
                        .collect();
                    for place in places {
                        if all.contains(place) && !removed.contains(place) {
                            removed.push(*place);
                        }
                    }
                    if removed.len() < all.len() {
                        self.filters.push(Filter::Rows {
                            table,
                            rows,
                            removed,
                        });
                    }
                }
                other => self.filters.push(other),
            }
        }
        self.visible.borrow_mut().clear();
    }

    /// Столбцы таблицы и её справочников.
    pub fn columns(&self, data: &Dataset, table: usize) -> Vec<Place> {
        self.routes
            .expanded(table)
            .flat_map(|own| (0..data.tables[own].columns.len()).map(move |at| (own, at)))
            .collect()
    }
}

fn code_at(data: &Dataset, place: Place, row: u32) -> u32 {
    if row == NONE {
        0
    } else {
        data.column(place).codes[row as usize]
    }
}
