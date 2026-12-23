//! Названия для масок дат. Выбор языка месяца не меняет номер
//! дня недели и не переключает календарь после разбора маски.

use super::{Calendar, Language, Section, Token, Unit, hijri_names};
use crate::datetime::{self, month_names, month_short_names, weekday_names, weekday_short_names};

const ARABIC_MONTHS: [&str; 12] = [
    "يناير",
    "فبراير",
    "مارس",
    "أبريل",
    "مايو",
    "يونيو",
    "يوليو",
    "أغسطس",
    "سبتمبر",
    "أكتوبر",
    "نوفمبر",
    "ديسمبر",
];
const RUSSIAN_SHORT: [&str; 12] = [
    "янв.",
    "февр.",
    "март",
    "апр.",
    "май",
    "июнь",
    "июль",
    "авг.",
    "сент.",
    "окт.",
    "нояб.",
    "дек.",
];

pub(super) struct Names<'a> {
    section: &'a Section,
    language: Language,
    russian_mac: bool,
    hijri_month_language: Option<Language>,
    weekday: usize,
    link: Link,
}

/// Связь названий месяца и дня недели в B2. Excel 16.118 для Mac берёт для
/// обоих один номер: его задаёт первое арабское название в разделе.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Link {
    /// Названий ещё не было.
    Pending,
    /// Месяц и день недели считаются по дате независимо.
    Free,
    /// Первым был месяц. День недели получает его номер, но не больше семи:
    /// для сафара это понедельник, начиная с раджаба всегда суббота.
    Month(usize),
    /// Первым был день недели. Он же стоит на месте полного названия месяца.
    Weekday,
}

impl<'a> Names<'a> {
    pub fn new(
        section: &'a Section,
        language: Language,
        platform: crate::TextPlatform,
        day: f64,
        year: i32,
    ) -> Option<Self> {
        // Ведущее арабское имя дня в B2 Excel берёт из самой даты
        // хиджры. После числовой даты использует отсчёт книги.
        let first_is_hijri_weekday = section.calendar == Some(Calendar::Hijri)
            && section.locale.is_none()
            && matches!(
                section.tokens.iter().find(|t| matches!(t, Token::Date(..))),
                Some(Token::Date(Unit::Day, 3..))
            );
        // В Excel 16.118 только первая форма даёт #ЗНАЧ! с 01.01.9000
        // хиджры. Числовую дату по-прежнему можно показать до конца книги.
        if first_is_hijri_weekday && year >= 9000 {
            return None;
        }
        let weekday_day = if day < 60.0 && first_is_hijri_weekday {
            day.max(1.0) + 1.0
        } else {
            day
        };
        Some(Self {
            section,
            language,
            russian_mac: platform.russian_mac(language),
            hijri_month_language: section.language(),
            weekday: datetime::weekday(weekday_day) as usize,
            link: Link::Pending,
        })
    }

    fn default_english(&self) -> bool {
        self.section.calendar == Some(Calendar::Gregorian) && self.section.locale.is_none()
    }

    fn shifts_first_letter(&self) -> bool {
        self.section.mac_mask
            && self.section.locale == Some(0xF419)
            && self.section.calendar != Some(Calendar::Hijri)
    }

    fn arabic(&self) -> bool {
        self.section.mac_mask && self.section.locale == Some(0x401)
    }

    pub fn month(&mut self, output: &mut String, index: usize, count: usize) {
        let lang = self.language;
        if self.shifts_first_letter() && count != 3 {
            write_name(output, &shifted(month_names(lang)[index]), count);
            return;
        }
        let name = if self.section.calendar == Some(Calendar::Hijri) {
            if self.link == Link::Weekday && count != 3 {
                output.push_str(self.date_weekday(count));
                return;
            }
            self.link = match self.link {
                // Язык после B2 оставляет арабской только краткую форму.
                Link::Pending if self.section.locale.is_none() || count == 3 => Link::Month(index),
                Link::Pending | Link::Weekday => Link::Free,
                known => known,
            };
            // Краткая форма переключает и следующие названия этого
            // месяца на арабский до конца текущего раздела.
            if count == 3 {
                self.hijri_month_language = None;
            }
            hijri_names::month(index, self.hijri_month_language)
        } else if self.arabic() {
            ARABIC_MONTHS[index]
        } else if self.default_english() {
            output.push_str(if count == 3 {
                month_short_names(Language::English)[index]
            } else {
                month_names(Language::English)[index]
            });
            return;
        } else if count == 3 {
            if self.section.mac_mask && lang == Language::Russian {
                let short = RUSSIAN_SHORT[index];
                if self.section.language().is_some() {
                    short
                } else {
                    short.trim_end_matches('.')
                }
            } else {
                month_short_names(lang)[index]
            }
        } else {
            let name = month_names(lang)[index];
            if count != 5 && self.section.genitive() && lang == Language::Russian {
                output.push_str(&datetime::russian_genitive(&name.to_lowercase()));
                return;
            }
            if self.russian_mac {
                write_name(output, &name.to_lowercase(), count);
                return;
            }
            name
        };
        write_name(output, name, count);
    }

    pub fn weekday(&mut self, count: usize) -> &'static str {
        if self.section.calendar == Some(Calendar::Hijri) {
            match self.link {
                Link::Month(index) => return hijri_names::weekday(index.min(6), count, None),
                Link::Pending if self.section.locale.is_none() => self.link = Link::Weekday,
                Link::Pending => self.link = Link::Free,
                Link::Free | Link::Weekday => {}
            }
        }
        self.date_weekday(count)
    }

    /// День недели самой даты.
    fn date_weekday(&self, count: usize) -> &'static str {
        if self.section.calendar == Some(Calendar::Hijri) || self.arabic() {
            return hijri_names::weekday(self.weekday, count, self.section.language());
        }
        let lang = if self.default_english() {
            Language::English
        } else {
            self.language
        };
        if count == 3 {
            weekday_short_names(lang)[self.weekday]
        } else {
            weekday_names(lang)[self.weekday]
        }
    }
}

/// Excel 16.118 для Mac с кодом `[$-F419]` пишет месяц в именительном падеже и
/// сдвигает код первой строчной буквы на 0x20: «январь» становится «ѯнварь».
fn shifted(name: &str) -> String {
    let name = name.to_lowercase();
    let mut symbols = name.chars();
    let first = symbols
        .next()
        .and_then(|symbol| char::from_u32(u32::from(symbol) + 0x20));
    first.into_iter().chain(symbols).collect()
}

fn write_name(output: &mut String, name: &str, count: usize) {
    if count == 5 {
        output.extend(name.chars().next());
    } else {
        output.push_str(name);
    }
}
