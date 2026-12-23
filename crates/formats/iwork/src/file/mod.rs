//! Файл iWork: архив или папка в архиве, объекты с номерами и приложенные
//! данные.

mod draft;
mod pack;
mod snappy;
mod wire;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use ro_codecs::Limits;
use ro_opc::Package;

pub use draft::Draft;
#[cfg(test)]
pub use pack::sample;
pub use wire::Message;

use crate::{Family, IworkError, ids};

/// Объектов в самых больших книгах сотни тысяч.
const MAX_OBJECTS: usize = 4_000_000;

/// Где лежит объект: номер распакованного файла и границы сообщения.
#[derive(Debug, Clone, Copy)]
struct Place {
    kind: u32,
    chunk: usize,
    start: usize,
    end: usize,
}

/// Объект документа: вид и содержимое.
#[derive(Debug, Clone, Copy)]
pub struct Object<'a> {
    pub id: u64,
    pub kind: u32,
    pub message: Message<'a>,
}

pub struct File {
    package: Package,
    /// Архив с объектами, если он лежит внутри отдельной частью.
    inner: Option<(String, Package)>,
    chunks: Vec<Vec<u8>>,
    /// Имена частей, из которых распакованы объекты.
    names: Vec<String>,
    objects: HashMap<u64, Place>,
    /// Имена частей с приложенными данными по номерам.
    data: HashMap<u64, String>,
    /// Не все части удалось прочитать.
    pub has_damage: bool,
}

/// Почта и архиваторы кладут пакет в папку с именем документа.
fn ends_with(name: &str, tail: &str) -> bool {
    let start = name.strip_suffix(tail);
    start.is_some_and(|start| start.is_empty() || start.ends_with('/'))
}

/// Часть с таким окончанием имени.
pub(crate) fn find<'a>(package: &'a Package, tail: &str) -> Option<&'a str> {
    let mut names = package.part_names();
    names.find(|name| ends_with(name, tail))
}

fn is_locked(package: &Package) -> bool {
    [".iwpv2", ".iwph"]
        .into_iter()
        .any(|name| find(package, name).is_some())
}

impl File {
    pub fn open(package: Package) -> Result<Self, IworkError> {
        if is_locked(&package) {
            return Err(IworkError::Locked);
        }
        let mut file = Self {
            inner: None,
            chunks: Vec::new(),
            names: Vec::new(),
            objects: HashMap::new(),
            data: HashMap::new(),
            has_damage: false,
            package,
        };
        let mut left = file.package.limits().max_total_bytes;
        // У документа-папки объекты лежат в отдельном архиве.
        let inner = find(&file.package, "Index.zip").and_then(|name| {
            let bytes: Arc<[u8]> = file.package.part(name).ok()?.into();
            let inner = Package::open_archive(bytes, *file.package.limits()).ok()?;
            Some((name.to_owned(), inner))
        });
        if let Some((_, inner)) = &inner {
            file.load(inner, &mut left);
        } else {
            let package = file.package.clone();
            file.load(&package, &mut left);
        }
        if file.objects.is_empty() {
            let is_old = ["index.xml", "index.apxl", "index.xml.gz", "index.apxl.gz"]
                .into_iter()
                .any(|name| find(&file.package, name).is_some());
            return Err(match (is_old, file.has_damage) {
                (true, _) => IworkError::Old,
                (_, true) => IworkError::Damaged,
                _ => IworkError::Unknown,
            });
        }
        file.inner = inner;
        file.data = file.attached();
        Ok(file)
    }

    fn load(&mut self, package: &Package, left: &mut u64) {
        let names: Vec<&str> = package
            .part_names()
            .filter(|name| name.ends_with(".iwa"))
            .collect();
        for name in names {
            let bytes = package.part(name).ok();
            let Some(bytes) = bytes.and_then(|own| snappy::unpack(own, *left)) else {
                self.has_damage = true;
                continue;
            };
            *left -= bytes.len() as u64;
            if self.index(&bytes).is_none() {
                self.has_damage = true;
            }
            self.chunks.push(bytes);
            self.names.push(name.to_owned());
        }
    }

    pub fn limits(&self) -> Limits {
        *self.package.limits()
    }

    /// Записывает места объектов. `None` — конец файла повреждён.
    fn index(&mut self, bytes: &[u8]) -> Option<()> {
        let chunk = self.chunks.len();
        let mut rest = bytes;
        while !rest.is_empty() {
            let length = usize::try_from(wire::varint(&mut rest)?).ok()?;
            let (head, tail) = rest.split_at_checked(length)?;
            rest = tail;
            let head = Message::new(head);
            let id = head.number(1)?;
            let mut is_first = !head.flag(3).unwrap_or(false);
            for info in head.messages(2) {
                let length = info.size(3)?;
                let start = bytes.len() - rest.len();
                rest = rest.get(length..)?;
                // Остальные сообщения — поправки для старых версий программ.
                if std::mem::take(&mut is_first) && self.objects.len() < MAX_OBJECTS {
                    let place = Place {
                        kind: u32::try_from(info.number(1)?).ok()?,
                        chunk,
                        start,
                        end: start + length,
                    };
                    self.objects.entry(id).or_insert(place);
                }
            }
        }
        Some(())
    }

    /// Приложенные данные по номерам.
    fn attached(&self) -> HashMap<u64, String> {
        let known: HashSet<&str> = self.package.part_names().collect();
        let mut output = HashMap::new();
        for object in self.all(ids::PACKAGE) {
            for info in object.message.messages(4) {
                let names = [info.text(4), info.text(3)];
                let found = names.into_iter().flatten().find_map(|name| {
                    let name = format!("Data/{name}");
                    known.iter().find(|own| ends_with(own, &name))
                });
                if let Some((id, name)) = info.number(1).zip(found) {
                    output.insert(id, (*name).to_owned());
                }
            }
        }
        output
    }

    fn at(&self, id: u64, place: Place) -> Object<'_> {
        let own = self.chunks.get(place.chunk);
        let own = own.and_then(|own| own.get(place.start..place.end));
        Object {
            id,
            kind: place.kind,
            message: Message::new(own.unwrap_or_default()),
        }
    }

    pub fn object(&self, id: u64) -> Option<Object<'_>> {
        self.objects.get(&id).map(|place| self.at(id, *place))
    }

    /// Содержимое объекта, если его вид один из ожидаемых.
    pub fn get(&self, id: Option<u64>, kinds: &[u32]) -> Option<Message<'_>> {
        let own = self.object(id?)?;
        kinds.contains(&own.kind).then_some(own.message)
    }

    /// Объекты одного вида по порядку номеров.
    pub fn all(&self, kind: u32) -> Vec<Object<'_>> {
        let own = self.objects.iter().filter(|(_, own)| own.kind == kind);
        let mut own: Vec<Object> = own.map(|(id, place)| self.at(*id, *place)).collect();
        own.sort_unstable_by_key(|own| own.id);
        own
    }

    /// Приложенный файл по номеру.
    pub fn data(&self, id: u64) -> Option<&[u8]> {
        self.package.part(self.data.get(&id)?).ok()
    }

    /// Имя приложенного файла.
    pub fn data_name(&self, id: u64) -> Option<&str> {
        self.data.get(&id).map(String::as_str)
    }

    pub fn family(&self) -> Option<Family> {
        if !self.all(ids::PAGES_DOCUMENT).is_empty() {
            return Some(Family::Pages);
        }
        let root = self.object(1)?;
        if root.kind != ids::DOCUMENT {
            return None;
        }
        // Корни Numbers и Keynote одного вида. Показ есть только у Keynote.
        let show = root.message.reference(2);
        match self.get(show, &[ids::SHOW]).is_some() && !root.message.has(8) {
            true => Some(Family::Keynote),
            false => Some(Family::Numbers),
        }
    }
}
