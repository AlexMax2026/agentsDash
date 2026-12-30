//! Overview and Model estimates at current list prices or the user's own. These never enter the store
//! or evaluation ledger.
use crate::{
    activity::adapters::{Usage, Used},
    history::store::rollup::{Sums, Tier},
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// The list price of a web search in USD. It comes on top of the tokens.
pub(super) const SEARCH: f64 = 0.01;

/// USD per million tokens.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Rates {
    pub input: f64,
    pub output: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub read: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub write: Option<f64>,
    /// For what stays in the cache for an hour. A price without it has one rate for all writes.
    #[serde(rename = "write1h", skip_serializing_if = "Option::is_none")]
    pub write_1h: Option<f64>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct ModelPrice {
    pub standard: Rates,
    /// The input tokens above which a response has the long rates.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub above: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub long: Option<Rates>,
}

impl From<Rates> for ModelPrice {
    fn from(standard: Rates) -> Self {
        Self {
            standard,
            above: None,
            long: None,
        }
    }
}

// A price is in dollars per million tokens. Round the rate once, before
// multiplying, so merging buckets never depends on session allocation.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Ord, PartialOrd)]
pub(super) struct Dollars(i128);

impl Dollars {
    pub(super) fn tokens(count: i64, rate: f64) -> Self {
        Self(i128::from(count) * (rate * 1e6).round() as i128)
    }
    pub(super) fn usd(self) -> f64 {
        self.0 as f64 / 1e12
    }
}
impl std::ops::Add for Dollars {
    type Output = Self;
    fn add(self, other: Self) -> Self {
        Self(self.0 + other.0)
    }
}
impl std::ops::AddAssign for Dollars {
    fn add_assign(&mut self, other: Self) {
        self.0 += other.0;
    }
}
impl std::ops::SubAssign for Dollars {
    fn sub_assign(&mut self, other: Self) {
        self.0 -= other.0;
    }
}
impl Serialize for Dollars {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_f64(self.usd())
    }
}

#[derive(Clone, Copy, Default, Serialize)]
pub(super) struct Estimate {
    input: Dollars,
    output: Dollars,
    pub(super) priced: usize,
}

impl Estimate {
    pub(super) fn total(self) -> Dollars {
        self.input + self.output
    }
    pub(super) fn usd(self) -> f64 {
        self.total().usd()
    }

    pub(super) fn add(&mut self, other: Self) {
        self.input += other.input;
        self.output += other.output;
        self.priced += other.priced;
    }
}

pub(super) fn model_price<'a>(
    prices: &'a HashMap<String, ModelPrice>,
    id: &str,
) -> Option<&'a ModelPrice> {
    // A price for this exact ID wins over the list price of the model it names.
    if let Some(price) = prices.get(id) {
        return Some(price);
    }
    let normalized;
    let id = if id.bytes().any(|b| b.is_ascii_uppercase()) {
        normalized = id.to_ascii_lowercase();
        normalized.as_str()
    } else {
        id
    };
    let id = match id.split_once('/') {
        Some(("openai", name)) if name.starts_with("gpt-") => name,
        Some(("anthropic", name)) if name.starts_with("claude-") => name,
        Some(("google" | "models", name)) if name.starts_with("gemini-") => name,
        _ => id,
    };
    if let Some(price) = prices.get(id) {
        return Some(price);
    }
    if id.starts_with("gemini-") {
        // Antigravity marks the models that it offers as one of its tiers. Its users see the plain name.
        return prices.get(id.strip_suffix("-tiered")?);
    }
    // Only strip provider snapshot dates. Other suffixes can change the price.
    let (name, date) = if id.starts_with("claude-") {
        id.rsplit_once('-').filter(|(_, date)| date.len() == 8)?
    } else if id.starts_with("gpt-") {
        let (name, date) = id.split_at_checked(id.len().checked_sub(11)?)?;
        (name, date.strip_prefix('-')?)
    } else {
        return None;
    };
    let format = if date.len() == 8 {
        "%Y%m%d"
    } else {
        "%Y-%m-%d"
    };
    chrono::NaiveDate::parse_from_str(date, format).ok()?;
    prices.get(name)
}

/// The cost of each kind of token in USD. New input is neither read from the cache nor written to it.
#[derive(Clone, Copy, Default)]
pub(super) struct Parts {
    pub(super) read: Dollars,
    pub(super) write: Dollars,
    pub(super) output: Dollars,
    pub(super) new: Dollars,
}

impl Parts {
    pub(super) fn total(&self) -> Dollars {
        self.read + self.write + self.output + self.new
    }
    pub(super) fn usd(&self) -> f64 {
        self.total().usd()
    }

    pub(super) fn add(&mut self, other: &Self) {
        self.read += other.read;
        self.write += other.write;
        self.output += other.output;
        self.new += other.new;
    }

    pub(super) fn estimate(&self, priced: usize) -> Estimate {
        Estimate {
            input: self.new + self.read + self.write,
            output: self.output,
            priced,
        }
    }
}

/// A cost and the number of responses that it is for.
type Priced = (Parts, usize);

/// Tokens billed at one set of rates, from one response or from several.
struct Charge {
    plain: i64,
    read: i64,
    write: i64,
    write_1h: i64,
    output: i64,
    responses: usize,
}

impl Charge {
    fn parts(&self, price: &ModelPrice, long: bool) -> Option<Parts> {
        let rates = if long {
            price.long.as_ref()?
        } else {
            &price.standard
        };
        let cost = |count: i64, rate: Option<f64>| {
            if count == 0 {
                return Some(Dollars::default());
            }
            let rate = rate?;
            (count > 0 && rate.is_finite() && (0.0..=1e6).contains(&rate))
                .then(|| Dollars::tokens(count, rate))
        };
        Some(Parts {
            read: cost(self.read, rates.read)?,
            write: cost(self.write, rates.write)?
                + cost(self.write_1h, rates.write_1h.or(rates.write))?,
            output: cost(self.output, Some(rates.output))?,
            new: cost(self.plain, Some(rates.input))?,
        })
    }
}

impl ModelPrice {
    /// The cost of one response. None when this price does not fit it.
    pub(super) fn estimate(&self, usage: &Usage) -> Option<Estimate> {
        Some(self.parts(usage)?.estimate(1))
    }

    pub(super) fn parts(&self, usage: &Usage) -> Option<Parts> {
        let long = self.above.zip(usage.input).is_some_and(|(a, n)| n > a);
        Charge::from(&Tier::of(usage)?).parts(self, long)
    }

    /// The cost of tokens that belong to no known response, at the standard rates.
    pub(super) fn parts_used(&self, used: &Used) -> Option<Parts> {
        let write_1h = used.write_1h.unwrap_or(0).min(used.write);
        let charge = Charge {
            plain: used.input,
            read: used.read,
            write: used.write - write_1h,
            write_1h,
            output: used.output,
            responses: 0,
        };
        charge.parts(self, false)
    }

    /// The cost of responses that are already added up, for those that have one. None when the sums
    /// cannot tell: the price changes at another input size than they know, or it has no rate for a
    /// kind of tokens that some of the responses used. Then price each response by itself.
    pub(super) fn parts_sums(&self, sums: &Sums) -> Option<Priced> {
        let mut charges = self.charges(sums)?.into_iter().flatten();
        charges.try_fold(Default::default(), |total, charge| {
            Some(join(total, charge?))
        })
    }

    /// The charge up to `above` and the one beyond it. The outer None: no responses with a price
    /// there. The inner None: no rate for a kind of tokens that some of them used. No charges at all
    /// when the sums do not know this limit.
    fn charges(&self, sums: &Sums) -> Option<[Option<Option<Priced>>; 2]> {
        let [standard, long] = sums.priced(self.above)?;
        let charge = |tier: &Tier, long: bool| {
            let priced = tier.responses > 0 && (!long || self.long.is_some());
            priced.then(|| {
                let charge = Charge::from(tier);
                Some((charge.parts(self, long)?, charge.responses))
            })
        };
        Some([charge(&standard, false), charge(&long, true)])
    }
}

fn join((mut total, priced): Priced, (parts, responses): Priced) -> Priced {
    total.add(&parts);
    (total, priced + responses)
}

impl From<&Tier> for Charge {
    fn from(tier: &Tier) -> Self {
        Self {
            plain: tier.input - tier.read - tier.write,
            read: tier.read,
            write: tier.write - tier.write_1h,
            write_1h: tier.write_1h,
            output: tier.output,
            responses: tier.responses as usize,
        }
    }
}
