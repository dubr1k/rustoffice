//! Снимок модели данных для функций CUBE на листах.

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::{Arc, Mutex, PoisonError};

use ro_calc::{Cube, CubeArgument, CubeMember, CubeOrder, ErrorKind, Value};
use ro_model::{Dataset, KpiPart, Member, MemberFault, MemberOrder};

use crate::Workbook;

/// Сколько готовых ответов помнить. Потом память начинается заново.
const MAX_KNOWN: usize = 50_000;

/// Модель, подключённая к формулам книги.
///
/// Живёт только в памяти: другим участникам и в черновик уходит без данных, и
/// тогда операция ничего не меняет.
#[derive(Debug, Clone, Default)]
pub struct CubeLink(Change);

#[derive(Debug, Clone, Default)]
enum Change {
    /// Чужая операция без данных.
    #[default]
    Foreign,
    Set(Option<Arc<ModelCube>>),
}

impl CubeLink {
    pub(crate) fn new(cube: Option<Arc<ModelCube>>) -> Self {
        Self(Change::Set(cube))
    }

    /// Подключает модель к книге и возвращает обратную операцию.
    pub(crate) fn apply(&self, book: &mut Workbook) -> Self {
        match &self.0 {
            Change::Foreign => Self::default(),
            Change::Set(cube) => Self::new(book.set_snapshot(cube.clone())),
        }
    }
}

impl PartialEq for CubeLink {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Change::Foreign, Change::Foreign) | (Change::Set(None), Change::Set(None)) => true,
            (Change::Set(Some(a)), Change::Set(Some(b))) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

impl serde::Serialize for CubeLink {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bool(false)
    }
}

impl<'de> serde::Deserialize<'de> for CubeLink {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        bool::deserialize(deserializer).map(|_| Self::default())
    }
}

type Known<K, V> = Mutex<HashMap<K, Result<V, ErrorKind>>>;
type Key = Vec<Vec<Arc<str>>>;

/// Ответы запоминаются: снимок не меняется, а отчёт из сотен CUBEVALUE
/// пересчитывается при каждой правке среза.
#[derive(Debug)]
pub(crate) struct ModelCube {
    data: Dataset,
    date_1904: bool,
    sets: Known<(Key, CubeOrder, Key), Arc<[CubeMember]>>,
    values: Known<Key, Value>,
}

impl ModelCube {
    pub fn new(data: Dataset, date_1904: bool) -> Self {
        Self {
            data,
            date_1904,
            sets: Mutex::default(),
            values: Mutex::default(),
        }
    }

    pub fn data(&self) -> &Dataset {
        &self.data
    }

    pub fn date_1904(&self) -> bool {
        self.date_1904
    }
}

impl Workbook {
    /// Меняет снимок модели, который видят функции CUBE и сводные.
    pub(crate) fn set_snapshot(&mut self, cube: Option<Arc<ModelCube>>) -> Option<Arc<ModelCube>> {
        self.book
            .set_cube(cube.clone().map(|own| own as Arc<dyn Cube>));
        std::mem::replace(&mut self.snapshot, cube)
    }

    /// Прочитаны ли данные модели после последней её правки.
    pub fn has_model_data(&self) -> bool {
        self.snapshot.is_some()
    }
}

fn recalled<K: Hash + Eq, V: Clone>(
    known: &Known<K, V>,
    key: K,
    find: impl FnOnce() -> Result<V, ErrorKind>,
) -> Result<V, ErrorKind> {
    let lock = || known.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(answer) = lock().get(&key) {
        return answer.clone();
    }
    let answer = find();
    let mut known = lock();
    if known.len() >= MAX_KNOWN {
        known.clear();
    }
    known.insert(key, answer.clone());
    answer
}

fn names(part: &CubeArgument) -> Vec<Arc<str>> {
    match part {
        CubeArgument::Text(text) => vec![text.clone()],
        CubeArgument::Members(members) => members.iter().map(|own| own.name.clone()).collect(),
    }
}

fn key(parts: &[CubeArgument]) -> Key {
    parts.iter().map(names).collect()
}

fn flat(key: &Key) -> Vec<&str> {
    key.iter().flatten().map(|own| &**own).collect()
}

fn member(own: Member) -> CubeMember {
    CubeMember {
        name: own.name,
        caption: own.caption,
    }
}

fn kind(fault: MemberFault) -> ErrorKind {
    match fault {
        MemberFault::Missing(_) => ErrorKind::Na,
        MemberFault::Failed(_) => ErrorKind::Value,
    }
}

impl Cube for ModelCube {
    fn member(&self, parts: &[CubeArgument]) -> Result<CubeMember, ErrorKind> {
        self.data
            .member(&flat(&key(parts)))
            .map(member)
            .map_err(kind)
    }

    fn set(
        &self,
        parts: &[CubeArgument],
        order: CubeOrder,
        by: Option<&CubeArgument>,
    ) -> Result<Arc<[CubeMember]>, ErrorKind> {
        let (parts, by) = (key(parts), by.map(names).into_iter().collect::<Key>());
        recalled(&self.sets, (parts.clone(), order, by.clone()), || {
            let order = match order {
                CubeOrder::Kept => MemberOrder::Kept,
                CubeOrder::ByValue { is_descending } => MemberOrder::ByValue { is_descending },
                CubeOrder::ByCaption { is_descending } => MemberOrder::ByCaption { is_descending },
                CubeOrder::Natural { is_descending } => MemberOrder::Natural { is_descending },
            };
            let by = flat(&by);
            let found = self
                .data
                .member_set(&flat(&parts), order, by.first().copied(), &|| false)
                .map_err(kind)?;
            Ok(found.into_iter().map(member).collect())
        })
    }

    fn value(&self, parts: &[CubeArgument]) -> Result<Value, ErrorKind> {
        let parts = key(parts);
        recalled(&self.values, parts.clone(), || {
            let parts: Vec<Vec<&str>> = parts
                .iter()
                .map(|own| own.iter().map(|text| &**text).collect())
                .collect();
            let value = self.data.member_value(&parts, &|| false).map_err(kind)?;
            Ok(super::grid::scalar(&value, self.date_1904).0)
        })
    }

    fn kpi(&self, name: &str, part: i64) -> Result<CubeMember, ErrorKind> {
        let part = match part {
            1 => KpiPart::Value,
            2 => KpiPart::Goal,
            3 => KpiPart::Status,
            // Тренда, веса и периода у показателей модели нет.
            _ => return Err(ErrorKind::Na),
        };
        self.data.kpi_member(name, part).map(member).map_err(kind)
    }

    fn property(&self, part: &CubeArgument, name: &str) -> Result<Value, ErrorKind> {
        let names = names(part);
        let [own] = names.as_slice() else {
            return Err(ErrorKind::Na);
        };
        let value = self.data.member_property(own, name).map_err(kind)?;
        Ok(super::grid::scalar(&value, self.date_1904).0)
    }
}
