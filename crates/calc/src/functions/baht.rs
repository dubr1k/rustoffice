//! Сумма прописью на тайском для BAHTTEXT.

const DIGITS: [&str; 10] = [
    "ศูนย์",
    "หนึ่ง",
    "สอง",
    "สาม",
    "สี่",
    "ห้า",
    "หก",
    "เจ็ด",
    "แปด",
    "เก้า",
];
const PLACES: [&str; 6] = ["", "สิบ", "ร้อย", "พัน", "หมื่น", "แสน"];

fn group(number: u64, has_higher: bool) -> String {
    let mut output = String::new();
    for place in (0..6).rev() {
        let digit = (number / 10u64.pow(place)) % 10;
        let place = place as usize;
        match (digit, place) {
            (0, _) => {}
            (1, 1) => output.push_str(PLACES[1]),
            (2, 1) => {
                output.push_str("ยี่");
                output.push_str(PLACES[1]);
            }
            // Единица на конце составного числа читается иначе.
            (1, 0) if number > 1 || has_higher => output.push_str("เอ็ด"),
            _ => {
                output.push_str(DIGITS[digit as usize]);
                output.push_str(PLACES[place]);
            }
        }
    }
    output
}

fn whole(number: u64) -> String {
    if number == 0 {
        return String::new();
    }
    let (high, low) = (number / 1_000_000, number % 1_000_000);
    let mut output = whole(high);
    if high > 0 {
        output.push_str("ล้าน");
    }
    output.push_str(&group(low, high > 0));
    output
}

pub(super) fn spell(amount: f64) -> String {
    let cents = (amount.abs() * 100.0).round().min(1e18) as u64;
    let (baht, satang) = (cents / 100, cents % 100);
    let mut output = String::new();
    if amount < 0.0 && cents > 0 {
        output.push_str("ลบ");
    }
    if baht > 0 || satang == 0 {
        output.push_str(&if baht == 0 {
            DIGITS[0].to_owned()
        } else {
            whole(baht)
        });
        output.push_str("บาท");
    }
    if satang == 0 {
        output.push_str("ถ้วน");
    } else {
        output.push_str(&group(satang, false));
        output.push_str("สตางค์");
    }
    output
}

#[cfg(test)]
mod tests {
    #[test]
    fn spells_documented_example() {
        assert_eq!(super::spell(1234.0), "หนึ่งพันสองร้อยสามสิบสี่บาทถ้วน");
        assert_eq!(super::spell(21.25), "ยี่สิบเอ็ดบาทยี่สิบห้าสตางค์");
    }
}
