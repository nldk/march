//! The popularity bar: each ideology's share in whole percents, always
//! summing to 100. Dragging the split between two neighbours moves share
//! from one to the other only.

/// `(ideology, percent)` in bar order.
pub type Shares = Vec<(String, u32)>;

/// Whole percents summing to 100 from fractions (largest remainder; an
/// all-zero map gives everything to the first). Order is kept.
pub fn normalize(values: &[(String, f64)]) -> Shares {
    if values.is_empty() {
        return Vec::new();
    }
    let total: f64 = values.iter().map(|(_, v)| v.max(0.0)).sum();
    if total <= 0.0 {
        return values
            .iter()
            .enumerate()
            .map(|(i, (k, _))| (k.clone(), if i == 0 { 100 } else { 0 }))
            .collect();
    }
    let exact: Vec<f64> = values
        .iter()
        .map(|(_, v)| v.max(0.0) / total * 100.0)
        .collect();
    let mut out: Vec<u32> = exact.iter().map(|v| v.floor() as u32).collect();
    let mut left = 100 - out.iter().sum::<u32>();
    let mut order: Vec<usize> = (0..exact.len()).collect();
    order.sort_by(|&a, &b| {
        let ra = exact[a] - exact[a].floor();
        let rb = exact[b] - exact[b].floor();
        rb.total_cmp(&ra).then(a.cmp(&b))
    });
    for i in order.into_iter().cycle() {
        if left == 0 {
            break;
        }
        out[i] += 1;
        left -= 1;
    }
    values
        .iter()
        .zip(out)
        .map(|((k, _), v)| (k.clone(), v))
        .collect()
}

/// Moves the split after share `i` to `at` percent from the bar's left
/// edge (clamped between its neighbours' outer edges). Only shares `i`
/// and `i + 1` change; the sum stays 100.
pub fn drag_split(shares: &mut Shares, i: usize, at: f32) {
    if i + 1 >= shares.len() {
        return;
    }
    let before: u32 = shares[..i].iter().map(|s| s.1).sum();
    let pair = shares[i].1 + shares[i + 1].1;
    let at = at.round().clamp(before as f32, (before + pair) as f32) as u32;
    shares[i].1 = at - before;
    shares[i + 1].1 = pair - shares[i].1;
}

/// Where each split is, in percent from the left edge.
pub fn splits(shares: &Shares) -> Vec<u32> {
    let mut at = 0;
    let mut out = Vec::new();
    for s in shares.iter().take(shares.len().saturating_sub(1)) {
        at += s.1;
        out.push(at);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shares(v: &[u32]) -> Shares {
        v.iter()
            .enumerate()
            .map(|(i, v)| (format!("i{i}"), *v))
            .collect()
    }

    #[test]
    fn popularity_splits_sum_to_100() {
        let mut s = shares(&[58, 17, 5, 20]);
        // Every split dragged across the whole bar, both ways.
        for step in 0..400 {
            let i = step % 3;
            let at = ((step * 37) % 130) as f32 - 15.0;
            drag_split(&mut s, i, at);
            assert_eq!(s.iter().map(|x| x.1).sum::<u32>(), 100, "{s:?}");
        }
        let mut s = shares(&[58, 17, 5, 20]);
        drag_split(&mut s, 0, 60.0);
        assert_eq!(s.iter().map(|x| x.1).collect::<Vec<_>>(), [60, 15, 5, 20]);
        // Clamped at the neighbour's far edge.
        drag_split(&mut s, 0, 99.0);
        assert_eq!(s.iter().map(|x| x.1).collect::<Vec<_>>(), [75, 0, 5, 20]);
        assert_eq!(splits(&s), [75, 75, 80]);
    }

    #[test]
    fn normalize_sums_to_100() {
        let v: Vec<(String, f64)> = [0.333, 0.333, 0.334]
            .iter()
            .enumerate()
            .map(|(i, v)| (format!("i{i}"), *v))
            .collect();
        assert_eq!(normalize(&v).iter().map(|x| x.1).sum::<u32>(), 100);
        let v = vec![
            ("a".to_owned(), 0.6),
            ("b".to_owned(), 0.15),
            ("c".to_owned(), 0.05),
        ];
        assert_eq!(
            normalize(&v).iter().map(|x| x.1).collect::<Vec<_>>(),
            [75, 19, 6]
        );
        assert_eq!(normalize(&[("a".into(), 0.0)])[0].1, 100);
    }
}
