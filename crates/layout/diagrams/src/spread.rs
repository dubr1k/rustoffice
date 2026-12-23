//! Места узлов вдоль ряда: ближе к соседям по связям, но без наложений.

/// Сколько раз места уточняются.
const ROUNDS: usize = 24;

/// Середины узлов вдоль ряда. `gap` — промежуток между соседями в ряду.
pub fn spread(
    rows: &[Vec<usize>],
    pairs: &[(usize, usize)],
    widths: &[f32],
    gap: &dyn Fn(usize, usize) -> f32,
) -> Vec<f32> {
    let mut near: Vec<Vec<usize>> = vec![Vec::new(); widths.len()];
    for (from, to) in pairs {
        near[*from].push(*to);
        near[*to].push(*from);
    }
    let mut place = vec![0.0_f32; widths.len()];
    for row in rows {
        let mut at = 0.0;
        for (index, node) in row.iter().enumerate() {
            if index > 0 {
                at += gap(row[index - 1], *node);
            }
            place[*node] = at + widths[*node] / 2.0;
            at += widths[*node];
        }
        for node in row {
            place[*node] -= at / 2.0;
        }
    }
    for round in 0..ROUNDS {
        let numbers: Vec<usize> = match round % 2 == 0 {
            true => (0..rows.len()).collect(),
            false => (0..rows.len()).rev().collect(),
        };
        for number in numbers {
            let row = &rows[number];
            let wanted: Vec<f32> = row
                .iter()
                .map(|node| match near[*node].as_slice() {
                    [] => place[*node],
                    known => known.iter().map(|own| place[*own]).sum::<f32>() / known.len() as f32,
                })
                .collect();
            settle(row, &wanted, widths, gap, &mut place);
        }
    }
    place
}

/// Ставит узлы ряда как можно ближе к желаемым местам. Наложившиеся узлы
/// собираются в кусок, который встаёт на среднее место.
fn settle(
    row: &[usize],
    wanted: &[f32],
    widths: &[f32],
    gap: &dyn Fn(usize, usize) -> f32,
    place: &mut [f32],
) {
    // Место узла внутри ряда, где все стоят вплотную.
    let mut offsets = Vec::with_capacity(row.len());
    let mut at = 0.0;
    for (index, node) in row.iter().enumerate() {
        if index > 0 {
            let before = row[index - 1];
            at += (widths[before] + widths[*node]) / 2.0 + gap(before, *node);
        }
        offsets.push(at);
    }
    // Сумма желаемых сдвигов и число узлов каждого куска.
    let mut chunks: Vec<(f32, usize)> = Vec::new();
    for (wanted, offset) in wanted.iter().zip(&offsets) {
        let mut chunk = (wanted - offset, 1);
        while let Some((sum, count)) = chunks.last().copied() {
            if sum / count as f32 <= chunk.0 / chunk.1 as f32 {
                break;
            }
            chunk = (chunk.0 + sum, chunk.1 + count);
            chunks.pop();
        }
        chunks.push(chunk);
    }
    let shifts = chunks
        .iter()
        .flat_map(|(sum, count)| std::iter::repeat_n(sum / *count as f32, *count));
    for ((node, offset), shift) in row.iter().zip(&offsets).zip(shifts) {
        place[*node] = offset + shift;
    }
}
