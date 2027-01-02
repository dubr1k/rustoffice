use std::io::{Cursor, Read, Write};

use ro_codecs::{CodecError, Limits, Patch};
use ro_opc::{Family, OpcError, Package};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

const TYPES: &str = r#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Override PartName="/word/document.xml" ContentType="application/main+xml"/></Types>"#;
const RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;
const DOC_RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="urn:t/hyperlink" Target="https://example.org/" TargetMode="External"/><Relationship Id="rId3" Type="urn:t/image" Target="media/a.bin"/></Relationships>"#;

fn archive(parts: &[(&str, &[u8], CompressionMethod)]) -> Vec<u8> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data, method) in parts {
        let options = SimpleFileOptions::default().compression_method(*method);
        writer.start_file(*name, options).unwrap();
        writer.write_all(data).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

fn sample() -> Vec<u8> {
    let media: Vec<u8> = (0..=255).cycle().take(5000).collect();
    archive(&[
        (
            "[Content_Types].xml",
            TYPES.as_bytes(),
            CompressionMethod::Deflated,
        ),
        ("_rels/.rels", RELS.as_bytes(), CompressionMethod::Stored),
        (
            "word/document.xml",
            "<d>Июнь</d>".as_bytes(),
            CompressionMethod::Deflated,
        ),
        (
            "word/_rels/document.xml.rels",
            DOC_RELS.as_bytes(),
            CompressionMethod::Deflated,
        ),
        ("word/media/a.bin", &media, CompressionMethod::Stored),
        (
            "custom/unknown.dat",
            b"\x00\x01unknown",
            CompressionMethod::Deflated,
        ),
    ])
}

fn open(bytes: Vec<u8>) -> Result<Package, OpcError> {
    Package::open(bytes, Limits::default())
}

/// Сжатые байты записи, прочитанные в обход `Package`.
fn raw(bytes: &[u8], name: &str) -> Vec<u8> {
    let mut archive = ZipArchive::new(Cursor::new(bytes)).unwrap();
    let index = (0..archive.len())
        .find(|index| archive.by_index_raw(*index).unwrap().name().unwrap() == name)
        .unwrap();
    let mut data = Vec::new();
    archive
        .by_index_raw(index)
        .unwrap()
        .read_to_end(&mut data)
        .unwrap();
    data
}

#[test]
fn reads_parts_types_and_relationships() {
    let package = open(sample()).unwrap();
    assert_eq!(package.main_part().unwrap(), "word/document.xml");
    assert_eq!(
        package
            .content_type("word/document.xml")
            .unwrap()
            .as_deref(),
        Some("application/main+xml")
    );
    let relations = package.relationships("word/document.xml").unwrap();
    assert_eq!(relations[1].target, "word/media/a.bin");
    let traits = package.traits().unwrap();
    assert_eq!(traits.external_targets, ["https://example.org/"]);
    assert!(!traits.has_macros && !traits.has_signature);
}

#[test]
fn unchanged_package_is_byte_identical() {
    let bytes = sample();
    assert_eq!(open(bytes.clone()).unwrap().to_bytes().unwrap(), bytes);
}

#[test]
fn edit_keeps_untouched_parts_compressed_as_is() {
    let bytes = sample();
    let mut package = open(bytes.clone()).unwrap();
    let mut patch = Patch::new();
    patch.replace(3..11, "Июль");
    package.patch("word/document.xml", patch).unwrap();
    let saved = package.to_bytes().unwrap();
    let reopened = open(saved.clone()).unwrap();
    assert_eq!(
        reopened.part("word/document.xml").unwrap(),
        "<d>Июль</d>".as_bytes()
    );
    for name in [
        "[Content_Types].xml",
        "_rels/.rels",
        "word/media/a.bin",
        "custom/unknown.dat",
    ] {
        assert_eq!(
            raw(&bytes, name),
            raw(&saved, name),
            "изменилась часть {name}"
        );
    }
    assert_eq!(
        reopened.part_names().collect::<Vec<_>>(),
        package.part_names().collect::<Vec<_>>()
    );
    assert_eq!(saved, package.to_bytes().unwrap(), "запись воспроизводима");
}

/// Записанные части помечены как созданные в Unix и в Windows. Иначе тот же документ
/// получал разные байты и ревизию в зависимости от ОС.
#[test]
fn written_parts_do_not_depend_on_the_system() {
    let mut package = open(sample()).unwrap();
    let mut patch = Patch::new();
    patch.replace(3..11, "Июль");
    package.patch("word/document.xml", patch).unwrap();
    let parts = [
        ("[Content_Types].xml", TYPES.as_bytes()),
        ("_rels/.rels", RELS.as_bytes()),
        ("word/document.xml", b"<d/>".as_slice()),
    ];
    let parts = parts.map(|(name, data)| (name.to_owned(), data.to_vec()));
    let built = Package::from_parts(parts, Limits::default()).unwrap();
    for bytes in [package.to_bytes().unwrap(), built.to_bytes().unwrap()] {
        let mut archive = ZipArchive::new(Cursor::new(bytes)).unwrap();
        for index in 0..archive.len() {
            let entry = archive.by_index_raw(index).unwrap();
            // Имя читаем байтами: система неизменённых частей образца зависит от ОС сборки.
            let name = String::from_utf8_lossy(entry.name_raw()).into_owned();
            if name == "word/document.xml" {
                assert_eq!(entry.system(), zip::System::Unix, "{name}");
                assert_eq!(entry.unix_mode(), Some(0o100644), "{name}");
            }
        }
    }
}

#[test]
fn broken_patch_is_rejected_and_part_stays() {
    let mut package = open(sample()).unwrap();
    let mut patch = Patch::new();
    patch.replace(3..11, "<незакрыто>");
    assert!(package.patch("word/document.xml", patch).is_err());
    assert_eq!(package.changed_parts().count(), 0);
}

#[test]
fn adds_and_removes_parts_with_declarations() {
    let mut package = open(sample()).unwrap();
    package
        .add_part("word/new.xml", "application/new+xml", b"<n/>".to_vec())
        .unwrap();
    let id = package
        .add_relationship("word/document.xml", "urn:t/new", "word/new.xml")
        .unwrap();
    assert_eq!(id, "rId2", "берётся первый свободный номер");
    let mut package = open(package.to_bytes().unwrap()).unwrap();
    assert_eq!(
        package.content_type("word/new.xml").unwrap().as_deref(),
        Some("application/new+xml")
    );
    assert_eq!(
        package
            .related("word/document.xml", "new")
            .unwrap()
            .as_deref(),
        Some("word/new.xml")
    );
    package
        .remove_part("word/document.xml", "word/new.xml")
        .unwrap();
    let package = open(package.to_bytes().unwrap()).unwrap();
    assert!(!package.contains("word/new.xml"));
    assert_eq!(package.related("word/document.xml", "new").unwrap(), None);
    assert!(matches!(
        package
            .clone()
            .add_part("WORD/document.xml", "x", Vec::new()),
        Err(OpcError::DuplicatePart(_))
    ));
}

#[test]
fn creates_relationship_part_when_absent() {
    let mut package = open(sample()).unwrap();
    package
        .add_relationship("custom/unknown.dat", "urn:t/x", "custom/y.xml")
        .unwrap();
    let package = open(package.to_bytes().unwrap()).unwrap();
    assert_eq!(
        package
            .related("custom/unknown.dat", "x")
            .unwrap()
            .as_deref(),
        Some("custom/y.xml")
    );
}

#[test]
fn rejects_truncated_and_duplicate_archives() {
    let bytes = sample();
    for end in (0..bytes.len()).step_by(7) {
        assert!(open(bytes[..end].to_vec()).is_err(), "принят обрезок {end}");
    }
    let same_fold = archive(&[
        (
            "[Content_Types].xml",
            TYPES.as_bytes(),
            CompressionMethod::Stored,
        ),
        ("a/B.xml", b"<a/>", CompressionMethod::Stored),
        ("A/b.xml", b"<a/>", CompressionMethod::Stored),
    ]);
    assert!(matches!(open(same_fold), Err(OpcError::DuplicatePart(_))));
    // Точный дубль собираем правкой имени: сам писатель его не допускает.
    let mut twin = archive(&[
        (
            "[Content_Types].xml",
            TYPES.as_bytes(),
            CompressionMethod::Stored,
        ),
        ("word/part1", b"one", CompressionMethod::Stored),
        ("word/part2", b"two", CompressionMethod::Stored),
    ]);
    while let Some(at) = twin.windows(10).position(|window| window == b"word/part2") {
        twin[at + 9] = b'1';
    }
    assert!(matches!(open(twin), Err(OpcError::DuplicatePart(_))));
}

#[test]
fn rejects_unsafe_names() {
    for name in ["../evil.xml", "/abs.xml", "a\\b.xml", "a//b.xml", "c:/x"] {
        let bytes = archive(&[
            (
                "[Content_Types].xml",
                TYPES.as_bytes(),
                CompressionMethod::Stored,
            ),
            (name, b"x", CompressionMethod::Stored),
        ]);
        assert!(
            matches!(open(bytes), Err(OpcError::UnsafeName(_))),
            "{name}"
        );
    }
}

#[test]
fn stops_decompression_bombs() {
    let zeros = vec![0u8; 8 << 20];
    let bomb = archive(&[
        (
            "[Content_Types].xml",
            TYPES.as_bytes(),
            CompressionMethod::Deflated,
        ),
        ("word/bomb.xml", &zeros, CompressionMethod::Deflated),
    ]);
    assert!(matches!(
        open(bomb.clone()),
        Err(OpcError::Codec(CodecError::Limit { .. }))
    ));
    let limits = Limits {
        max_ratio: u64::MAX,
        max_total_bytes: 1 << 20,
        ..Limits::default()
    };
    assert!(matches!(
        Package::open(bomb, limits),
        Err(OpcError::Codec(CodecError::Limit { .. }))
    ));
}

#[test]
fn reports_encrypted_document() {
    let mut bytes = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
    bytes.extend([0; 600]);
    assert!(matches!(open(bytes), Err(OpcError::Encrypted)));
}

#[test]
fn archives_of_other_families_are_named() {
    let family =
        |name: &str, data: &[u8]| match open(archive(&[(name, data, CompressionMethod::Stored)])) {
            Err(OpcError::Foreign(family)) => family,
            other => panic!("{:?}", other.err()),
        };
    let text: &[u8] = b"application/vnd.oasis.opendocument.text";
    assert_eq!(family("mimetype", text), Family::OpenDocument);
    for name in ["Index/Document.iwa", "Index.zip", "Talk.key/index.apxl"] {
        assert_eq!(family(name, b""), Family::IWork);
    }
    assert_eq!(family("mimetype", b"application/epub+zip"), Family::Unknown);
    assert_eq!(family("notes.txt", b"text"), Family::Unknown);
}

/// Старые программы на .NET пишут обратные косые черты, а пустую часть помечают
/// сжатой без самих данных. Excel такие файлы открывает.
#[test]
fn careless_archives_are_read_and_saved_clean() {
    let mut bytes = archive(&[
        (
            "[Content_Types].xml",
            TYPES.as_bytes(),
            CompressionMethod::Deflated,
        ),
        ("_rels\\.rels", RELS.as_bytes(), CompressionMethod::Deflated),
        ("word", b"", CompressionMethod::Stored),
        (
            "word\\document.xml",
            "<d>Июнь</d>".as_bytes(),
            CompressionMethod::Deflated,
        ),
    ]);
    // Способ сжатия пустой записи меняем с «без сжатия» на Deflate в обоих
    // заголовках: местном и в оглавлении архива.
    let mut patched = 0;
    for (sign, method, name) in [(b"PK\x03\x04", 8, 30), (b"PK\x01\x02", 10, 46)] {
        for at in 0..bytes.len().saturating_sub(name + 5) {
            let is_empty = bytes[at..].starts_with(sign)
                && bytes[at + name..].starts_with(b"word")
                && bytes[at + name + 4] != b'\\';
            if is_empty && bytes[at + method] == 0 {
                bytes[at + method] = 8;
                patched += 1;
            }
        }
    }
    assert_eq!(patched, 2);
    let mut package = Package::open(bytes, Limits::default()).unwrap();
    assert_eq!(package.main_part().unwrap(), "word/document.xml");
    assert!(package.part("word").unwrap().is_empty());
    package
        .replace("word/document.xml", "<d>Июль</d>".as_bytes().to_vec())
        .unwrap();
    let saved = Package::open(package.to_bytes().unwrap(), Limits::default()).unwrap();
    assert_eq!(
        saved.part("word/document.xml").unwrap(),
        "<d>Июль</d>".as_bytes()
    );
    let mut zip = ZipArchive::new(Cursor::new(package.to_bytes().unwrap())).unwrap();
    for index in 0..zip.len() {
        let entry = zip.by_index_raw(index).unwrap();
        assert!(!entry.name().unwrap().contains('\\'));
    }
}
