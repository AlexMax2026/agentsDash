//! What models cost: the public lists of their providers and the prices that the user sets. A page
//! that shows dollars asks with `"prices": true`, and its answer says in `pricing` which lists are
//! due.
//!
//! ```text
//! bundled.json (in this program) ─┐
//! records of every computer ──────┴─ newest list of each provider ─┐
//! choices of every computer ─────── win for their exact model ID ──┴─ table of a query
//! ```
//!
//! The latest list and the latest choice count, wherever they were made.
mod download;
mod pages;

use super::host;
use crate::{
    activity::reports::{ModelPrice, Rates},
    history::{
        Folder,
        facts::{Choice, choices},
        personal, prices as records,
        store::read::Reach,
        write::queue::Queue,
    },
    infra::{now, paths::Paths},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};

const BUNDLED: &str = include_str!("bundled.json");
const HOUR: i64 = 3_600_000;
const DAY: i64 = 24 * HOUR;

type Table = HashMap<String, ModelPrice>;

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub(super) enum Source {
    OpenAI,
    Anthropic,
    Google,
}

impl Source {
    const ALL: [Self; 3] = [Self::OpenAI, Self::Anthropic, Self::Google];

    /// As in the records.
    fn name(self) -> &'static str {
        match self {
            Self::OpenAI => "OpenAI",
            Self::Anthropic => "Anthropic",
            Self::Google => "Google",
        }
    }

    /// None for a provider that only a newer app on another computer knows.
    fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|source| source.name() == name)
    }

    fn page(self) -> (&'static str, &'static str) {
        match self {
            Self::OpenAI => ("developers.openai.com", "/api/docs/pricing.md"),
            Self::Anthropic => ("platform.claude.com", "/docs/en/about-claude/pricing.md"),
            Self::Google => ("aistudio.google.com", "/docs/pricing.md"),
        }
    }

    /// Routers can put a provider before the ID, such as `anthropic/claude-opus-5-6`.
    fn covers(self, model: &str) -> bool {
        let id = model.rsplit('/').next().unwrap_or_default();
        let id = id.to_ascii_lowercase();
        id.starts_with(match self {
            Self::OpenAI => "gpt-",
            Self::Anthropic => "claude-",
            Self::Google => "gemini-",
        })
    }
}

/// What one provider charges, with times in milliseconds.
#[derive(Default, Deserialize, Serialize)]
struct List {
    /// When its page was last asked for.
    #[serde(default)]
    asked: i64,
    /// When the page last gave prices.
    updated: i64,
    prices: Table,
}
type Lists = BTreeMap<Source, List>;

/// A price that the user set.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Own {
    #[serde(flatten)]
    price: ModelPrice,
    /// When and on which computer. Only told when there is more than one, and when it is known.
    #[serde(skip_serializing_if = "Option::is_none")]
    as_of: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    origin: Option<Value>,
}

/// Models that used tokens but have no price, with the time of their last use.
type Unpriced = BTreeMap<String, i64>;

pub(super) struct Book {
    lists: Lists,
    own: BTreeMap<String, Own>,
    /// What the reader sent back from its last answer. One without news has no models.
    unpriced: Unpriced,
}

impl Book {
    fn load(paths: &Paths) -> Result<Self> {
        let mut book = Self {
            lists: serde_json::from_str(BUNDLED)?,
            own: BTreeMap::new(),
            unpriced: Unpriced::new(),
        };
        if personal::left_behind(paths)? {
            book.lists.clear();
        } else {
            book.add_records(paths)?;
        }
        Ok(book)
    }

    fn add_records(&mut self, paths: &Paths) -> Result<()> {
        let computers = Reach::new(paths, "")?;
        let Some(history) = Folder::new(&paths.state)?.snapshot()? else {
            return Ok(());
        };
        for lists in records::lists(&history.db)? {
            let mut known = Lists::new();
            for (name, list) in lists {
                if let Some(source) = Source::named(&name) {
                    known.insert(source, serde_json::from_value(list)?);
                }
            }
            self.add_lists(known);
        }
        let here = personal::here(paths)?;
        let asked = here.map(|here| here.asked()).transpose()?;
        for (name, time) in asked.unwrap_or_default() {
            if let Some(source) = Source::named(&name) {
                let list = self.lists.entry(source).or_default();
                list.asked = list.asked.max(time);
            }
        }
        for one in choices::values(&history.db, Choice::Price)? {
            // An empty one was removed.
            if one.value.is_null() {
                continue;
            }
            let id = format!("{:032x}", u128::from_be_bytes(one.book));
            let mut known = computers.computers().iter();
            let origin = known
                .find(|computer| computer.id == id)
                .map(|computer| json!({"id":id,"name":computer.name,"here":computer.here}));
            let own = Own {
                price: serde_json::from_value(one.value)?,
                as_of: origin.as_ref().map(|_| one.at),
                origin,
            };
            self.own.insert(one.subject, own);
        }
        Ok(())
    }

    /// The newest list of each provider counts. An update of the app can bring one too.
    fn add_lists(&mut self, lists: Lists) {
        for (source, new) in lists {
            let list = self.lists.entry(source).or_default();
            list.asked = list.asked.max(new.asked);
            if new.updated > list.updated {
                (list.updated, list.prices) = (new.updated, new.prices);
            }
        }
    }

    fn listed(&self, model: &str) -> Option<&ModelPrice> {
        self.lists.values().find_map(|list| list.prices.get(model))
    }

    fn table(&self) -> Table {
        let listed = self.lists.values().flat_map(|list| &list.prices);
        let own = self.own.iter().map(|(id, own)| (id, &own.price));
        let all = listed.chain(own);
        all.map(|(id, price)| (id.clone(), price.clone())).collect()
    }

    /// The lists to read again: a day later, after an attempt in vain, or when a model of theirs has
    /// no price and was used after they were read. Each of them at most once an hour.
    fn stale(&self, now: i64, unpriced: &Unpriced) -> Vec<Source> {
        let stale = self.lists.iter().filter(|(source, list)| {
            let since = |time: i64, span| !(0..span).contains(&(now - time));
            let missed =
                |(model, last): (&String, &i64)| *last > list.updated && source.covers(model);
            since(list.asked, HOUR)
                && (since(list.updated, DAY)
                    || list.asked > list.updated
                    || unpriced.iter().any(missed))
        });
        stale.map(|(source, _)| *source).collect()
    }

    pub(super) fn annotate(&self, answer: &mut Value) {
        let unpriced = match answer["unchanged"] == true {
            true => self.unpriced.clone(),
            false => unpriced(answer),
        };
        let stale = self.stale(now(), &unpriced);
        answer["pricing"] = json!({"stale":stale,"unpriced":unpriced});
        let models = answer.get_mut("modelUsage").and_then(Value::as_array_mut);
        for model in models.into_iter().flatten() {
            let name = model["name"].as_str().unwrap_or_default();
            let (own, listed) = (self.own.get(name), self.listed(name));
            (model["ownPrice"], model["listPrice"]) = (json!(own), json!(listed));
        }
    }
}

fn unpriced(answer: &mut Value) -> Unpriced {
    // Overview looks at the last day only and names them itself.
    let named = answer
        .as_object_mut()
        .and_then(|all| all.remove("unpriced"));
    if let Some(Ok(named)) = named.map(serde_json::from_value) {
        return named;
    }
    let models = ["modelUsage", "models"].map(|name| answer[name].as_array());
    let models = models.into_iter().flatten().next();
    let missing = models.into_iter().flatten().filter(|model| {
        let stats = &model["stats"];
        !stats["tokens"].is_null() && stats["responses"] != 0 && stats["estimate"].is_null()
    });
    let named = missing.filter_map(|model| {
        let last = model["stats"]["last"].as_i64().unwrap_or(0);
        Some((model["name"].as_str()?.to_owned(), last))
    });
    named.collect()
}

pub(super) fn scope<T: DeserializeOwned>(paths: &Paths, text: &str) -> Result<(T, Option<Book>)> {
    let mut scope: Value = serde_json::from_str(text)?;
    if scope["prices"] != true {
        return Ok((serde_json::from_value(scope)?, None));
    }
    let mut book = Book::load(paths)?;
    scope["prices"] = json!(book.table());
    let known = scope
        .as_object_mut()
        .and_then(|scope| scope.remove("unpriced"));
    if let Some(known) = known {
        book.unpriced = serde_json::from_value(known)?;
    }
    Ok((serde_json::from_value(scope)?, Some(book)))
}

pub(super) fn answer<T: DeserializeOwned>(
    paths: &Paths,
    text: &str,
    ask: impl FnOnce(&T) -> Result<Value>,
) -> Result<Value> {
    let (scope, book) = scope(paths, text)?;
    let mut answer = ask(&scope)?;
    if let Some(book) = book {
        book.annotate(&mut answer);
    }
    Ok(answer)
}

/// Reads the lists of these providers again. One that cannot be read stays as it is.
pub(super) fn refresh(paths: &Paths, sources: &[Source]) -> Result<Value> {
    let time = now();
    let asked = sources.iter().map(|&source| {
        let list = List {
            asked: time,
            ..List::default()
        };
        (source, list)
    });
    // Noted first, so an attempt that ends early is not repeated at once either.
    ask(paths, "price-lists", json!(asked.collect::<Lists>()))?;
    let pages = download::pages(sources)?;
    accept(paths, time, pages)
}

fn accept(paths: &Paths, time: i64, pages: Vec<(Source, Result<String>)>) -> Result<Value> {
    let before = Book::load(paths)?.table();
    let mut failed = BTreeMap::new();
    let mut lists = Lists::new();
    for (source, page) in pages {
        let read = page.and_then(|page| {
            let prices = pages::prices(source, &page, time);
            ensure!(!prices.is_empty(), "No prices found on the page");
            Ok(prices)
        });
        match read {
            Ok(prices) => {
                let list = List {
                    asked: time,
                    updated: time,
                    prices,
                };
                lists.insert(source, list);
            }
            Err(error) => {
                failed.insert(source, error.to_string());
            }
        }
    }
    ask(paths, "price-lists", json!(lists))?;
    let changed = Book::load(paths)?.table() != before;
    Ok(json!({"changed":changed,"failed":failed}))
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Change {
    model: String,
    /// None returns the model to its list price.
    rates: Option<Rates>,
}

/// Sets what a model with this exact ID costs, whatever its provider charges.
pub(super) fn set(paths: &Paths, change: Change) -> Result<Value> {
    ask(paths, "set-price", json!(change))
}

fn ask(paths: &Paths, op: &str, data: Value) -> Result<Value> {
    host::change(paths, op, data)?.context("agentsDash is not running.")
}

/// Carries out `set-price` or `price-lists`, and returns once it is saved.
pub(super) fn store(paths: &Paths, writer: &Queue, op: &str, data: Value) -> Result<()> {
    let _choices = personal::hold();
    personal::ready(paths)?;
    match op {
        "set-price" => {
            let change: Change = serde_json::from_value(data)?;
            change.check()?;
            decide(writer, change)
        }
        _ => keep(paths, writer, serde_json::from_value(data)?),
    }
}

fn decide(writer: &Queue, change: Change) -> Result<()> {
    writer.wait(move |index| {
        let tx = index.writer.db.transaction()?;
        let price = change.rates.map(ModelPrice::from);
        choices::decide(&tx, Choice::Price, change.model.as_bytes(), json!(price))?;
        Ok(tx.commit()?)
    })
}

/// A list without prices only tells when its page was asked for.
fn keep(paths: &Paths, writer: &Queue, lists: Lists) -> Result<()> {
    let pages: Vec<_> = lists
        .iter()
        .map(|(source, list)| (source.name(), list.asked))
        .collect();
    let read = lists.into_iter().filter(|(_, list)| list.updated > 0);
    let read = read.map(|(source, list)| (source.name().to_owned(), json!(list)));
    let read: records::Lists = read.collect();
    if !read.is_empty() {
        writer.wait(move |index| {
            let tx = index.writer.db.transaction()?;
            records::keep(&tx, read)?;
            Ok(tx.commit()?)
        })?;
    }
    personal::change(paths)?.ask(&pages)
}

impl Change {
    fn check(&self) -> Result<()> {
        // Responses without a model ID can come from different models, so they share no price.
        ensure!(!self.model.is_empty(), "Expected a model ID");
        if let Some(rates) = &self.rates {
            let cache = [rates.read, rates.write, rates.write_1h];
            let mut all = [rates.input, rates.output]
                .into_iter()
                .chain(cache.into_iter().flatten());
            // Zero is a price too, for example of a model that runs on this computer.
            ensure!(
                all.all(|rate| (0.0..=1e6).contains(&rate)),
                "Expected prices from 0 to 1,000,000"
            );
        }
        Ok(())
    }
}
