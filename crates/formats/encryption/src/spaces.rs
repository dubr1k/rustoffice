//! Хранилище `DataSpaces`: Office по нему узнаёт, чем обработан поток с
//! документом. Содержимое одинаково у всех файлов с паролем.

use ro_compound::Storage;

const SPACE: &str = "StrongEncryptionDataSpace";
const TRANSFORM: &str = "StrongEncryptionTransform";

#[derive(Default)]
struct Record(Vec<u8>);

impl Record {
    fn number(mut self, value: u32) -> Self {
        self.0.extend(value.to_le_bytes());
        self
    }

    /// Строка UTF-16 с размером в байтах, дополненная до четырёх байтов.
    fn text(self, text: &str) -> Self {
        let units: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let mut record = self.number(units.len() as u32);
        record.0.extend(units);
        while !record.0.len().is_multiple_of(4) {
            record.0.push(0);
        }
        record
    }

    /// Версии для чтения, обновления и записи: везде 1.0.
    fn versions(self) -> Self {
        self.number(1).number(1).number(1)
    }

    /// Запись с собственным размером впереди.
    fn enclosed(self) -> Vec<u8> {
        let size = self.0.len() as u32 + 4;
        let mut bytes = size.to_le_bytes().to_vec();
        bytes.extend(self.0);
        bytes
    }
}

pub fn describe(root: &mut Storage) {
    let version = Record::default()
        .text("Microsoft.Container.DataSpaces")
        .versions();
    let entry = Record::default()
        .number(1)
        .number(0)
        .text(crate::PACKAGE)
        .text(SPACE);
    let mut map = Record::default().number(8).number(1).0;
    map.extend(entry.enclosed());
    let space = Record::default().number(8).number(1).text(TRANSFORM);
    let id = Record::default()
        .number(1)
        .text("{FF9A3F03-56EF-4613-BDD5-5A41C1D07246}");
    let mut transform = id.enclosed();
    let tail = Record::default()
        .text("Microsoft.Container.EncryptionTransform")
        .versions();
    transform.extend(tail.0);
    // Описание шифра лежит в `EncryptionInfo`, здесь оно пустое.
    transform.extend(Record::default().number(0).number(0).number(0).number(4).0);

    let folder = "\u{6}DataSpaces";
    root.set_stream(&format!("{folder}/Version"), version.0);
    root.set_stream(&format!("{folder}/DataSpaceMap"), map);
    root.set_stream(&format!("{folder}/DataSpaceInfo/{SPACE}"), space.0);
    let place = format!("{folder}/TransformInfo/{TRANSFORM}/\u{6}Primary");
    root.set_stream(&place, transform);
}
