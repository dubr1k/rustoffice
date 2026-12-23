//! Шрифты с чёрно-белыми растрами рядом с контурами.
//!
//! Calibri, Cambria, Consolas и другие шрифты Windows хранят для мелких
//! кеглей готовые растры в таблицах EBDT и EBLC. egui 0.38 считает любой
//! растр цветным значком вроде эмодзи и рисует его белым, не учитывая цвет
//! текста. На белой странице буквы пропадают, видны только лигатуры, для
//! которых растров нет. Поэтому такие таблицы убираются из каталога шрифта, и
//! буквы рисуются по контурам. Цветные шрифты с CBDT и sbix не меняются.

/// Запись каталога таблиц: метка, сумма, смещение и длина по четыре байта.
const RECORD: usize = 16;
/// Заголовок каталога перед записями.
const HEADER: usize = 12;

const BITMAPS: [&[u8; 4]; 3] = [b"EBDT", b"EBLC", b"EBSC"];
const OUTLINES: [&[u8; 4]; 3] = [b"glyf", b"CFF ", b"CFF2"];

/// Копия шрифта без растров. `None` — растров нет, кроме них ничего нет или
/// каталог повреждён: шрифт используется как есть.
///
/// Данные таблиц остаются на месте, поэтому смещения не меняются. Записи
/// каталога упорядочены по меткам, и после удаления порядок сохраняется.
pub(crate) fn without_bitmaps(data: &[u8], index: u32) -> Option<Vec<u8>> {
    let start = directory(data, index)?;
    let count = usize::from(u16_at(data, start + 4)?);
    let records = data.get(start + HEADER..start + HEADER + count * RECORD)?;
    let (records, _) = records.as_chunks::<RECORD>();
    let has =
        |record: &[u8; RECORD], tags: &[&[u8; 4]]| tags.iter().any(|tag| record.starts_with(*tag));
    if !records.iter().any(|record| has(record, &BITMAPS))
        || !records.iter().any(|record| has(record, &OUTLINES))
    {
        return None;
    }
    let kept: Vec<_> = records
        .iter()
        .filter(|record| !has(record, &BITMAPS))
        .collect();
    let mut output = data.to_vec();
    let total = u16::try_from(kept.len()).ok()?;
    output[start + 4..start + 6].copy_from_slice(&total.to_be_bytes());
    for (place, record) in kept.into_iter().enumerate() {
        let place = start + HEADER + place * RECORD;
        output[place..place + RECORD].copy_from_slice(record);
    }
    Some(output)
}

/// Начало каталога таблиц. В коллекции TTC у каждого шрифта он свой.
fn directory(data: &[u8], index: u32) -> Option<usize> {
    if !data.starts_with(b"ttcf") {
        return Some(0);
    }
    let index = usize::try_from(index).ok()?;
    let count = usize::try_from(u32_at(data, 8)?).ok()?;
    if index >= count {
        return None;
    }
    usize::try_from(u32_at(data, HEADER + index * 4)?).ok()
}

fn u16_at(data: &[u8], place: usize) -> Option<u16> {
    let bytes = data.get(place..place.checked_add(2)?)?;
    Some(u16::from_be_bytes(bytes.try_into().ok()?))
}

fn u32_at(data: &[u8], place: usize) -> Option<u32> {
    let bytes = data.get(place..place.checked_add(4)?)?;
    Some(u32::from_be_bytes(bytes.try_into().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Каталог шрифта с указанными таблицами. Содержимое — номер таблицы.
    fn font(tags: &[&[u8; 4]]) -> Vec<u8> {
        let mut data = vec![0, 1, 0, 0];
        data.extend((tags.len() as u16).to_be_bytes());
        data.extend([0; 6]);
        let body = HEADER + tags.len() * RECORD;
        for (number, tag) in tags.iter().enumerate() {
            data.extend(*tag);
            data.extend([0; 4]);
            data.extend(((body + number) as u32).to_be_bytes());
            data.extend(1_u32.to_be_bytes());
        }
        data.extend((0..tags.len()).map(|number| number as u8));
        data
    }

    /// Метки и содержимое таблиц, прочитанные по каталогу.
    fn tables(data: &[u8], start: usize) -> Vec<(Vec<u8>, u8)> {
        let count = usize::from(u16_at(data, start + 4).unwrap());
        let record = |number: usize| start + HEADER + number * RECORD;
        (0..count)
            .map(|number| {
                let place = u32_at(data, record(number) + 8).unwrap() as usize;
                (
                    data[record(number)..record(number) + 4].to_vec(),
                    data[place],
                )
            })
            .collect()
    }

    #[test]
    fn bitmaps_leave_the_directory_and_other_tables_stay() {
        let data = font(&[b"EBDT", b"EBLC", b"cmap", b"glyf", b"head"]);
        let stripped = without_bitmaps(&data, 0).unwrap();
        let expected = [(b"cmap", 2), (b"glyf", 3), (b"head", 4)];
        let expected = expected.map(|(tag, body)| (tag.to_vec(), body));
        assert_eq!(tables(&stripped, 0), expected);
        assert_eq!(stripped.len(), data.len());
    }

    #[test]
    fn fonts_without_need_are_not_copied() {
        // Нет растров, цветной шрифт, только растры.
        for tags in [
            &[b"cmap", b"glyf"][..],
            &[b"CBDT", b"CBLC", b"cmap", b"glyf"],
            &[b"EBDT", b"EBLC", b"cmap"],
        ] {
            assert_eq!(without_bitmaps(&font(tags), 0), None, "{tags:?}");
        }
        for broken in [&b""[..], b"\0\x01\0\0\0\x09", b"ttcf\0\x01\0\0\0\0\0\x05"] {
            assert_eq!(without_bitmaps(broken, 0), None);
        }
    }

    #[test]
    fn collection_changes_only_the_wanted_font() {
        let inner = font(&[b"EBDT", b"cmap", b"glyf"]);
        let mut data = b"ttcf\0\x01\0\0".to_vec();
        data.extend(2_u32.to_be_bytes());
        let first = 20_u32;
        let second = first + inner.len() as u32;
        data.extend(first.to_be_bytes());
        data.extend(second.to_be_bytes());
        data.extend(&inner);
        data.extend(&inner);
        let stripped = without_bitmaps(&data, 1).unwrap();
        let count = |place: u32| u16_at(&stripped, place as usize + 4).unwrap();
        assert_eq!((count(first), count(second)), (3, 2));
        assert_eq!(without_bitmaps(&data, 2), None);
    }
}
