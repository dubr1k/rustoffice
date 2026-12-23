use std::ops::Range;

/// Место участника. Каждый берёт новые номера абзацев, фигур и листов из
/// своего промежутка, поэтому одновременные вставки не получают один номер.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    Default,
    serde::Serialize,
    serde::Deserialize,
)]
pub struct Lane(u32);

impl Lane {
    /// Столько мест, чтобы номера помещались в 31 разряд.
    pub const COUNT: u32 = 128;
    const SIZE: u32 = 1 << 24;

    /// Последнее место, которое достаётся человеку. Остальные заняты
    /// черновиками.
    pub const LAST: u32 = Self::COUNT / 2 - 1;

    /// Ведущий и любой документ, который правит один человек.
    pub const HOST: Self = Self(0);

    pub fn new(number: u32) -> Option<Self> {
        (number < Self::COUNT).then_some(Self(number))
    }

    /// Место черновика: предложения помощника или агента, которое собирают
    /// рядом с документом этого участника. У каждого оно своё.
    pub fn draft(self) -> Self {
        Self(Self::COUNT - 1 - self.0 % (Self::LAST + 1))
    }

    pub fn number(self) -> u32 {
        self.0
    }

    /// Промежуток номеров участника.
    pub fn range(self) -> Range<u32> {
        let start = self.0 * Self::SIZE;
        start..start + Self::SIZE
    }

    pub fn owns(self, id: u32) -> bool {
        id / Self::SIZE == self.0
    }

    /// Номер после самого большого из занятых. Если промежуток кончился,
    /// берётся первый свободный.
    pub fn next(self, used: impl IntoIterator<Item = u32>) -> u32 {
        let range = self.range();
        free(&range, used).unwrap_or(range.end)
    }

    /// То же для номеров, которым Word отводит 15 разрядов: списков и сносок.
    /// Половина достаётся ведущему, остальные делят вторую.
    pub fn next_short(self, used: impl IntoIterator<Item = u32>) -> u32 {
        let used: Vec<u32> = used.into_iter().collect();
        let (half, part) = (1 << 14, (1 << 14) / Self::COUNT);
        let range = match self.0 {
            0 => 0..half,
            number => half + number * part..half + (number + 1) * part,
        };
        free(&range, used.iter().copied()).unwrap_or_else(|| self.next(used))
    }
}

fn free(range: &Range<u32>, used: impl IntoIterator<Item = u32>) -> Option<u32> {
    let used = used.into_iter().filter(|id| range.contains(id));
    let mut own: Vec<u32> = used.collect();
    let next = own.iter().max().map_or(range.start, |last| last + 1);
    if range.contains(&next) {
        return Some(next);
    }
    own.sort_unstable();
    own.dedup();
    let mut all = range.clone().zip(own);
    all.find(|(id, used)| id != used).map(|(id, _)| id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lanes_do_not_share_ids() {
        let first = Lane::HOST;
        let second = Lane::new(1).unwrap();
        assert_eq!(first.next([0, 1, 5, 20_000_000]), 6);
        assert_eq!(second.next([0, 1, 5]), Lane::SIZE);
        assert_eq!(second.next([5, Lane::SIZE + 2]), Lane::SIZE + 3);
        assert_eq!(first.next([0, 1, Lane::SIZE - 1]), 2);
        assert_eq!(first.next_short([0, 7]), 8);
        assert_eq!(second.next_short([0, 7]), (1 << 14) + 128);
        assert!(Lane::HOST.draft().next_short([0]) < 1 << 15);
        assert_eq!(Lane::new(Lane::COUNT), None);
        let last = Lane::new(Lane::LAST).unwrap();
        assert_eq!(last.draft(), Lane::new(Lane::LAST + 1).unwrap());
    }
}
