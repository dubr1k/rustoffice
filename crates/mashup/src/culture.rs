//! Региональные правила записи чисел и дат. Незнакомый код — ошибка, а не
//! молчаливая замена: от разделителя зависит значение.

use crate::fault::Fault;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateOrder {
    Mdy,
    Dmy,
    Ymd,
}

#[derive(Debug)]
pub struct Culture {
    pub tag: &'static str,
    /// Код языка, которому соответствует эта запись. Пусто у второй страны.
    short: &'static str,
    pub decimal: char,
    pub group: char,
    pub order: DateOrder,
    pub date_sign: char,
    /// Двенадцать названий через пробел.
    months: &'static str,
    /// Начиная с воскресенья.
    days: &'static str,
}

impl Culture {
    /// `ru-RU`, `ru`, пусто — правила `en-US`.
    pub fn find(tag: &str) -> Result<&'static Self, Fault> {
        if tag.is_empty() {
            return Ok(&ALL[0]);
        }
        let language = tag.split(['-', '_']).next().unwrap_or(tag);
        ALL.iter()
            .find(|own| own.tag.eq_ignore_ascii_case(tag))
            .or_else(|| {
                ALL.iter()
                    .find(|own| own.short.eq_ignore_ascii_case(language))
            })
            .ok_or_else(|| {
                Fault::expression(
                    format!("региональные правила {tag} не поддерживаются"),
                    format!("the culture {tag} is not supported"),
                )
            })
    }

    pub fn months(&self) -> impl Iterator<Item = &'static str> {
        self.months.split(' ')
    }

    pub fn month(&self, month: u32) -> &'static str {
        self.months().nth(month as usize - 1).unwrap_or_default()
    }

    /// Воскресенье — 0.
    pub fn day(&self, day: u32) -> &'static str {
        self.days.split(' ').nth(day as usize).unwrap_or_default()
    }

    /// Первые три буквы. Названия из цифр остаются целыми.
    pub fn short_month(&self, month: u32) -> String {
        let name = self.month(month);
        if name.starts_with(|letter: char| letter.is_ascii_digit()) {
            return name.to_owned();
        }
        name.chars().take(3).collect()
    }

    pub fn short_day(&self, day: u32) -> String {
        let count = match self.short {
            "ru" | "uk" | "be" | "kk" | "de" => 2,
            _ => 3,
        };
        self.day(day).chars().take(count).collect()
    }

    pub fn short_date(&self) -> String {
        let sign = self.date_sign;
        match self.order {
            DateOrder::Mdy => format!("M{sign}d{sign}yyyy"),
            DateOrder::Dmy => format!("dd{sign}MM{sign}yyyy"),
            DateOrder::Ymd => format!("yyyy{sign}MM{sign}dd"),
        }
    }

    pub fn long_time(&self) -> &'static str {
        if self.tag == "en-US" {
            "h:mm:ss tt"
        } else {
            "HH:mm:ss"
        }
    }

    pub fn short_time(&self) -> &'static str {
        if self.tag == "en-US" {
            "h:mm tt"
        } else {
            "HH:mm"
        }
    }
}

static ALL: [Culture; 14] = [
    Culture {
        tag: "en-US",
        short: "en",
        decimal: '.',
        group: ',',
        order: DateOrder::Mdy,
        date_sign: '/',
        months: "January February March April May June July August September October November December",
        days: "Sunday Monday Tuesday Wednesday Thursday Friday Saturday",
    },
    Culture {
        tag: "en-GB",
        short: "-",
        decimal: '.',
        group: ',',
        order: DateOrder::Dmy,
        date_sign: '/',
        months: "January February March April May June July August September October November December",
        days: "Sunday Monday Tuesday Wednesday Thursday Friday Saturday",
    },
    Culture {
        tag: "ru-RU",
        short: "ru",
        decimal: ',',
        group: '\u{a0}',
        order: DateOrder::Dmy,
        date_sign: '.',
        months: "январь февраль март апрель май июнь июль август сентябрь октябрь ноябрь декабрь",
        days: "воскресенье понедельник вторник среда четверг пятница суббота",
    },
    Culture {
        tag: "uk-UA",
        short: "uk",
        decimal: ',',
        group: '\u{a0}',
        order: DateOrder::Dmy,
        date_sign: '.',
        months: "січень лютий березень квітень травень червень липень серпень вересень жовтень листопад грудень",
        days: "неділя понеділок вівторок середа четвер п'ятниця субота",
    },
    Culture {
        tag: "be-BY",
        short: "be",
        decimal: ',',
        group: '\u{a0}',
        order: DateOrder::Dmy,
        date_sign: '.',
        months: "студзень люты сакавік красавік май чэрвень ліпень жнівень верасень кастрычнік лістапад снежань",
        days: "нядзеля панядзелак аўторак серада чацвер пятніца субота",
    },
    Culture {
        tag: "kk-KZ",
        short: "kk",
        decimal: ',',
        group: '\u{a0}',
        order: DateOrder::Dmy,
        date_sign: '.',
        months: "қаңтар ақпан наурыз сәуір мамыр маусым шілде тамыз қыркүйек қазан қараша желтоқсан",
        days: "жексенбі дүйсенбі сейсенбі сәрсенбі бейсенбі жұма сенбі",
    },
    Culture {
        tag: "de-DE",
        short: "de",
        decimal: ',',
        group: '.',
        order: DateOrder::Dmy,
        date_sign: '.',
        months: "Januar Februar März April Mai Juni Juli August September Oktober November Dezember",
        days: "Sonntag Montag Dienstag Mittwoch Donnerstag Freitag Samstag",
    },
    Culture {
        tag: "fr-FR",
        short: "fr",
        decimal: ',',
        group: '\u{202f}',
        order: DateOrder::Dmy,
        date_sign: '/',
        months: "janvier février mars avril mai juin juillet août septembre octobre novembre décembre",
        days: "dimanche lundi mardi mercredi jeudi vendredi samedi",
    },
    Culture {
        tag: "es-ES",
        short: "es",
        decimal: ',',
        group: '.',
        order: DateOrder::Dmy,
        date_sign: '/',
        months: "enero febrero marzo abril mayo junio julio agosto septiembre octubre noviembre diciembre",
        days: "domingo lunes martes miércoles jueves viernes sábado",
    },
    Culture {
        tag: "it-IT",
        short: "it",
        decimal: ',',
        group: '.',
        order: DateOrder::Dmy,
        date_sign: '/',
        months: "gennaio febbraio marzo aprile maggio giugno luglio agosto settembre ottobre novembre dicembre",
        days: "domenica lunedì martedì mercoledì giovedì venerdì sabato",
    },
    Culture {
        tag: "pt-BR",
        short: "pt",
        decimal: ',',
        group: '.',
        order: DateOrder::Dmy,
        date_sign: '/',
        months: "janeiro fevereiro março abril maio junho julho agosto setembro outubro novembro dezembro",
        days: "domingo segunda-feira terça-feira quarta-feira quinta-feira sexta-feira sábado",
    },
    Culture {
        tag: "pl-PL",
        short: "pl",
        decimal: ',',
        group: '\u{a0}',
        order: DateOrder::Dmy,
        date_sign: '.',
        months: "styczeń luty marzec kwiecień maj czerwiec lipiec sierpień wrzesień październik listopad grudzień",
        days: "niedziela poniedziałek wtorek środa czwartek piątek sobota",
    },
    Culture {
        tag: "ja-JP",
        short: "ja",
        decimal: '.',
        group: ',',
        order: DateOrder::Ymd,
        date_sign: '/',
        months: "1月 2月 3月 4月 5月 6月 7月 8月 9月 10月 11月 12月",
        days: "日曜日 月曜日 火曜日 水曜日 木曜日 金曜日 土曜日",
    },
    Culture {
        tag: "zh-CN",
        short: "zh",
        decimal: '.',
        group: ',',
        order: DateOrder::Ymd,
        date_sign: '/',
        months: "一月 二月 三月 四月 五月 六月 七月 八月 九月 十月 十一月 十二月",
        days: "星期日 星期一 星期二 星期三 星期四 星期五 星期六",
    },
];
