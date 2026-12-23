//! Ряды блок-схемы: в каком ряду узел и в каком порядке узлы ряда стоят.

/// Сколько раз порядок уточняется сверху вниз и обратно.
const SWEEPS: usize = 6;

/// Связь между узлами и сколько рядов она проходит самое меньшее.
#[derive(Clone, Copy)]
pub struct Edge {
    pub from: usize,
    pub to: usize,
    pub length: usize,
}

/// Разворачивает связи, которые замыкают круг. Возвращает признак для каждой.
pub fn reversed(count: usize, edges: &[Edge]) -> Vec<bool> {
    let mut next: Vec<Vec<usize>> = vec![Vec::new(); count];
    for (at, edge) in edges.iter().enumerate() {
        next[edge.from].push(at);
    }
    let mut output = vec![false; edges.len()];
    // 0 — не был, 1 — на пути, 2 — пройден.
    let mut state = vec![0_u8; count];
    for start in 0..count {
        if state[start] != 0 {
            continue;
        }
        let mut path = vec![(start, 0)];
        state[start] = 1;
        while let Some((node, at)) = path.last_mut() {
            let Some(&edge) = next[*node].get(*at) else {
                state[*node] = 2;
                path.pop();
                continue;
            };
            *at += 1;
            let to = edges[edge].to;
            match state[to] {
                0 => {
                    state[to] = 1;
                    path.push((to, 0));
                }
                1 => output[edge] = true,
                _ => {}
            }
        }
    }
    output
}

/// Ряд каждого узла: дальше самого длинного пути к нему. Кругов уже нет.
pub fn ranks(count: usize, edges: &[Edge]) -> Vec<usize> {
    let mut waits = vec![0_usize; count];
    let mut next: Vec<Vec<Edge>> = vec![Vec::new(); count];
    for edge in edges {
        waits[edge.to] += 1;
        next[edge.from].push(*edge);
    }
    let mut ranks = vec![0; count];
    let mut ready: Vec<usize> = (0..count).filter(|node| waits[*node] == 0).collect();
    let mut order = Vec::with_capacity(count);
    while let Some(node) = ready.pop() {
        order.push(node);
        for edge in &next[node] {
            ranks[edge.to] = ranks[edge.to].max(ranks[node] + edge.length);
            waits[edge.to] -= 1;
            if waits[edge.to] == 0 {
                ready.push(edge.to);
            }
        }
    }
    // Узел без входящих связей встаёт вплотную к тому, на что указывает.
    let has_source = |node: usize| edges.iter().any(|edge| edge.to == node);
    for node in order.into_iter().rev() {
        let near = next[node].iter().map(|edge| ranks[edge.to] - edge.length);
        if let Some(near) = near.min().filter(|_| !has_source(node)) {
            ranks[node] = near;
        }
    }
    ranks
}

/// Порядок узлов в рядах, при котором связи меньше пересекаются. `group` —
/// группа узла: её узлы в ряду стоят подряд.
pub fn arrange(rows: &mut [Vec<usize>], pairs: &[(usize, usize)], group: &[Option<usize>]) {
    let count = group.len();
    let (mut above, mut below) = (vec![Vec::new(); count], vec![Vec::new(); count]);
    for (from, to) in pairs {
        below[*from].push(*to);
        above[*to].push(*from);
    }
    let mut best = rows.to_vec();
    let mut fewest = crossings(rows, &below);
    for sweep in 0..SWEEPS * 2 {
        let is_down = sweep % 2 == 0;
        let near = if is_down { &above } else { &below };
        let numbers: Vec<usize> = match is_down {
            true => (0..rows.len()).collect(),
            false => (0..rows.len()).rev().collect(),
        };
        let mut place = places(rows, count);
        for number in numbers {
            sort(&mut rows[number], near, &place, group);
            for (at, node) in rows[number].iter().enumerate() {
                place[*node] = at as f32;
            }
        }
        let crossed = crossings(rows, &below);
        if crossed < fewest {
            fewest = crossed;
            best = rows.to_vec();
        }
    }
    rows.clone_from_slice(&best);
}

fn places(rows: &[Vec<usize>], count: usize) -> Vec<f32> {
    let mut output = vec![0.0; count];
    for row in rows {
        for (at, node) in row.iter().enumerate() {
            output[*node] = at as f32;
        }
    }
    output
}

fn sort(row: &mut [usize], near: &[Vec<usize>], place: &[f32], group: &[Option<usize>]) {
    let middle = |node: usize| {
        let known = &near[node];
        match known.is_empty() {
            true => place[node],
            false => known.iter().map(|own| place[*own]).sum::<f32>() / known.len() as f32,
        }
    };
    let mut keys: Vec<(f32, usize, f32, usize)> = row
        .iter()
        .map(|node| {
            let own = middle(*node);
            // Место группы — среднее по её узлам в этом ряду.
            let mates = row.iter().filter(|other| group[**other] == group[*node]);
            let whole = match group[*node] {
                Some(_) => {
                    let places: Vec<f32> = mates.map(|other| middle(*other)).collect();
                    places.iter().sum::<f32>() / places.len() as f32
                }
                None => own,
            };
            (whole, group[*node].map_or(0, |own| own + 1), own, *node)
        })
        .collect();
    keys.sort_by(|a, b| {
        let by_group = a.0.total_cmp(&b.0).then(a.1.cmp(&b.1));
        by_group.then(a.2.total_cmp(&b.2))
    });
    for (slot, key) in row.iter_mut().zip(keys) {
        *slot = key.3;
    }
}

fn crossings(rows: &[Vec<usize>], below: &[Vec<usize>]) -> usize {
    let place = places(rows, below.len());
    let mut output = 0;
    for row in rows {
        let ends: Vec<Vec<f32>> = row
            .iter()
            .map(|node| below[*node].iter().map(|to| place[*to]).collect())
            .collect();
        for (at, left) in ends.iter().enumerate() {
            for right in &ends[at + 1..] {
                let pairs = left.iter().flat_map(|a| right.iter().map(move |b| a > b));
                output += pairs.filter(|is_crossed| *is_crossed).count();
            }
        }
    }
    output
}
