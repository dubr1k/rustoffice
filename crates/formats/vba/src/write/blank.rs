//! Заготовка нового проекта без модулей: их добавит общая запись.

use ro_compound::Storage;
use ro_macros::Project;

use super::listing::{record, wide};
use super::{LISTING, SETTINGS};
use crate::compression;
use crate::dir::{charset, ids};

/// Номер проекта. Office различает по нему библиотеки, а не документы, и у
/// копий файла он тоже одинаков.
const ID: &str = "{6E2B1D54-0A8F-4C37-9B61-3D5C7A40F2E9}";
/// Библиотеки, на которые ссылается каждый новый проект.
const LIBRARIES: [(&str, &str); 2] = [
    (
        "stdole",
        "*\\G{00020430-0000-0000-C000-000000000046}#2.0#0#C:\\Windows\\System32\\stdole2.tlb#OLE Automation",
    ),
    (
        "Office",
        "*\\G{2DF8D04C-5BFA-101B-BDE5-00AA0044DE52}#2.0#0#C:\\Program Files\\Common Files\\Microsoft Shared\\OFFICE16\\MSO.DLL#Microsoft Office 16.0 Object Library",
    ),
];
/// Английский язык библиотек: от него зависит только разбор имён.
const ENGLISH: u32 = 0x409;

pub fn storage(project: &Project, code_page: u16) -> Storage {
    let mut root = Storage::default();
    let name = charset(code_page).encode(&project.name).0;
    let mut dir = Vec::new();
    // 64-разрядная Windows.
    record(&mut dir, ids::SYSTEM, &3u32.to_le_bytes());
    record(&mut dir, ids::LANGUAGE, &ENGLISH.to_le_bytes());
    record(&mut dir, ids::LANGUAGE_INVOKE, &ENGLISH.to_le_bytes());
    record(&mut dir, ids::CODE_PAGE, &code_page.to_le_bytes());
    record(&mut dir, ids::NAME, &name);
    for (narrow, wide) in [
        (ids::DESCRIPTION, ids::DESCRIPTION_WIDE),
        (ids::HELP_FILE, ids::HELP_FILE_AGAIN),
    ] {
        record(&mut dir, narrow, &[]);
        record(&mut dir, wide, &[]);
    }
    record(&mut dir, ids::HELP, &[0; 4]);
    record(&mut dir, ids::LIBRARY_FLAGS, &[0; 4]);
    // Длина версии по описанию формата не считает последние два байта.
    dir.extend(ids::VERSION.to_le_bytes());
    dir.extend(4u32.to_le_bytes());
    dir.extend(1u32.to_le_bytes());
    dir.extend(0u16.to_le_bytes());
    record(&mut dir, ids::CONSTANTS, &[]);
    record(&mut dir, ids::CONSTANTS_WIDE, &[]);
    for (name, place) in LIBRARIES {
        record(&mut dir, ids::REFERENCE_NAME, name.as_bytes());
        record(&mut dir, ids::REFERENCE_NAME_WIDE, &wide(name));
        let mut own = u32::try_from(place.len())
            .unwrap_or_default()
            .to_le_bytes()
            .to_vec();
        own.extend(place.as_bytes());
        own.extend([0; 6]);
        record(&mut dir, ids::REFERENCE_LIBRARY, &own);
    }
    record(&mut dir, ids::MODULES, &[0; 2]);
    record(&mut dir, ids::COOKIE, &[0xFF; 2]);
    record(&mut dir, ids::END, &[]);
    root.set_stream(LISTING, compression::pack(&dir));

    let mut text = format!("ID=\"{ID}\"\r\nName=\"").into_bytes();
    text.extend(name);
    let rest = format!(
        "\"\r\nHelpContextID=\"0\"\r\nVersionCompatible32=\"393222000\"\r\n\
         CMG=\"{}\"\r\nDPB=\"{}\"\r\nGC=\"{}\"\r\n\r\n\
         [Host Extender Info]\r\n\
         &H00000001={{3832D640-CF90-11CF-8E43-00A0C911005A}};VBE;&H00000000\r\n\r\n\
         [Workspace]\r\n",
        conceal(0x07, &[0; 4]),
        conceal(0x0E, &[0]),
        conceal(0x15, &[0xFF]),
    );
    text.extend(rest.into_bytes());
    root.set_stream(SETTINGS, text);
    root
}

/// Маскирует значение по MS-OVBA 2.4.3.2. Начальное число у Office случайное,
/// здесь постоянное: одинаковый проект даёт одинаковый файл.
fn conceal(seed: u8, data: &[u8]) -> String {
    let key = ID.bytes().fold(0u8, u8::wrapping_add);
    let (version, hidden_key) = (seed ^ 2, seed ^ key);
    let mut output = vec![seed, version, hidden_key];
    let (mut plain, mut last, mut before) = (key, hidden_key, version);
    let filler = std::iter::repeat_n(0u8, usize::from((seed & 6) / 2));
    let size = u32::try_from(data.len()).unwrap_or_default().to_le_bytes();
    for own in filler.chain(size).chain(data.iter().copied()) {
        let hidden = own ^ before.wrapping_add(plain);
        output.push(hidden);
        (before, last, plain) = (last, hidden, own);
    }
    output.iter().map(|own| format!("{own:02X}")).collect()
}
