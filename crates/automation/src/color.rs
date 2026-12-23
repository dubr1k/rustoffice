//! Цвета Office: число `RGB(r, g, b)` с красным в младшем байте.

use ro_basic::Fault;
use ro_basic::value::Value;

pub(crate) fn from_value(value: &Value) -> Result<[u8; 3], Fault> {
    let own = value.whole()?;
    // Системные и автоматические цвета своего значения не имеют.
    if !(0..=0x00FF_FFFF).contains(&own) {
        return Err(Fault::ARGUMENT);
    }
    let [_, blue, green, red] = (own as u32).to_be_bytes();
    Ok([red, green, blue])
}

pub(crate) fn to_value([red, green, blue]: [u8; 3]) -> Value {
    Value::Long(i32::from_be_bytes([0, blue, green, red]))
}

/// Стандартная палитра `ColorIndex`.
const PALETTE: [u32; 56] = [
    0x000000, 0xFFFFFF, 0xFF0000, 0x00FF00, 0x0000FF, 0xFFFF00, 0xFF00FF, 0x00FFFF, 0x800000,
    0x008000, 0x000080, 0x808000, 0x800080, 0x008080, 0xC0C0C0, 0x808080, 0x9999FF, 0x993366,
    0xFFFFCC, 0xCCFFFF, 0x660066, 0xFF8080, 0x0066CC, 0xCCCCFF, 0x000080, 0xFF00FF, 0xFFFF00,
    0x00FFFF, 0x800080, 0x800000, 0x008080, 0x0000FF, 0x00CCFF, 0xCCFFFF, 0xCCFFCC, 0xFFFF99,
    0x99CCFF, 0xFF99CC, 0xCC99FF, 0xFFCC99, 0x3366FF, 0x33CCCC, 0x99CC00, 0xFFCC00, 0xFF9900,
    0xFF6600, 0x666699, 0x969696, 0x003366, 0x339966, 0x003300, 0x333300, 0x993300, 0x993366,
    0x333399, 0x333333,
];

/// Цвет палитры. `None` — номер значит «без цвета» или «автоматический».
pub(crate) fn indexed(value: &Value) -> Result<Option<[u8; 3]>, Fault> {
    let index = value.whole()?;
    if matches!(index, -4142 | -4105 | 0) {
        return Ok(None);
    }
    let own = usize::try_from(index)
        .ok()
        .and_then(|own| own.checked_sub(1));
    let own = own
        .and_then(|own| PALETTE.get(own))
        .ok_or(Fault::ARGUMENT)?;
    let [_, red, green, blue] = own.to_be_bytes();
    Ok(Some([red, green, blue]))
}

/// Ближайший номер палитры.
pub(crate) fn index(color: [u8; 3]) -> i32 {
    let far = |own: &u32| {
        let [_, red, green, blue] = own.to_be_bytes();
        let parts = [red, green, blue].into_iter().zip(color);
        parts
            .map(|(one, two)| i32::from(one.abs_diff(two)).pow(2))
            .sum::<i32>()
    };
    let mut known = PALETTE.iter().enumerate();
    let first = known
        .next()
        .map_or((0, i32::MAX), |(at, own)| (at, far(own)));
    let best = known.fold(first, |best, (at, own)| match far(own) {
        gap if gap < best.1 => (at, gap),
        _ => best,
    });
    best.0 as i32 + 1
}
