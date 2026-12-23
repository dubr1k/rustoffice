//! Текст документа: знаки по порядку и место каждого в потоке.

use ro_codecs::bytes::Bytes;
use ro_codecs::charset::Charset;

use crate::DocError;
use crate::bins::Bins;
use crate::plc::Plc;
use crate::prl;

/// Кусок текста, который лежит в потоке подряд.
#[derive(Debug, Clone)]
struct Piece {
    start: u32,
    end: u32,
    place: u32,
    is_narrow: bool,
    /// Правки, которые наложили на весь кусок при быстром сохранении.
    changes: Vec<u8>,
}

/// Знаки подряд с одним оформлением.
#[derive(Debug, Clone, Copy)]
pub struct Run<'a> {
    pub start: u32,
    pub end: u32,
    pub data: &'a [u8],
    /// Правки всего куска поверх своих.
    pub changes: &'a [u8],
}

#[derive(Debug, Default)]
pub struct Text {
    pub units: Vec<u16>,
    pieces: Vec<Piece>,
}

impl Text {
    pub fn read(data: &[u8], stream: &[u8]) -> Result<Self, DocError> {
        Self::parse(data, stream).ok_or(DocError::Damaged)
    }

    fn parse(data: &[u8], stream: &[u8]) -> Option<Self> {
        let mut input = Bytes::new(data);
        let mut shared = Vec::new();
        let list = loop {
            match input.u8()? {
                1 => {
                    let size = usize::from(input.u16()?);
                    shared.push(input.take(size)?);
                }
                2 => {
                    let size = input.u32()? as usize;
                    break input.take(size.min(input.len()))?;
                }
                _ => return None,
            }
        };
        let mut text = Self::default();
        let plc = Plc::new(list, 8);
        for index in 0..plc.len() {
            let (start, end) = plc.range(index)?;
            // Куски идут без пропусков, поэтому номер знака равен его месту.
            if start as usize != text.units.len() {
                return None;
            }
            let mut own = plc.data(index);
            own.skip(2)?;
            let place = own.u32()?;
            let change = own.u16()?;
            let is_narrow = place & 0x4000_0000 != 0;
            let place = match (is_narrow, place & 0x3FFF_FFFF) {
                (true, place) => place / 2,
                (false, place) => place,
            };
            let count = (end - start) as usize;
            // Каждый знак занимает место в потоке. Больше — повреждение.
            if text.units.len() + count > stream.len().saturating_mul(4) {
                return None;
            }
            let mut source = Bytes::new(stream.get(place as usize..)?);
            if is_narrow {
                let charset = Charset::by_code_page(1252)?;
                let own = source.take(count)?;
                let units = own.iter().map(|byte| match byte {
                    0x80..=0x9F => {
                        let (symbol, _) = charset.decode(std::slice::from_ref(byte));
                        symbol.encode_utf16().next().unwrap_or(0xFFFD)
                    }
                    _ => u16::from(*byte),
                });
                text.units.extend(units);
            } else {
                let own = source.take(count.checked_mul(2)?)?;
                let (pairs, _) = own.as_chunks::<2>();
                text.units
                    .extend(pairs.iter().map(|pair| u16::from_le_bytes(*pair)));
            }
            text.pieces.push(Piece {
                start,
                end,
                place,
                is_narrow,
                changes: changes(change, &shared),
            });
        }
        Some(text)
    }

    fn piece(&self, at: u32) -> Option<&Piece> {
        let next = self.pieces.partition_point(|piece| piece.start <= at);
        let piece = self.pieces.get(next.checked_sub(1)?)?;
        (at < piece.end).then_some(piece)
    }

    pub fn unit(&self, at: u32) -> Option<u16> {
        self.units.get(at as usize).copied()
    }

    /// Правки абзаца, который заканчивается этим знаком: свои и всего куска.
    pub fn paragraph<'a>(&'a self, bins: &Bins<'a>, at: u32) -> (&'a [u8], &'a [u8]) {
        let Some(piece) = self.piece(at) else {
            return (&[], &[]);
        };
        let span = bins.find(piece.place_of(at));
        (span.map_or(&[], |span| span.data), &piece.changes)
    }

    /// Кончается ли на этом знаке участок оформления абзаца.
    pub fn is_last(&self, bins: &Bins, at: u32) -> bool {
        self.piece(at).is_some_and(|piece| {
            let place = piece.place_of(at);
            let span = bins.find(place);
            span.is_some_and(|span| span.end <= place.saturating_add(piece.width()))
        })
    }

    /// Знаки с этого места, пока не сменится оформление или не кончится
    /// участок.
    pub fn run<'a>(&'a self, bins: &Bins<'a>, at: u32, end: u32) -> Run<'a> {
        let Some(piece) = self.piece(at) else {
            return Run {
                start: at,
                end,
                data: &[],
                changes: &[],
            };
        };
        let place = piece.place_of(at);
        let width = piece.width();
        let count = (bins.next(place).saturating_sub(place)).div_ceil(width);
        Run {
            start: at,
            end: at
                .saturating_add(count.max(1))
                .min(piece.end)
                .min(end.max(at + 1)),
            data: bins.find(place).map_or(&[], |span| span.data),
            changes: &piece.changes,
        }
    }
}

impl Piece {
    fn width(&self) -> u32 {
        if self.is_narrow { 1 } else { 2 }
    }

    fn place_of(&self, at: u32) -> u32 {
        let passed = (at - self.start).saturating_mul(self.width());
        self.place.saturating_add(passed)
    }
}

/// Правка куска обычным перечнем.
fn changes(change: u16, shared: &[&[u8]]) -> Vec<u8> {
    if change & 1 != 0 {
        let own = shared.get(usize::from(change >> 1));
        return own.map(|own| own.to_vec()).unwrap_or_default();
    }
    let [low, value] = change.to_le_bytes();
    match prl::short(low >> 1) {
        Some(id) => {
            let [first, second] = id.to_le_bytes();
            vec![first, second, value]
        }
        None => Vec::new(),
    }
}
