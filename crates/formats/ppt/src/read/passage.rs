//! Текст одной фигуры со всеми записями, которые к нему относятся.

use ro_codecs::bytes::Bytes;
use ro_odraw::Record;

use crate::ids;

/// Поле внутри текста.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Field {
    Number,
    Date(u8),
    FooterDate,
    Header,
    Footer,
}

#[derive(Debug, Clone, Default)]
pub(super) struct Passage<'a> {
    /// Вид текста: заголовок, содержимое, надпись.
    pub kind: u16,
    pub units: Vec<u16>,
    pub style: &'a [u8],
    pub ruler: &'a [u8],
    /// Нумерация, записанная отдельно от фигуры.
    pub numbering: Option<Record<'a>>,
    /// Место поля среди знаков.
    pub fields: Vec<(usize, Field)>,
    /// Начало, конец и запись действия.
    pub actions: Vec<(usize, usize, Record<'a>)>,
    /// Действие, у которого ещё не прочитан участок.
    action: Option<Record<'a>>,
}

/// Обычная надпись.
pub(super) const OTHER: u16 = 4;

impl<'a> Passage<'a> {
    /// Пустой текст этого вида.
    pub fn new(kind: u16) -> Self {
        Self {
            kind,
            ..Self::default()
        }
    }

    /// Учитывает запись. Незнакомые пропускаются.
    pub fn add(&mut self, record: Record<'a>) {
        let mut field = |field| {
            if let Some(at) = record.input().u32() {
                self.fields.push((at as usize, field));
            }
        };
        match record.kind {
            ids::NUMBER_FIELD => field(Field::Number),
            ids::DATE_FIELD => field(Field::Date(record.data.get(4).copied().unwrap_or(255))),
            ids::ANY_DATE_FIELD => field(Field::FooterDate),
            ids::RTF_DATE_FIELD => field(Field::Date(255)),
            ids::HEADER_FIELD => field(Field::Header),
            ids::FOOTER_FIELD => field(Field::Footer),
            ids::TEXT_HEADER => {
                self.kind = record.input().u16().unwrap_or(OTHER);
            }
            ids::TEXT_WIDE => {
                let (pairs, _) = record.data.as_chunks::<2>();
                self.units = pairs.iter().map(|own| u16::from_le_bytes(*own)).collect();
            }
            ids::TEXT_NARROW => {
                self.units = record.data.iter().map(|own| u16::from(*own)).collect();
            }
            ids::TEXT_STYLE => self.style = record.data,
            ids::RULER => self.ruler = record.data,
            // Действие по наведению показ не поддерживает.
            ids::ACTION if record.instance == 0 => self.action = Some(record),
            ids::LINK_RANGE if record.instance == 0 => {
                let mut input = record.input();
                let range = input.u32().zip(input.u32());
                if let (Some(action), Some((start, end))) = (self.action.take(), range) {
                    self.actions.push((start as usize, end as usize, action));
                }
            }
            _ => {}
        }
    }

    /// Простой текст: заметки и примечания.
    pub fn plain(&self) -> String {
        let text = String::from_utf16_lossy(&self.units);
        text.replace(['\r', '\u{B}'], "\n")
    }
}

/// Тексты, записанные подряд: каждый начинается со своего вида.
pub(super) fn list(records: Vec<Record<'_>>) -> Vec<Passage<'_>> {
    let mut output: Vec<Passage> = Vec::new();
    for record in records {
        if record.kind == ids::TEXT_HEADER {
            output.push(Passage::new(OTHER));
        }
        if let Some(last) = output.last_mut() {
            last.add(record);
        }
    }
    output
}

/// Текст внутри фигуры. `outline` — тексты слайда, записанные в документе.
pub(super) fn inside<'a>(record: &Record<'a>, outline: &[Passage<'a>]) -> Passage<'a> {
    let mut output = Passage::new(OTHER);
    for own in record.children() {
        if own.kind == ids::OUTLINE_REF {
            let index = own.input().u32().unwrap_or(u32::MAX) as usize;
            if let Some(known) = outline.get(index) {
                output = known.clone();
            }
        } else {
            output.add(own);
        }
    }
    output
}

/// Перечень участков: число знаков и описание. Оборванный перечень отдаёт то,
/// что прочитано.
pub(super) fn runs<T>(
    input: &mut Bytes,
    count: usize,
    mut read: impl FnMut(&mut Bytes) -> Option<T>,
) -> Vec<(usize, T)> {
    let mut output = Vec::new();
    let mut end = 0;
    // Последний участок захватывает и конец текста, которого в тексте нет.
    while end <= count {
        let size = input.u32();
        let Some((size, own)) = size.and_then(|size| Some((size as usize, read(input)?))) else {
            break;
        };
        end = end.saturating_add(size);
        output.push((end, own));
    }
    output
}

/// Участок, в который попадает знак.
pub(super) fn at<T>(runs: &[(usize, T)], place: usize) -> Option<&T> {
    let index = runs.partition_point(|(end, _)| *end <= place);
    runs.get(index).or(runs.last()).map(|(_, own)| own)
}
