//! График обычных купонов. Отдельные функции Excel по-разному учитывают
//! неполный месяц и последний купон, даже когда даты совпадают.

use super::{calendar, coupon, day_count, period_length};
use crate::datetime::{self, Date};
use crate::value::ErrorKind;

/// Купонный график относительно даты расчёта.
#[derive(Debug, Clone, Copy)]
pub(super) struct Schedule {
    settlement: f64,
    maturity: f64,
    pub(super) frequency: i64,
    basis: i64,
    /// Число купонов от расчёта до погашения.
    pub(super) coupons: i64,
}

impl Schedule {
    pub(super) fn new(
        settlement: f64,
        maturity: f64,
        frequency: i64,
        basis: i64,
    ) -> Result<Self, ErrorKind> {
        if settlement >= maturity {
            return Err(ErrorKind::Num);
        }
        let (start, end) = (calendar(settlement), calendar(maturity));
        let months =
            i64::from(end.year - start.year) * 12 + i64::from(end.month) - i64::from(start.month);
        let mut coupons = (months / (12 / frequency)).max(1);
        if coupon(maturity, frequency, coupons) > settlement {
            coupons += 1;
        }
        Ok(Self {
            settlement,
            maturity,
            frequency,
            basis,
            coupons,
        })
    }

    pub(super) fn previous(self) -> f64 {
        coupon(self.maturity, self.frequency, self.coupons)
    }

    pub(super) fn next(self) -> f64 {
        coupon(self.maturity, self.frequency, self.coupons - 1)
    }

    pub(super) fn elapsed(self) -> f64 {
        self.days(self.previous(), self.settlement)
    }

    fn days(self, from: f64, to: f64) -> f64 {
        if from == to {
            return 0.0;
        }
        let days = day_count(from, to, self.basis);
        // В купонном графике 30/360 при дате начала в конце февраля
        // проверка 31-го числа предшествует замене 28/29 на 30.
        if self.basis == 0 && last_february(calendar(from)) && calendar(to).day == 31 {
            return days + 1.0;
        }
        days
    }

    /// Знаменатель доли периода в PRICE и DURATION.
    pub(super) fn period(self) -> f64 {
        period_length(self.previous(), self.next(), self.frequency, self.basis)
    }

    /// У COUPDAYS на базисе Actual/Actual собственная привязка. При движении
    /// от погашения назад короткий месяц уменьшает число следующего шага.
    /// Для начала найденного периода действует правило конца месяца.
    pub(super) fn coupon_days(self) -> f64 {
        if self.basis != 1 {
            return self.period();
        }
        let mut end = self.maturity;
        let step = 12 / self.frequency;
        // Два года включают все месяцы графика и хотя бы один невисокосный
        // февраль, если февраль входит в график. Дальше день уже не уменьшается.
        let cycles = 2 * self.frequency;
        let skip = (self.coupons - cycles - 2).max(0);
        for index in 0..=self.coupons - skip {
            if index == cycles && skip > 0 {
                let Some(moved) = datetime::add_months(calendar(end), -skip * step) else {
                    break;
                };
                end = datetime::to_serial(moved);
            }
            let start = coupon(end, self.frequency, 1);
            if start <= self.settlement {
                return end - start;
            }
            let Some(moved) = datetime::add_months(calendar(end), -step) else {
                break;
            };
            let clipped = datetime::to_serial(moved);
            // Обрезка не должна перенести конец периода за дату расчёта.
            end = if clipped <= self.settlement {
                start
            } else {
                clipped
            };
        }
        self.period()
    }

    pub(super) fn days_to_next(self) -> f64 {
        if self.basis == 0 {
            // Крайние даты могут различаться, например 28 февраля и 29 мая.
            let boundary = |date: Date| {
                if last_february(date) {
                    30.0
                } else {
                    f64::from(date.day.min(30))
                }
            };
            return self.period() - self.elapsed() + boundary(calendar(self.next()))
                - boundary(calendar(self.previous()));
        }
        self.days(self.settlement, self.next())
    }

    /// В явной формуле YIELD для единственного купона Excel берёт реальные
    /// календарные дни на всех трёх базисах Actual.
    pub(super) fn last_coupon(self) -> (f64, f64) {
        let period = match self.basis {
            1..=3 => self.maturity - self.previous(),
            _ => self.period(),
        };
        (period, self.days(self.settlement, self.maturity))
    }
}

fn last_february(date: Date) -> bool {
    date.month == 2 && date.day == datetime::days_in_month(date.year, 2)
}
