//! Где лежит проект: часть пакета OOXML или папка старого файла.

use std::sync::Arc;

use ro_codecs::Limits;
use ro_compound::Storage;
use ro_macros::Project;
use ro_opc::Package;

use crate::dir::Dir;
use crate::settings::Settings;
use crate::{CODE, compression, modules};

/// Оглавление проекта в распакованном виде.
const MAX_DIR: usize = 16 << 20;

/// Проект пакета, на который ссылается главная часть. Документ открывается и
/// с повреждённым проектом: о нём говорит признак.
pub fn from_package(package: &Package, main: &str) -> Option<Arc<Project>> {
    let part = package.related(main, "vbaProject").ok().flatten()?;
    let bytes = package.part(&part).ok()?;
    Some(Arc::new(from_bytes(bytes, package.limits())))
}

/// Проект из отдельного составного файла.
pub fn from_bytes(bytes: &[u8], limits: &Limits) -> Project {
    let source: Arc<[u8]> = bytes.into();
    let root = ro_compound::open(bytes, limits).ok();
    match root.as_ref().and_then(read) {
        Some(project) => Project { source, ..project },
        None => Project::damaged(source),
    }
}

/// Проект из папки DOC или XLS.
pub fn from_storage(root: &Storage, limits: &Limits) -> Project {
    let source: Arc<[u8]> = match ro_compound::write(root, limits) {
        Ok(bytes) => bytes.into(),
        Err(_) => Arc::default(),
    };
    match read(root) {
        Some(project) => Project { source, ..project },
        None => Project::damaged(source),
    }
}

fn read(root: &Storage) -> Option<Project> {
    let packed = root.stream(&format!("{CODE}/dir"))?;
    let (bytes, _) = compression::unpack(packed, MAX_DIR)?;
    let (dir, is_whole) = Dir::read(&bytes);
    let settings = root.stream("PROJECT");
    let settings = Settings::read(settings.map_or(&[], |own| own), dir.charset());
    let modules = modules::read(root, &dir, &settings);
    Some(Project {
        name: dir.name,
        description: dir.description,
        constants: dir.constants,
        code_page: dir.code_page,
        modules,
        references: dir.references,
        protection: settings.protection,
        is_damaged: !is_whole,
        source: Arc::default(),
    })
}
