use ro_i18n::Phrase;

/// Как слайды ложатся на бумагу.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Layout {
    /// Слайд на странице своего размера.
    #[default]
    Slides,
    /// Слайд, а под ним его заметки, на листе A4.
    Notes,
    /// Несколько слайдов на листе A4 в столько столбцов и строк.
    Handout(u8, u8),
}

impl Layout {
    pub const ALL: [Self; 7] = [
        Self::Slides,
        Self::Notes,
        Self::Handout(1, 2),
        Self::Handout(1, 3),
        Self::Handout(2, 2),
        Self::Handout(2, 3),
        Self::Handout(3, 3),
    ];

    /// Имя для машинных интерфейсов.
    pub fn id(self) -> &'static str {
        match self {
            Self::Slides => "slides",
            Self::Notes => "notes",
            Self::Handout(1, 2) => "handout2",
            Self::Handout(1, _) => "handout3",
            Self::Handout(2, 2) => "handout4",
            Self::Handout(2, _) => "handout6",
            Self::Handout(..) => "handout9",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|layout| layout.id() == id)
    }

    pub fn name(self) -> Phrase {
        match self {
            Self::Slides => Phrase::new("Слайды", "Slides"),
            Self::Notes => Phrase::new("Страницы заметок", "Notes pages"),
            Self::Handout(1, 2) => Phrase::new("По 2 слайда на листе", "2 slides per page"),
            Self::Handout(1, _) => Phrase::new(
                "По 3 слайда на листе с местом для записей",
                "3 slides per page with room for notes",
            ),
            Self::Handout(2, 2) => Phrase::new("По 4 слайда на листе", "4 slides per page"),
            Self::Handout(2, _) => Phrase::new("По 6 слайдов на листе", "6 slides per page"),
            Self::Handout(..) => Phrase::new("По 9 слайдов на листе", "9 slides per page"),
        }
    }
}
