use std::fmt::Debug;

/// Одно условие успеха.
pub struct Check {
    pub name: String,
    /// Чем результат отличается от ожидаемого.
    pub failure: Option<String>,
}

#[derive(Default)]
pub struct Outcome {
    pub id: &'static str,
    pub checks: Vec<Check>,
    /// Что в этой среде проверить не удалось.
    pub skipped: Vec<&'static str>,
}

impl Outcome {
    pub fn equal<T: PartialEq + Debug>(&mut self, name: &str, actual: T, expected: T) {
        let failure = (actual != expected).then(|| format!("{actual:?}, ожидалось {expected:?}"));
        self.push(name, failure);
    }

    pub fn holds(&mut self, name: &str, is_true: bool) {
        self.push(name, (!is_true).then(|| "условие не выполнено".to_owned()));
    }

    pub fn fail(&mut self, name: &str, error: String) {
        self.push(name, Some(error));
    }

    fn push(&mut self, name: &str, failure: Option<String>) {
        let name = name.to_owned();
        self.checks.push(Check { name, failure });
    }

    pub fn is_passed(&self) -> bool {
        self.checks.iter().all(|check| check.failure.is_none())
    }
}
