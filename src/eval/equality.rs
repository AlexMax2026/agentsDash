//! A stratified two-sample permutation test for Deep's categorical responses.
//! This diagnostic does not participate in reference selection or routing.
use super::*;

const PERMUTATIONS: usize = 999;
const ALPHA: f64 = 0.05;
const SEED: u64 = 0x6167656e74734431;

struct Cell {
    pooled: Vec<usize>,
    split: usize,
    bins: usize,
}

impl Cell {
    fn new(a: &score::Part, b: &score::Part, bins: usize) -> Option<Self> {
        let mut pooled = vec![];
        for part in [a, b] {
            if !(20..=58).contains(&part.n) || part.values.len() != bins {
                return None;
            }
            let start = pooled.len();
            for (index, &rate) in part.values.iter().enumerate() {
                let n = rate * part.n as f64;
                if !(0.0..=1.0).contains(&rate) || (n.round() - n).abs() > 1e-8 {
                    return None;
                }
                pooled.extend(std::iter::repeat_n(index, n.round() as usize));
            }
            if pooled.len() - start != part.n {
                return None;
            }
        }
        Some(Self {
            pooled,
            split: a.n,
            bins,
        })
    }

    // For k(x,y) = 1[x == y], empirical MMD² is the squared L2 distance
    // between category frequencies. A response is one observation.
    fn statistic(&self) -> f64 {
        let mut counts = [[0_u32; 10]; 2];
        for (i, &bin) in self.pooled.iter().enumerate() {
            counts[usize::from(i >= self.split)][bin] += 1;
        }
        (0..self.bins)
            .map(|bin| {
                let x = counts[0][bin] as f64 / self.split as f64;
                let y = counts[1][bin] as f64 / (self.pooled.len() - self.split) as f64;
                (x - y).powi(2)
            })
            .sum()
    }
}

fn test(cells: &mut [Cell]) -> (f64, f64) {
    let mean = |cells: &[Cell]| cells.iter().map(Cell::statistic).sum::<f64>() / cells.len() as f64;
    let observed = mean(cells);
    // Replay the same randomization on rescore. Never exchange labels across prompts.
    let mut rng = fastrand::Rng::with_seed(SEED);
    let mut extreme = 0;
    for _ in 0..PERMUTATIONS {
        for cell in cells.iter_mut() {
            rng.shuffle(&mut cell.pooled);
        }
        if mean(cells) + 1e-12 >= observed {
            extreme += 1;
        }
    }
    (observed, f64::from(extreme + 1) / (PERMUTATIONS + 1) as f64)
}

pub(super) fn compare(p: &Profile, reference: &Baseline) -> Option<Value> {
    let b = &reference.profile;
    if !b.thresholds.contains_key("short")
        || p.digest.is_none()
        || p.digest == b.digest
        || p.digest == b.holdout_digest
    {
        return None;
    }
    let mut cells = Vec::new();
    for (id, _, choices) in deck::SHORT {
        let bins = choices.split_whitespace().count();
        if bins > 10 {
            return None;
        }
        cells.push(Cell::new(p.parts.get(id)?, b.parts.get(id)?, bins)?);
    }
    let (statistic, p_value) = test(&mut cells);
    Some(json!({
        "method":"categorical-mmd-1", "source":reference.source, "baseline":reference.id,
        "prompts":cells.len(), "current":p.single_token, "reference":b.single_token,
        "mmdSquared":statistic, "permutations":PERMUTATIONS, "pValue":p_value,
        "alpha":ALPHA, "detected":p_value < ALPHA
    }))
}
