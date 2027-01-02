use std::sync::Arc;

use ro_i18n::Language;

use crate::culture::Culture;
use crate::eval::{Env, Eval};
use crate::fault::Fault;
use crate::host::Host;
use crate::syntax::{Expr, parse};
use crate::table::Table;
use crate::value::{Cell, Value};

/// Стек рабочего потока. Память занимает только использованная часть.
const STACK: usize = 512 << 20;

#[derive(Debug, Clone)]
pub struct Limits {
    /// Сколько ячеек можно создать за один расчёт вместе с промежуточными.
    pub cells: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self { cells: 400_000_000 }
    }
}

/// Запросы одной книги. Они видят друг друга по именам.
#[derive(Debug, Clone)]
pub struct Document {
    queries: Vec<(Arc<str>, String)>,
    /// Правила чтения чисел и дат, если запрос не указал свои.
    pub culture: String,
    pub language: Language,
    pub limits: Limits,
}

/// Ошибка с именем шага, на котором запрос остановился.
#[derive(Debug, Clone, PartialEq)]
pub struct Failure {
    pub step: Option<String>,
    pub fault: Fault,
}

impl Document {
    pub fn new(language: Language) -> Self {
        Self {
            queries: Vec::new(),
            culture: language.pick("ru-RU", "en-US").to_owned(),
            language,
            limits: Limits::default(),
        }
    }

    pub fn add(&mut self, name: &str, text: &str) {
        self.queries.retain(|(own, _)| &**own != name);
        self.queries.push((name.into(), text.to_owned()));
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.queries.iter().map(|(name, _)| &**name)
    }

    /// Имена шагов внешнего `let`.
    pub fn steps(text: &str) -> Result<Vec<String>, Fault> {
        Ok(match parse(text)? {
            Expr::Let(steps, _) => steps.iter().map(|(name, _)| name.to_string()).collect(),
            _ => Vec::new(),
        })
    }

    /// Вычисляет запрос целиком.
    pub fn evaluate(
        &self,
        name: &str,
        host: &dyn Host,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Result<Value, Failure> {
        self.run(name, None, host, stop)
    }

    /// Вычисляет запрос до указанного шага.
    pub fn evaluate_step(
        &self,
        name: &str,
        step: &str,
        host: &dyn Host,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Result<Value, Failure> {
        self.run(name, Some(step), host, stop)
    }

    fn run(
        &self,
        name: &str,
        step: Option<&str>,
        host: &dyn Host,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Result<Value, Failure> {
        let plain = |fault| Failure { step: None, fault };
        std::thread::scope(|scope| {
            let work = std::thread::Builder::new()
                .name("mashup".to_owned())
                .stack_size(STACK)
                .spawn_scoped(scope, || self.compute(name, step, host, stop));
            let crash = || {
                plain(Fault::stop(
                    "расчёт запроса прервался",
                    "the query evaluation was interrupted",
                ))
            };
            work.map_err(|_| crash())?.join().map_err(|_| crash())?
        })
    }

    fn compute(
        &self,
        name: &str,
        step: Option<&str>,
        host: &dyn Host,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Result<Value, Failure> {
        let plain = |fault| Failure { step: None, fault };
        let culture = Culture::find(&self.culture).map_err(plain)?;
        let unknown = || {
            plain(Fault::expression(
                format!("запрос {name} не найден"),
                format!("the query {name} wasn't found"),
            ))
        };
        let place = self
            .queries
            .iter()
            .position(|(own, _)| &**own == name)
            .ok_or_else(unknown)?;
        let main = parse(&self.queries[place].1).map_err(plain)?;
        // Ошибка разбора другого запроса всплывёт, только если к нему обратятся.
        let bindings: Vec<(Arc<str>, Expr)> = self
            .queries
            .iter()
            .enumerate()
            .map(|(at, (name, text))| {
                let expr = if at == place {
                    main.clone()
                } else {
                    parse(text).unwrap_or_else(|fault| broken(name, &fault, self.language))
                };
                (name.clone(), expr)
            })
            .collect();
        let root = Env::default().with_bindings(bindings.into());
        let stop = || stop();
        let mut eval = Eval::new(host, culture, self.language, self.limits.cells, &stop);
        let result = match &main {
            Expr::Let(steps, body) => {
                let scope = root.with_bindings(steps.clone());
                let result = match step {
                    Some(step) => match steps.iter().position(|(own, _)| &**own == step) {
                        Some(at) => scope.force(at, &mut eval),
                        None => Err(Fault::expression(
                            format!("шаг {step} не найден"),
                            format!("the step {step} wasn't found"),
                        )),
                    },
                    None => eval.eval(body, &scope),
                };
                result.map_err(|fault| Failure {
                    // Первый шаг с этой ошибкой и есть её источник.
                    step: (!fault.is_final())
                        .then(|| {
                            (0..steps.len())
                                .find(|at| scope.failed(*at, &fault))
                                .map(|at| steps[at].0.to_string())
                        })
                        .flatten(),
                    fault,
                })
            }
            _ if step.is_some() => Err(unknown()),
            _ => root.force(place, &mut eval).map_err(plain),
        };
        eval.release();
        result
    }
}

fn broken(name: &str, fault: &Fault, language: Language) -> Expr {
    Expr::Error(Box::new(Expr::Text(
        format!("{name}: {}", fault.message(language)).into(),
    )))
}

impl Value {
    /// Приводит ответ запроса к таблице так, как это делает загрузка на лист.
    pub fn into_table(self) -> Table {
        use crate::table::Names;
        let single = |name: &str, cells: Vec<Cell>| {
            let rows = cells.into_iter().map(|cell| Arc::from([cell])).collect();
            let names = Names::new(vec![name.into()]).unwrap_or_default();
            Table::new(names, rows)
        };
        match self {
            Self::Table(table) => table,
            Self::List(items) => single("List", items.to_vec()),
            Self::Record(record) => {
                let rows = record
                    .fields()
                    .map(|(name, cell)| Arc::from([Ok(Self::Text(name.clone())), cell.clone()]))
                    .collect();
                let names = Names::new(vec!["Name".into(), "Value".into()]).unwrap_or_default();
                Table::new(names, rows)
            }
            other => single("Value", vec![Ok(other)]),
        }
    }
}
