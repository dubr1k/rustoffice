//! SUMMARIZE и SUMMARIZECOLUMNS вместе с подытогами ROLLUP.

use std::collections::HashSet;
use std::rc::Rc;

use super::tables::{crossed, grouped, named, position};
use super::{ANY, Arguments, Function, logical, plain, table};
use crate::context::{Context, Filter};
use crate::dataset::Place;
use crate::eval::{
    Eval, Header, Line, Lines, Node, Out, Rel, Val, combinations_in, header, line_key,
};
use crate::fault::Fault;
use crate::scalar::Scalar;

pub(super) static TABLE: &[Function] = &[
    table("ADDMISSINGITEMS", 2, ANY, missing_items),
    plain("IGNORE", 1, 1, |_, _| Err(only_in_summary("IGNORE"))),
    table("NONVISUAL", 1, 1, |_, _| Err(only_in_summary("NONVISUAL"))),
    plain("ISSUBTOTAL", 1, 1, |eval, a| {
        let Some(Node::Column { place, name, .. }) = a.node(0) else {
            return Err(needs_column());
        };
        let Some(rolled) = &eval.rolled else {
            return Err(Fault::new(
                "ISSUBTOTAL допустима только внутри SUMMARIZE",
                "ISSUBTOTAL can only be used inside SUMMARIZE",
            ));
        };
        logical(rolled.iter().any(|own| own.fits(*place, name)))
    }),
    plain("ROLLUP", 1, ANY, |_, _| Err(misplaced("ROLLUP"))),
    plain("ROLLUPADDISSUBTOTAL", 2, ANY, |_, _| {
        Err(misplaced("ROLLUPADDISSUBTOTAL"))
    }),
    plain("ROLLUPGROUP", 1, ANY, |_, _| Err(misplaced("ROLLUPGROUP"))),
    plain("ROLLUPISSUBTOTAL", 2, ANY, |_, _| {
        Err(misplaced("ROLLUPISSUBTOTAL"))
    }),
    table("SUMMARIZE", 1, ANY, summarize),
    table("SUMMARIZECOLUMNS", 1, ANY, summarize_columns),
];

fn only_in_summary(name: &str) -> Fault {
    Fault::new(
        format!("{name} допустима только внутри SUMMARIZECOLUMNS"),
        format!("{name} can only be used inside SUMMARIZECOLUMNS"),
    )
}

fn misplaced(name: &str) -> Fault {
    Fault::new(
        format!("{name} допустима только среди столбцов группировки"),
        format!("{name} can only be used among the grouping columns"),
    )
}

fn needs_column() -> Fault {
    Fault::new("нужен столбец", "a column reference is required")
}

/// Вызов функции с этим именем.
fn call<'n>(node: &'n Node, name: &str) -> Option<&'n [Option<Node>]> {
    match node {
        Node::Call(function, a) if function.name == name => Some(a),
        _ => None,
    }
}

/// Столбец или `ROLLUPGROUP` из нескольких: в подытог они уходят вместе.
fn together(node: &Node) -> Result<Vec<&Node>, Fault> {
    let nodes: Vec<&Node> = match call(node, "ROLLUPGROUP") {
        Some(a) => a
            .iter()
            .map(Option::as_ref)
            .collect::<Option<_>>()
            .ok_or_else(needs_column)?,
        None => vec![node],
    };
    let is_plain = nodes.iter().all(|own| matches!(own, Node::Column { .. }));
    (is_plain && !nodes.is_empty())
        .then_some(nodes)
        .ok_or_else(needs_column)
}

fn own_header(eval: &Eval<'_>, place: Place) -> Header {
    Header {
        table: Some(eval.data.tables[place.0].name.clone()),
        name: eval.data.column(place).name.clone(),
        place: Some(place),
    }
}

/// Столбцы группировки SUMMARIZE и то, что из них сворачивает ROLLUP. Возвращает
/// и номер первого аргумента после них.
type Keys<'n> = (Vec<&'n Node>, Vec<Vec<usize>>, usize);

fn keys(a: &[Option<Node>]) -> Result<Keys<'_>, Fault> {
    let (mut keys, mut levels) = (Vec::new(), Vec::new());
    let mut at = 1;
    while let Some(node) = a.node(at) {
        if matches!(node, Node::Column { .. }) {
            keys.push(node);
        } else if let Some(own) = call(node, "ROLLUP") {
            for node in own.iter().flatten() {
                let first = keys.len();
                keys.extend(together(node)?);
                levels.push((first..keys.len()).collect());
            }
        } else {
            break;
        }
        at += 1;
    }
    Ok((keys, levels, at))
}

/// Столбцы группировки могут быть из справочников таблицы.
fn summarize(eval: &mut Eval<'_>, a: &[Option<Node>]) -> Out {
    let (keys, levels, split) = keys(a)?;
    let rel = a.table(0, eval)?;
    let groups = groups(eval, &rel, &keys)?;
    let added = named(eval, a, split)?;
    let width = groups.columns.len();
    let mut lines: Vec<Line> = Vec::new();
    // Сначала сами группы, затем подытоги от внутреннего столбца к внешнему.
    for count in (0..=levels.len()).rev() {
        let rolled: Vec<usize> = levels[count..].iter().flatten().copied().collect();
        let kept: Vec<usize> = (0..width).filter(|at| !rolled.contains(at)).collect();
        let own = match rolled.is_empty() {
            true => groups.clone(),
            false => narrowed(eval, &groups, &kept),
        };
        let names = rolled
            .iter()
            .map(|at| groups.columns[*at].clone())
            .collect();
        let before = eval.rolled.replace(names);
        let result = eval.each(&own, |eval, at| {
            let mut cells = vec![Scalar::Blank; width];
            for (place, cell) in kept.iter().zip(own.line(eval.data, at).iter()) {
                cells[*place] = cell.clone();
            }
            // Выражения считаются в фильтре своей группы.
            let context = eval.transition();
            eval.within(context, |eval| {
                for (_, node) in &added {
                    cells.push(eval.value(node)?);
                }
                Ok(())
            })?;
            eval.spend(cells.len())?;
            lines.push(cells.into());
            Ok(())
        });
        eval.rolled = before;
        result?;
    }
    let mut columns = groups.columns.to_vec();
    columns.extend(added.iter().map(|(name, _)| header(name)));
    Ok(Rel::new(columns, lines).into())
}

/// Разные сочетания выбранных столбцов. Без столбцов — одна общая группа.
fn narrowed(eval: &Eval<'_>, rel: &Rel, kept: &[usize]) -> Rel {
    let columns = kept.iter().map(|at| rel.columns[*at].clone()).collect();
    Rel::new(columns, grouped(eval, rel, kept).0)
}

fn groups(eval: &mut Eval<'_>, rel: &Rel, keys: &[&Node]) -> Result<Rel, Fault> {
    let Lines::Base { table, rows } = &rel.lines else {
        let keys: Result<Vec<usize>, Fault> = keys.iter().map(|own| position(rel, own)).collect();
        return Ok(narrowed(eval, rel, &keys?));
    };
    let mut wanted = Vec::with_capacity(keys.len());
    for node in keys {
        let place = node.place();
        let place = place.filter(|own| eval.context.routes.path(*table, own.0).is_some());
        wanted.push(place.ok_or_else(|| {
            Fault::new(
                "столбец SUMMARIZE не связан с таблицей",
                "the column in SUMMARIZE is not related to the table",
            )
        })?);
    }
    let mut seen = HashSet::new();
    let mut lines: Vec<Line> = Vec::new();
    for row in rows.iter() {
        let codes: Vec<u32> = wanted
            .iter()
            .map(|place| eval.context.code(eval.data, *table, *row, *place))
            .collect();
        if !seen.contains(&codes) {
            let cells = wanted
                .iter()
                .zip(&codes)
                .map(|(place, code)| eval.data.column(*place).values[*code as usize].clone());
            lines.push(cells.collect());
            seen.insert(codes);
        }
    }
    let columns = wanted.iter().map(|own| own_header(eval, *own)).collect();
    Ok(Rel::new(columns, lines))
}

/// Столбцы, которые сворачиваются вместе, и имя признака подытога.
struct Level {
    places: Vec<Place>,
    flag: Option<String>,
}

/// Группировка SUMMARIZECOLUMNS: простые столбцы и наборы подытогов.
#[derive(Default)]
struct Plan {
    /// Все столбцы в порядке вызова.
    places: Vec<Place>,
    rolls: Vec<Vec<Level>>,
}

impl Plan {
    /// Разбирает столбцы с места `at`. Возвращает место за ними.
    fn read(
        eval: &mut Eval<'_>,
        a: &[Option<Node>],
        mut at: usize,
        function: &str,
    ) -> Result<(Self, usize), Fault> {
        let mut output = Self::default();
        while let Some(node) = a.node(at) {
            if let Some(place) = node.place() {
                output.places.push(place);
            } else if let Some(own) = call(node, function) {
                let roll = output.levels(eval, own)?;
                output.rolls.push(roll);
            } else {
                break;
            }
            at += 1;
        }
        Ok((output, at))
    }

    fn levels(&mut self, eval: &mut Eval<'_>, a: &[Option<Node>]) -> Result<Vec<Level>, Fault> {
        let mut output = Vec::new();
        for at in (0..a.len()).step_by(2) {
            let node = a.need(at)?;
            if node.is_table() {
                return Err(Fault::new(
                    "отбор внутри подытога не поддерживается, поставьте его после столбцов",
                    "a filter inside the rollup is not supported, put it after the columns",
                ));
            }
            let places: Option<Vec<Place>> =
                together(node)?.iter().map(|own| own.place()).collect();
            let places = places.ok_or_else(needs_column)?;
            self.places.extend(&places);
            output.push(Level {
                places,
                flag: Some(a.name(at + 1, eval)?),
            });
        }
        Ok(output)
    }

    fn flags(&self) -> impl Iterator<Item = &Level> {
        let levels = self.rolls.iter().flatten();
        levels.filter(|own| own.flag.is_some())
    }

    fn headers(&self, eval: &Eval<'_>) -> Vec<Header> {
        let places = self.places.iter().map(|own| own_header(eval, *own));
        let flags = self.flags().filter_map(|own| own.flag.as_deref());
        places.chain(flags.map(header)).collect()
    }

    /// Какие столбцы сворачивает каждая часть ответа. Первая часть — без
    /// подытогов.
    fn parts(&self) -> Vec<Vec<Place>> {
        let mut output = vec![Vec::new()];
        for roll in &self.rolls {
            let mut next = Vec::with_capacity(output.len() * (roll.len() + 1));
            for count in (0..=roll.len()).rev() {
                for known in &output {
                    let own = roll[count..].iter().flat_map(|own| &own.places);
                    next.push(known.iter().chain(own).copied().collect());
                }
            }
            output = next;
        }
        output
    }

    /// Ячейки столбцов и признаков подытога.
    fn cells(&self, kept: &[Place], line: &[Scalar], rolled: &[Place]) -> Vec<Scalar> {
        let cells = self.places.iter().map(|place| {
            let at = kept.iter().position(|own| own == place);
            at.map_or(Scalar::Blank, |at| line[at].clone())
        });
        let flags = self.flags();
        let flags = flags.map(|own| Scalar::Logical(rolled.contains(&own.places[0])));
        cells.chain(flags).collect()
    }
}

/// Отборы-таблицы с места `at`.
fn filters(
    eval: &mut Eval<'_>,
    a: &[Option<Node>],
    mut at: usize,
    mut groups_only: Option<&mut Vec<Filter>>,
) -> Result<(Rc<Context>, usize), Fault> {
    let mut all = eval.context.filters.clone();
    while let Some(node) = a.node(at) {
        if let Some(inner) = call(node, "NONVISUAL") {
            let groups = groups_only
                .as_mut()
                .ok_or_else(|| only_in_summary("NONVISUAL"))?;
            let rel = inner.table(0, eval)?;
            groups.extend(eval.table_filter(&rel));
        } else if node.is_table() || matches!(node, Node::Variable(_) | Node::Variables(..)) {
            // Переменная может содержать и таблицу отбора, и имя следующего столбца.
            let Val::Table(rel) = eval.eval(node)? else {
                break;
            };
            all.extend(eval.table_filter(&rel));
        } else {
            break;
        }
        at += 1;
    }
    Ok((Rc::new(eval.context.with(all)), at))
}

/// NONVISUAL ограничивает набор групп. Меры и ALLSELECTED видят только
/// обычные отборы, а при расчёте отдельной строки добавляется её ключ.
fn summarize_columns(eval: &mut Eval<'_>, a: &[Option<Node>]) -> Out {
    let (plan, at) = Plan::read(eval, a, 0, "ROLLUPADDISSUBTOTAL")?;
    let mut groups_only = Vec::new();
    let (context, at) = filters(eval, a, at, Some(&mut groups_only))?;
    let groups = if groups_only.is_empty() {
        context.clone()
    } else {
        groups_only.extend(context.filters.iter().cloned());
        Rc::new(context.with(groups_only))
    };
    let mut columns = plan.headers(eval);
    let mut expressions = Vec::new();
    for (name, node) in named(eval, a, at)? {
        columns.push(header(&name));
        expressions.push(match call(node, "IGNORE") {
            Some(inner) => (inner.need(0)?, true),
            None => (node, false),
        });
    }
    // Если проверять нечего, выводим и строки с пустыми результатами.
    let keep_all = expressions.iter().all(|(_, ignored)| *ignored);
    let mut lines: Vec<Line> = Vec::new();
    for rolled in plan.parts() {
        let mut kept = plan.places.clone();
        kept.retain(|own| !rolled.contains(own));
        let rel = eval.within(groups.clone(), |eval| group_rows(eval, &groups, &kept))?;
        let selected = std::mem::replace(&mut eval.selected, context.clone());
        let scope = std::mem::replace(&mut eval.scope, kept.clone());
        let names = rolled.iter().map(|own| own_header(eval, *own)).collect();
        let before = eval.rolled.replace(names);
        let result = eval.within(context.clone(), |eval| {
            eval.each(&rel, |eval, at| {
                let line = rel.line(eval.data, at);
                let mut cells = plan.cells(&kept, &line, &rolled);
                let context = eval.transition();
                let mut keep = keep_all;
                eval.within(context, |eval| {
                    for &(node, ignored) in &expressions {
                        let value = eval.value(node)?;
                        keep |= !ignored && !value.is_blank();
                        cells.push(value);
                    }
                    Ok(())
                })?;
                if keep {
                    eval.spend(cells.len())?;
                    lines.push(cells.into());
                }
                Ok(())
            })
        });
        eval.selected = selected;
        eval.scope = scope;
        eval.rolled = before;
        result?;
    }
    Ok(Rel::new(columns, lines).into())
}

/// Существующие сочетания внутри таблицы и все сочетания между таблицами.
fn group_rows(eval: &mut Eval<'_>, context: &Context, groups: &[Place]) -> Result<Rel, Fault> {
    let mut tables: Vec<usize> = Vec::new();
    for place in groups {
        if !tables.contains(&place.0) {
            tables.push(place.0);
        }
    }
    let mut output = Rel::new(Vec::new(), vec![Rc::from([])]);
    for table in tables {
        let own: Vec<Place> = groups
            .iter()
            .copied()
            .filter(|own| own.0 == table)
            .collect();
        let next = combinations_in(eval, context, &own, true);
        output = crossed(eval, &output, &next)?;
    }
    // Порядок столбцов — как в вызове.
    let order: Vec<usize> = groups
        .iter()
        .filter_map(|place| {
            output
                .columns
                .iter()
                .position(|own| own.place == Some(*place))
        })
        .collect();
    let lines = output
        .all_lines(eval.data)
        .iter()
        .map(|line| order.iter().map(|at| line[*at].clone()).collect())
        .collect();
    let columns = order.iter().map(|at| output.columns[*at].clone()).collect();
    Ok(Rel::new(columns, lines))
}

/// Возвращает группы, которые SUMMARIZECOLUMNS пропустила, потому что все меры
/// в них пусты. Первые столбцы называют, чьи значения показать целиком.
fn missing_items(eval: &mut Eval<'_>, a: &[Option<Node>]) -> Out {
    let (shown, at) = Plan::read(eval, a, 0, "ROLLUPISSUBTOTAL")?;
    let rel = a.table(at, eval)?;
    let (plan, at) = Plan::read(eval, a, at + 1, "ROLLUPISSUBTOTAL")?;
    let (context, _) = filters(eval, a, at, None)?;
    let find = |own: &Header| {
        let mut columns = rel.columns.iter();
        let found = columns.position(|known| match own.place {
            Some(place) => known.place == Some(place),
            None => crate::definition::same(&known.name, &own.name),
        });
        found.ok_or_else(|| {
            Fault::new(
                format!("в таблице нет столбца {}", own.name),
                format!("the table has no column {}", own.name),
            )
        })
    };
    let headers = plan.headers(eval);
    let (keys, flags) = headers.split_at(plan.places.len());
    let keys: Vec<usize> = keys.iter().map(find).collect::<Result<_, _>>()?;
    let flags: Vec<usize> = flags.iter().map(find).collect::<Result<_, _>>()?;
    let mut lines = rel.all_lines(eval.data);
    // Строки подытогов новых групп не дают.
    let detail: Vec<usize> = (0..lines.len())
        .filter(|at| {
            let line = &lines[*at];
            let mut flags = flags.iter();
            !flags.any(|flag| line[*flag] == Scalar::Logical(true))
        })
        .collect();
    let of = |line: &Line, places: &[usize]| -> Vec<Scalar> {
        places.iter().map(|at| line[*at].clone()).collect()
    };
    let mut known: HashSet<Vec<crate::scalar::Key>> = detail
        .iter()
        .map(|at| line_key(&of(&lines[*at], &keys)))
        .collect();
    let (wide, narrow): (Vec<usize>, Vec<usize>) =
        (0..keys.len()).partition(|at| shown.places.contains(&plan.places[*at]));
    let places: Vec<Place> = wide.iter().map(|at| plan.places[*at]).collect();
    let all = eval.within(context.clone(), |eval| group_rows(eval, &context, &places))?;
    let narrow_columns: Vec<usize> = narrow.iter().map(|at| keys[*at]).collect();
    let bases = match narrow.is_empty() {
        true => vec![Rc::from([])],
        false => grouped(eval, &rel.pick(&detail), &narrow_columns).0,
    };
    eval.spend(bases.len().saturating_mul(all.len()))?;
    for base in bases {
        for own in all.all_lines(eval.data) {
            let mut line = vec![Scalar::Blank; rel.columns.len()];
            let cells = narrow.iter().zip(base.iter());
            for (at, cell) in cells.chain(wide.iter().zip(own.iter())) {
                line[keys[*at]] = cell.clone();
            }
            for flag in &flags {
                line[*flag] = Scalar::Logical(false);
            }
            let line: Line = line.into();
            if known.insert(line_key(&of(&line, &keys))) {
                eval.spend(line.len())?;
                lines.push(line);
            }
        }
    }
    Ok(Rel::new(rel.columns.to_vec(), lines).into())
}
