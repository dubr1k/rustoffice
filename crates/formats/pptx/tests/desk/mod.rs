//! Стенд для проверки записи: правка, сохранение и чтение за один вызов.
#![allow(dead_code)]

use std::collections::BTreeMap;

use ro_codecs::Limits;
use ro_i18n::Language;
use ro_opc::Package;
use ro_pptx::PptxFile;
use ro_slides::{Media, Presentation, Selection, SlidesSession, SlidesTransaction};

pub fn sample(name: &str) -> Vec<u8> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/synthetic");
    std::fs::read(root.join(name)).unwrap()
}

pub fn open(bytes: &[u8]) -> (PptxFile, Presentation) {
    PptxFile::open(bytes.to_vec(), Limits::default()).unwrap()
}

pub struct Desk {
    pub file: PptxFile,
    pub session: SlidesSession,
}

impl Desk {
    pub fn new(bytes: &[u8]) -> Self {
        let (file, deck) = open(bytes);
        Self {
            file,
            session: SlidesSession::new(deck),
        }
    }

    pub fn blank() -> Self {
        let (file, deck) = PptxFile::blank(Language::Russian).unwrap();
        Self {
            file,
            session: SlidesSession::new(deck),
        }
    }

    pub fn run<E: std::fmt::Debug>(
        &mut self,
        edit: impl FnOnce(&Presentation) -> Result<SlidesTransaction, E>,
    ) -> Selection {
        let edit = edit(self.session.model()).unwrap();
        self.session.commit(edit).unwrap();
        // Запись сверяет прочитанное с моделью и отказывает при расхождении.
        let bytes = self.save();
        keep(&bytes);
        self.session.selection().clone()
    }

    pub fn deck(&self) -> &Presentation {
        self.session.model()
    }

    pub fn save(&self) -> Vec<u8> {
        self.file.write(self.deck()).unwrap()
    }
}

/// С переменной `RO_KEEP` каждый записанный файл остаётся в указанной папке:
/// его сверяют со схемами ECMA-376 и открывают в других программах.
fn keep(bytes: &[u8]) {
    static NUMBER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    if let Some(folder) = std::env::var_os("RO_KEEP") {
        let number = NUMBER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = std::path::Path::new(&folder)
            .join(format!("{}-{number:03}.pptx", env!("CARGO_CRATE_NAME")));
        std::fs::write(path, bytes).unwrap();
    }
}

pub fn parts(bytes: &[u8]) -> BTreeMap<String, String> {
    let package = Package::open(bytes.to_vec(), Limits::default()).unwrap();
    let names: Vec<String> = package.part_names().map(str::to_owned).collect();
    names
        .into_iter()
        .map(|name| {
            let body = String::from_utf8_lossy(package.part(&name).unwrap()).into_owned();
            (name, body)
        })
        .collect()
}

/// Каждая ссылка пакета ведёт к существующей части.
pub fn check_links(bytes: &[u8]) {
    let package = Package::open(bytes.to_vec(), Limits::default()).unwrap();
    let names: Vec<String> = package.part_names().map(str::to_owned).collect();
    for name in names.iter().filter(|name| !name.contains("_rels/")) {
        let known = package.relationships(name).unwrap();
        for link in &known {
            assert!(
                link.is_external() || package.contains(&link.target),
                "{name} → {}",
                link.target
            );
        }
        if !name.ends_with(".xml") {
            continue;
        }
        let tree = package.xml(name).unwrap();
        for node in tree.descendants(tree.root()) {
            for attribute in tree.attributes(node) {
                if attribute.namespace == ro_opc::ns::REL && !attribute.value.is_empty() {
                    let found = known.iter().any(|link| link.id == attribute.value);
                    assert!(found, "{name}: нет отношения {}", attribute.value);
                }
            }
        }
    }
}

pub fn png() -> Media {
    let bytes = [
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0x0D, 0x49, 0x48, 0x44, 0x52, 0,
        0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 0x1F, 0x15, 0xC4, 0x89, 0, 0, 0, 0x0D, 0x49, 0x44,
        0x41, 0x54, 0x78, 0x9C, 0x63, 0xF8, 0xCF, 0xC0, 0xF0, 0x1F, 0, 5, 0, 1, 0xFF, 0x89, 0x99,
        0x3D, 0x1D, 0, 0, 0, 0, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];
    Media {
        extension: "png",
        bytes: bytes.to_vec().into(),
    }
}

/// Файл, часть которого заменена. Так получаются записи других программ.
pub fn with_part(bytes: &[u8], name: &str, change: impl FnOnce(String) -> String) -> Vec<u8> {
    let mut package = Package::open(bytes.to_vec(), Limits::default()).unwrap();
    let body = String::from_utf8_lossy(package.part(name).unwrap()).into_owned();
    let changed = change(body.clone());
    assert_ne!(body, changed, "часть {name} не изменилась");
    package.replace(name, changed.into_bytes()).unwrap();
    package.to_bytes().unwrap().to_vec()
}
