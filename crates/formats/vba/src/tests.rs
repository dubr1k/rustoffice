//! Примеры из описания MS-OVBA и короткий собранный проект.

use ro_codecs::Limits;
use ro_compound::Storage;
use ro_macros::{ModuleKind, Program, Project, ReferenceKind};

use crate::{compression, from_bytes, from_storage, to_bytes, unwritable};

/// Несжатый контейнер: каждый кусок хранится со ссылками, но без повторов.
fn pack(text: &[u8]) -> Vec<u8> {
    let mut output = vec![1];
    for chunk in text.chunks(2048) {
        let mut body = Vec::new();
        for group in chunk.chunks(8) {
            body.push(0);
            body.extend_from_slice(group);
        }
        let header = 0xB000 | u16::try_from(body.len() - 1).unwrap();
        output.extend(header.to_le_bytes());
        output.extend(body);
    }
    output
}

fn record(id: u16, data: &[u8]) -> Vec<u8> {
    let mut output = id.to_le_bytes().to_vec();
    output.extend(u32::try_from(data.len()).unwrap().to_le_bytes());
    output.extend(data);
    output
}

fn sized(text: &str) -> Vec<u8> {
    let mut output = u32::try_from(text.len()).unwrap().to_le_bytes().to_vec();
    output.extend(text.as_bytes());
    output
}

#[test]
fn unpacks_the_examples_of_the_specification() {
    let normal = [
        0x01, 0x2F, 0xB0, 0x00, 0x23, 0x61, 0x61, 0x61, 0x62, 0x63, 0x64, 0x65, 0x82, 0x66, 0x00,
        0x70, 0x61, 0x67, 0x68, 0x69, 0x6A, 0x01, 0x38, 0x08, 0x61, 0x6B, 0x6C, 0x00, 0x20, 0x6D,
        0x6E, 0x6F, 0x70, 0x06, 0x71, 0x02, 0x70, 0x04, 0x00, 0x72, 0x73, 0x74, 0x75, 0x76, 0x10,
        0x77, 0x78, 0x79, 0x7A, 0x00, 0x2C,
    ];
    let (text, is_whole) = compression::unpack(&normal, 4096).unwrap();
    assert!(is_whole);
    assert_eq!(
        text,
        b"#aaabcdefaaaaghijaaaaaklaaamnopqaaaaaaaaaaaarstuvwxyzaaa"
    );
    let dense = [0x01, 0x03, 0xB0, 0x02, 0x61, 0x45, 0x00];
    let (text, _) = compression::unpack(&dense, 4096).unwrap();
    assert_eq!(text, [b'a'; 73]);
    assert!(compression::unpack(&dense, 10).is_none());
}

#[test]
fn reads_modules_references_and_protection() {
    let mut dir = record(0x03, &1251u16.to_le_bytes());
    dir.extend(record(0x04, b"Report"));
    dir.extend(record(0x16, b"stdole"));
    let library = "*\\G{00020430-0000-0000-C000-000000000046}#2.A#0#C:\\stdole2.tlb#OLE Automation";
    let mut own = sized(library);
    own.extend([0; 6]);
    dir.extend(record(0x0D, &own));
    // Имя модуля записано в кодировке проекта.
    let (name, _) = ro_codecs::charset::Charset::by_code_page(1251)
        .unwrap()
        .encode("Отчёт");
    dir.extend(record(0x19, &name));
    dir.extend(record(0x1A, b"Module1"));
    dir.extend(record(0x31, &4u32.to_le_bytes()));
    dir.extend(record(0x21, &[]));
    dir.extend(record(0x2B, &[]));
    dir.extend(record(0x10, &[]));

    let code = b"Attribute VB_Name = \"Report\"\r\nSub Run()\r\nEnd Sub\r\n";
    let mut stream = vec![0; 4];
    stream.extend(pack(code));
    let mut root = Storage::default();
    root.set_stream("VBA/dir", pack(&dir));
    root.set_stream("VBA/Module1", stream);
    root.set_stream(
        "PROJECT",
        b"ID=\"{0}\"\r\nCMG=\"0705D8E3D8EDDBF1DBF1DBF1DBF1\"\r\n".to_vec(),
    );

    let project = from_storage(&root, &Limits::default());
    assert!(!project.is_damaged && !project.protection.is_closed());
    assert_eq!(project.name, "Report");
    assert_eq!(project.references[0].name, "stdole");
    assert_eq!(project.references[0].kind, ReferenceKind::Library);
    assert_eq!(project.references[0].version, "2.10");
    assert_eq!(project.references[0].title, "OLE Automation");
    let module = project.module("отчёт").unwrap();
    assert_eq!(module.kind, ModuleKind::Procedural);
    assert_eq!(module.code, "Sub Run()\nEnd Sub\n");
    assert!(module.has_code() && !module.is_damaged);
}

#[test]
fn keeps_a_project_that_cannot_be_read() {
    let project = from_storage(&Storage::default(), &Limits::default());
    assert!(project.is_damaged && project.modules.is_empty());
}

#[test]
fn packed_data_comes_back() {
    let code = "    Range(\"A1\").Value = 1\r\n".repeat(900);
    let noise: Vec<u8> = (0..9000u32).map(|own| ((own * own) >> 3) as u8).collect();
    for data in [&b""[..], b"a", code.as_bytes(), &noise] {
        let packed = compression::pack(data);
        let (back, is_whole) = compression::unpack(&packed, 1 << 20).unwrap();
        assert!(is_whole);
        assert_eq!(back, data);
    }
    assert!(compression::pack(code.as_bytes()).len() < code.len() / 5);
}

#[test]
fn new_project_is_written_and_edited_again() {
    let limits = Limits::default();
    let own = Project::blank(Program::Excel)
        .with_module("Module1", ModuleKind::Procedural, "Sub A()\nEnd Sub")
        .unwrap()
        .with_module("Счёт", ModuleKind::Class, "' Итог")
        .unwrap();
    let first = from_bytes(&to_bytes(&own, &limits).unwrap(), &limits);
    assert!(first.says_same(&own) && !first.protection.is_closed());
    assert_eq!(first.code_page, 1251);
    assert_eq!(first.references.len(), 2);
    // Нетронутый проект остаётся прежними байтами.
    assert_eq!(to_bytes(&first, &limits).unwrap(), first.source.to_vec());

    let next = first
        .renamed("Module1", "Start")
        .and_then(|own| own.without("Счёт"))
        .and_then(|own| own.with_module("Module1", ModuleKind::Procedural, "' новый"))
        .and_then(|own| own.with_code("ThisWorkbook", "Private x As Long"))
        .unwrap();
    let second = from_bytes(&to_bytes(&next, &limits).unwrap(), &limits);
    assert!(second.says_same(&next));
    let kinds: Vec<_> = second.modules.iter().map(|own| own.kind).collect();
    assert_eq!(
        kinds,
        [
            ModuleKind::Document,
            ModuleKind::Procedural,
            ModuleKind::Procedural
        ]
    );
}

#[test]
fn names_the_character_the_project_cannot_store() {
    let own = Project::blank(Program::Word)
        .with_module("Main", ModuleKind::Procedural, "' Да \u{1F600}")
        .unwrap();
    assert_eq!(unwritable(&own), Some(("Main".to_owned(), '\u{1F600}')));
    assert!(to_bytes(&own, &Limits::default()).is_err());
}
