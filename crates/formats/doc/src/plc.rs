//! Перечень мест в тексте с данными у каждого.

use ro_codecs::bytes::Bytes;

#[derive(Debug, Clone, Default)]
pub struct Plc<'a> {
    /// На одно место больше, чем данных: последнее закрывает перечень.
    pub places: Vec<u32>,
    /// Сколько первых мест идут по порядку. Дальше участки накладывались бы
    /// друг на друга.
    sorted: usize,
    data: &'a [u8],
    size: usize,
}

impl<'a> Plc<'a> {
    /// `size` — размер данных одного места.
    pub fn new(data: &'a [u8], size: usize) -> Self {
        let count = data.len().saturating_sub(4) / (4 + size);
        let mut input = Bytes::new(data);
        let places: Vec<u32> = (0..=count).map_while(|_| input.u32()).collect();
        let breaks = places.windows(2).position(|pair| pair[0] > pair[1]);
        Self {
            sorted: breaks.map_or(places.len(), |place| place + 1),
            places,
            data: input.rest(),
            size,
        }
    }

    pub fn len(&self) -> usize {
        self.places.len().saturating_sub(1)
    }

    pub fn data(&self, index: usize) -> Bytes<'a> {
        let start = index.saturating_mul(self.size);
        let own = self.data.get(start..start.saturating_add(self.size));
        Bytes::new(own.unwrap_or_default())
    }

    /// Начало и конец участка.
    pub fn range(&self, index: usize) -> Option<(u32, u32)> {
        let places = &self.places[..self.sorted];
        Some((*places.get(index)?, *places.get(index + 1)?))
    }

    /// Места с данными, без закрывающего.
    pub fn iter(&self) -> impl Iterator<Item = (u32, Bytes<'a>)> {
        (0..self.len()).map(|index| (self.places[index], self.data(index)))
    }
}
