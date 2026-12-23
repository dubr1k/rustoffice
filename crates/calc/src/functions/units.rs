//! Перевод единиц измерения функцией CONVERT.

use super::Row;
use crate::eval::Call;
use crate::value::{ErrorKind, Value};

pub(super) const TABLE: &[Row] = &[("CONVERT", "sss", convert)];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Mass,
    Length,
    Time,
    Pressure,
    Force,
    Energy,
    Power,
    Magnetism,
    Temperature,
    Volume,
    Area,
    Information,
    Speed,
}

/// Единица, её род, множитель к основной и допустимость приставок.
type Unit = (&'static str, Kind, f64, bool);

const INCH: f64 = 0.0254;
const FOOT: f64 = 0.3048;
const YARD: f64 = 0.9144;
const MILE: f64 = 1609.344;
const SURVEY_MILE: f64 = 5280.0 * 1200.0 / 3937.0;
const NAUTICAL: f64 = 1852.0;
const LIGHT_YEAR: f64 = 9.460_730_472_580_8e15;
const PARSEC: f64 = 3.085_677_581_281_55e16;
const POUND: f64 = 453.592_37;
const CUBIC_INCH: f64 = INCH * INCH * INCH * 1000.0;

const UNITS: &[Unit] = &[
    ("g", Kind::Mass, 1.0, true),
    ("sg", Kind::Mass, 14_593.902_937_206_4, false),
    ("lbm", Kind::Mass, POUND, false),
    ("u", Kind::Mass, 1.660_538_782e-24, true),
    ("ozm", Kind::Mass, POUND / 16.0, false),
    ("grain", Kind::Mass, 0.064_798_91, false),
    ("cwt", Kind::Mass, POUND * 100.0, false),
    ("shweight", Kind::Mass, POUND * 100.0, false),
    ("uk_cwt", Kind::Mass, POUND * 112.0, false),
    ("lcwt", Kind::Mass, POUND * 112.0, false),
    ("hweight", Kind::Mass, POUND * 112.0, false),
    ("stone", Kind::Mass, POUND * 14.0, false),
    ("ton", Kind::Mass, POUND * 2000.0, false),
    ("uk_ton", Kind::Mass, POUND * 2240.0, false),
    ("LTON", Kind::Mass, POUND * 2240.0, false),
    ("brton", Kind::Mass, POUND * 2240.0, false),
    ("m", Kind::Length, 1.0, true),
    ("mi", Kind::Length, MILE, false),
    ("Nmi", Kind::Length, NAUTICAL, false),
    ("in", Kind::Length, INCH, false),
    ("ft", Kind::Length, FOOT, false),
    ("yd", Kind::Length, YARD, false),
    ("ang", Kind::Length, 1e-10, true),
    ("ell", Kind::Length, 1.143, false),
    ("ly", Kind::Length, LIGHT_YEAR, true),
    ("parsec", Kind::Length, PARSEC, true),
    ("pc", Kind::Length, PARSEC, true),
    ("Picapt", Kind::Length, INCH / 72.0, false),
    ("Pica", Kind::Length, INCH / 72.0, false),
    ("pica", Kind::Length, INCH / 6.0, false),
    ("survey_mi", Kind::Length, SURVEY_MILE, false),
    ("yr", Kind::Time, 31_557_600.0, false),
    ("day", Kind::Time, 86_400.0, false),
    ("d", Kind::Time, 86_400.0, false),
    ("hr", Kind::Time, 3600.0, false),
    ("mn", Kind::Time, 60.0, false),
    ("min", Kind::Time, 60.0, false),
    ("sec", Kind::Time, 1.0, true),
    ("s", Kind::Time, 1.0, true),
    ("Pa", Kind::Pressure, 1.0, true),
    ("p", Kind::Pressure, 1.0, true),
    ("atm", Kind::Pressure, 101_325.0, true),
    ("at", Kind::Pressure, 101_325.0, true),
    ("mmHg", Kind::Pressure, 133.322, true),
    ("psi", Kind::Pressure, 6_894.757_293_168_36, false),
    ("Torr", Kind::Pressure, 101_325.0 / 760.0, false),
    ("N", Kind::Force, 1.0, true),
    ("dyn", Kind::Force, 1e-5, true),
    ("dy", Kind::Force, 1e-5, true),
    ("lbf", Kind::Force, 4.448_221_615_260_5, false),
    ("pond", Kind::Force, 9.806_65e-3, true),
    ("J", Kind::Energy, 1.0, true),
    ("e", Kind::Energy, 1e-7, true),
    ("c", Kind::Energy, 4.184, true),
    ("cal", Kind::Energy, 4.1868, true),
    ("eV", Kind::Energy, 1.602_176_487e-19, true),
    ("ev", Kind::Energy, 1.602_176_487e-19, true),
    ("HPh", Kind::Energy, 2_684_519.537_696_17, false),
    ("hh", Kind::Energy, 2_684_519.537_696_17, false),
    ("Wh", Kind::Energy, 3600.0, true),
    ("wh", Kind::Energy, 3600.0, true),
    ("flb", Kind::Energy, 1.355_817_948_331_4, false),
    ("BTU", Kind::Energy, 1_055.055_852_62, false),
    ("btu", Kind::Energy, 1_055.055_852_62, false),
    ("HP", Kind::Power, 745.699_871_582_27, false),
    ("h", Kind::Power, 745.699_871_582_27, false),
    ("PS", Kind::Power, 735.498_75, false),
    ("W", Kind::Power, 1.0, true),
    ("w", Kind::Power, 1.0, true),
    ("T", Kind::Magnetism, 1.0, true),
    ("ga", Kind::Magnetism, 1e-4, true),
    ("C", Kind::Temperature, 1.0, false),
    ("cel", Kind::Temperature, 1.0, false),
    ("F", Kind::Temperature, 1.0, false),
    ("fah", Kind::Temperature, 1.0, false),
    ("K", Kind::Temperature, 1.0, true),
    ("kel", Kind::Temperature, 1.0, true),
    ("Rank", Kind::Temperature, 1.0, false),
    ("Reau", Kind::Temperature, 1.0, false),
    ("tsp", Kind::Volume, CUBIC_INCH * 231.0 / 768.0, false),
    ("tspm", Kind::Volume, 0.005, false),
    ("tbs", Kind::Volume, CUBIC_INCH * 231.0 / 256.0, false),
    ("oz", Kind::Volume, CUBIC_INCH * 231.0 / 128.0, false),
    ("cup", Kind::Volume, CUBIC_INCH * 231.0 / 16.0, false),
    ("pt", Kind::Volume, CUBIC_INCH * 231.0 / 8.0, false),
    ("us_pt", Kind::Volume, CUBIC_INCH * 231.0 / 8.0, false),
    ("uk_pt", Kind::Volume, 0.568_261_25, false),
    ("qt", Kind::Volume, CUBIC_INCH * 231.0 / 4.0, false),
    ("uk_qt", Kind::Volume, 1.136_522_5, false),
    ("gal", Kind::Volume, CUBIC_INCH * 231.0, false),
    ("uk_gal", Kind::Volume, 4.546_09, false),
    ("l", Kind::Volume, 1.0, true),
    ("L", Kind::Volume, 1.0, true),
    ("lt", Kind::Volume, 1.0, true),
    ("ang3", Kind::Volume, 1e-27, true),
    ("barrel", Kind::Volume, CUBIC_INCH * 231.0 * 42.0, false),
    ("bushel", Kind::Volume, CUBIC_INCH * 2150.42, false),
    ("ft3", Kind::Volume, CUBIC_INCH * 1728.0, false),
    ("in3", Kind::Volume, CUBIC_INCH, false),
    (
        "ly3",
        Kind::Volume,
        LIGHT_YEAR * LIGHT_YEAR * LIGHT_YEAR * 1000.0,
        false,
    ),
    ("m3", Kind::Volume, 1000.0, true),
    ("mi3", Kind::Volume, MILE * MILE * MILE * 1000.0, false),
    ("yd3", Kind::Volume, YARD * YARD * YARD * 1000.0, false),
    (
        "Nmi3",
        Kind::Volume,
        NAUTICAL * NAUTICAL * NAUTICAL * 1000.0,
        false,
    ),
    ("Picapt3", Kind::Volume, CUBIC_INCH / 373_248.0, false),
    ("Pica3", Kind::Volume, CUBIC_INCH / 373_248.0, false),
    ("GRT", Kind::Volume, CUBIC_INCH * 172_800.0, false),
    ("regton", Kind::Volume, CUBIC_INCH * 172_800.0, false),
    ("MTON", Kind::Volume, CUBIC_INCH * 69_120.0, false),
    ("uk_acre", Kind::Area, 4_046.856_422_4, false),
    (
        "us_acre",
        Kind::Area,
        SURVEY_MILE * SURVEY_MILE / 640.0,
        false,
    ),
    ("ang2", Kind::Area, 1e-20, true),
    ("ar", Kind::Area, 100.0, true),
    ("ft2", Kind::Area, FOOT * FOOT, false),
    ("ha", Kind::Area, 10_000.0, false),
    ("in2", Kind::Area, INCH * INCH, false),
    ("ly2", Kind::Area, LIGHT_YEAR * LIGHT_YEAR, false),
    ("m2", Kind::Area, 1.0, true),
    ("Morgen", Kind::Area, 2500.0, false),
    ("mi2", Kind::Area, MILE * MILE, false),
    ("Nmi2", Kind::Area, NAUTICAL * NAUTICAL, false),
    ("Picapt2", Kind::Area, INCH * INCH / 5184.0, false),
    ("Pica2", Kind::Area, INCH * INCH / 5184.0, false),
    ("yd2", Kind::Area, YARD * YARD, false),
    ("bit", Kind::Information, 1.0, true),
    ("byte", Kind::Information, 8.0, true),
    ("admkn", Kind::Speed, 0.514_773_333_333_333, false),
    ("kn", Kind::Speed, 1852.0 / 3600.0, false),
    ("m/h", Kind::Speed, 1.0 / 3600.0, true),
    ("m/hr", Kind::Speed, 1.0 / 3600.0, true),
    ("m/s", Kind::Speed, 1.0, true),
    ("m/sec", Kind::Speed, 1.0, true),
    ("mph", Kind::Speed, MILE / 3600.0, false),
];

const PREFIXES: &[(&str, i32)] = &[
    ("Y", 24),
    ("Z", 21),
    ("E", 18),
    ("P", 15),
    ("T", 12),
    ("G", 9),
    ("M", 6),
    ("k", 3),
    ("h", 2),
    ("da", 1),
    ("e", 1),
    ("d", -1),
    ("c", -2),
    ("m", -3),
    ("u", -6),
    ("n", -9),
    ("p", -12),
    ("f", -15),
    ("a", -18),
    ("z", -21),
    ("y", -24),
];

const BINARY: &[(&str, i32)] = &[
    ("Yi", 80),
    ("Zi", 70),
    ("Ei", 60),
    ("Pi", 50),
    ("Ti", 40),
    ("Gi", 30),
    ("Mi", 20),
    ("ki", 10),
];

/// Находит единицу вместе с приставкой.
fn find(name: &str) -> Option<(&'static str, Kind, f64)> {
    if let Some((unit, kind, scale, _)) = UNITS.iter().find(|unit| unit.0 == name) {
        return Some((unit, *kind, *scale));
    }
    let unit_after = |prefix: &str| {
        let rest = name.strip_prefix(prefix)?;
        UNITS.iter().find(|unit| unit.0 == rest && unit.3)
    };
    for (prefix, power) in BINARY {
        if let Some((unit, Kind::Information, scale, _)) = unit_after(prefix) {
            return Some((unit, Kind::Information, scale * 2f64.powi(*power)));
        }
    }
    PREFIXES.iter().find_map(|(prefix, power)| {
        let (unit, kind, scale, _) = unit_after(prefix)?;
        // У площади и объёма приставка относится к метру, а не к его степени.
        let power = match *unit {
            "m2" | "ang2" => power * 2,
            "m3" | "ang3" => power * 3,
            _ => *power,
        };
        Some((*unit, *kind, scale * 10f64.powi(power)))
    })
}

fn to_kelvin(unit: &str, value: f64) -> f64 {
    match unit {
        "C" | "cel" => value + 273.15,
        "F" | "fah" => (value + 459.67) / 1.8,
        "Rank" => value / 1.8,
        "Reau" => value * 1.25 + 273.15,
        _ => value,
    }
}

fn from_kelvin(unit: &str, value: f64) -> f64 {
    match unit {
        "C" | "cel" => value - 273.15,
        "F" | "fah" => value * 1.8 - 459.67,
        "Rank" => value * 1.8,
        "Reau" => (value - 273.15) / 1.25,
        _ => value,
    }
}

fn convert(call: &mut Call<'_, '_>) -> Result<Value, ErrorKind> {
    let value = call.number(0)?;
    let (from, to) = (call.text(1)?, call.text(2)?);
    // `^` в записи степеней необязателен: m^2 и m2.
    let (from, to) = (from.replace('^', ""), to.replace('^', ""));
    let (unit_a, kind_a, scale_a) = find(&from).ok_or(ErrorKind::Na)?;
    let (unit_b, kind_b, scale_b) = find(&to).ok_or(ErrorKind::Na)?;
    if kind_a != kind_b {
        return Err(ErrorKind::Na);
    }
    if kind_a == Kind::Temperature {
        if unit_a == unit_b && scale_a == scale_b {
            return Ok(Value::number(value));
        }
        let kelvin = to_kelvin(unit_a, value * scale_a);
        return Ok(Value::number(crate::numeric::round15(
            from_kelvin(unit_b, kelvin) / scale_b,
        )));
    }
    Ok(Value::number(value * (scale_a / scale_b)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_unique_and_prefixes_resolve() {
        for (index, unit) in UNITS.iter().enumerate() {
            assert!(
                UNITS[index + 1..].iter().all(|other| other.0 != unit.0),
                "{}",
                unit.0
            );
        }
        assert_eq!(find("km").unwrap().2, 1000.0);
        assert_eq!(find("cm2").unwrap().2, 1e-4);
        assert_eq!(find("kibyte").unwrap().2, 8192.0);
        assert!(find("kft").is_none());
    }
}
