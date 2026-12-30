//! Reads the price tables on the pages of the providers. A page that changed its form gives no prices
//! instead of wrong ones.
use super::{Source, Table};
use crate::activity::reports::{ModelPrice, Rates};
use chrono::{NaiveDate, NaiveTime};

pub(super) fn prices(source: Source, page: &str, now: i64) -> Table {
    let page = page.replace("\r\n", "\n");
    match source {
        Source::OpenAI => openai(&page),
        Source::Anthropic => anthropic(&page),
        Source::Google => google(&page, now),
    }
}

/// A dollar amount at the start of a cell, such as `$2.50 / MTok` or `$2, prompts <= 200k`.
fn amount(cell: &str) -> Option<f64> {
    let cell = cell.strip_prefix('$')?;
    let end = cell.find(|c: char| !c.is_ascii_digit() && c != '.');
    let (number, rest) = cell.split_at(end.unwrap_or(cell.len()));
    let rest = rest.strip_prefix(',').unwrap_or(rest);
    if number.starts_with('.')
        || number.ends_with('.')
        || !rest.is_empty() && rest.trim_start() == rest
    {
        return None;
    }
    let amount: f64 = number.parse().ok()?;
    (amount > 0. && amount <= 1e6).then_some(amount)
}

fn rates(input: &str, output: &str, read: &str, write: &str, write_1h: &str) -> Option<Rates> {
    let other = |cell: &str| match cell {
        "-" => Some(None),
        _ => amount(cell).map(Some),
    };
    Some(Rates {
        input: amount(input)?,
        output: amount(output)?,
        read: other(read)?,
        write: other(write)?,
        write_1h: other(write_1h)?,
    })
}

fn after<'a>(text: &'a str, mark: &str) -> Option<&'a str> {
    text.split_once(mark).map(|(_, rest)| rest)
}

fn before<'a>(text: &'a str, mark: &str) -> &'a str {
    text.split_once(mark).map_or(text, |(first, _)| first)
}

fn rows(section: &str) -> Vec<Vec<&str>> {
    let rows = section.lines().filter_map(|line| line.strip_prefix('|'));
    rows.map(|row| {
        let mut row = row.chars();
        row.next_back();
        row.as_str().split('|').map(str::trim).collect()
    })
    .collect()
}

fn openai(page: &str) -> Table {
    const SHORT: [&str; 4] = ["Model", "Input", "Output", "Cached input"];
    const LONG: [&str; 11] = [
        "Model",
        "Short context input",
        "Short context output",
        "Short context cached input",
        "Short context 30m write",
        "Short context 12h write",
        "Long context input",
        "Long context output",
        "Long context cached input",
        "Long context 30m write",
        "Long context 12h write",
    ];
    const SPECIAL: [&str; 7] = [
        "Category",
        "Model",
        "Input",
        "Output",
        "Cached input",
        "30m write",
        "12h write",
    ];
    let mut table = Table::new();
    let Some(section) = after(page, "### Standard pricing data\n") else {
        return table;
    };
    let mut header = Vec::new();
    for row in rows(before(section, "#")) {
        if row[0] == "Model" {
            header = row;
            continue;
        }
        let id = before(row[0], " ");
        if row.len() != header.len() || !id.starts_with("gpt-") {
            continue;
        }
        let price = if header == SHORT {
            rates(row[1], row[2], row[3], "-", "-").map(ModelPrice::from)
        } else if header == LONG && page.contains("272,000 input tokens") {
            let standard = rates(row[1], row[2], row[3], row[4], "-");
            let long = rates(row[6], row[7], row[8], row[9], "-");
            standard.zip(long).map(|(standard, long)| ModelPrice {
                standard,
                above: Some(272_000),
                long: Some(long),
            })
        } else {
            None
        };
        table.extend(price.map(|price| (id.to_owned(), price)));
    }
    let special = after(page, r#"<a id="specialized-models">"#).unwrap_or_default();
    let special = rows(before(special, "\nFast\n"));
    if special.first().is_some_and(|row| *row == SPECIAL) {
        for row in special.iter().filter(|row| row.len() == SPECIAL.len()) {
            if row[0] == "Codex"
                && row[1].starts_with("gpt-")
                && let Some(rates) = rates(row[2], row[3], row[4], row[5], "-")
            {
                table.insert(row[1].to_owned(), rates.into());
            }
        }
    }
    table
}

fn anthropic(page: &str) -> Table {
    const HEADER: [&str; 6] = [
        "Model",
        "Base input tokens",
        "5m cache writes",
        "1h cache writes",
        "Cache hits and refreshes",
        "Output tokens",
    ];
    let mut table = Table::new();
    let section = after(page, "## Model pricing\n").unwrap_or_default();
    let rows = rows(before(section, "\n\n*"));
    if rows.first().is_none_or(|row| *row != HEADER) {
        return table;
    }
    for row in rows.iter().filter(|row| row.len() == HEADER.len()) {
        let rates = rates(row[1], row[5], row[4], row[2], row[3]);
        let Some((id, rates)) = claude(row[0]).zip(rates) else {
            continue;
        };
        if row[0].contains("prompts over 100,000") {
            if let Some(price) = table.get_mut(&id) {
                price.long = Some(rates);
            }
        } else if row[0].contains("prompts up to 100,000") {
            let price = ModelPrice {
                above: Some(100_000),
                ..rates.into()
            };
            table.insert(id, price);
        } else if !row[0].contains("prompts") {
            table.insert(id, rates.into());
        }
    }
    table.retain(|_, price| price.above.is_none() || price.long.is_some());
    table
}

/// `claude-opus-4-8` for `Claude Opus 4.8 (limited)`.
fn claude(cell: &str) -> Option<String> {
    let (tier, rest) = cell.strip_prefix("Claude ")?.split_once(' ')?;
    let version = before(rest, " ");
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    let known = match version.split_once('.') {
        Some((major, minor)) => digits(major) && digits(minor),
        None => digits(version),
    };
    let known = known && !tier.is_empty() && tier.bytes().all(|b| b.is_ascii_alphabetic());
    let version = version.replace('.', "-");
    known.then(|| format!("claude-{}-{version}", tier.to_ascii_lowercase()))
}

fn google(page: &str, now: i64) -> Table {
    let sections = page.split("\n## ").skip(1);
    let sections = sections.filter(|section| section.starts_with("Gemini "));
    sections
        .filter_map(|section| gemini(section, now))
        .collect()
}

fn gemini(section: &str, now: i64) -> Option<(String, ModelPrice)> {
    let ids = section.split("[`").skip(1);
    let mut ids = ids.filter_map(|text| text.split_once("`]").map(|(id, _)| id));
    let id = ids.find(|id| {
        let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b".-".contains(&b);
        id.strip_prefix("gemini-")
            .is_some_and(|name| !name.is_empty())
            && id.bytes().all(plain)
    })?;
    let (table, _) = after(section, "\nStandard\n")?.split_once("</table>")?;
    if !table.contains("Paid Tier, per 1M tokens in USD") {
        return None;
    }
    let [mut input, mut output, mut read] = [const { Vec::new() }; 3];
    for row in table.split("<tr>").skip(1) {
        let cells = cells(row);
        let [feature, _, paid] = cells[..] else {
            continue;
        };
        let lines = match before(feature, " (") {
            "Input price" => &mut input,
            "Output price" => &mut output,
            "Context caching price" => &mut read,
            _ => continue,
        };
        let prices = paid.lines().filter(|line| line.starts_with('$'));
        *lines = prices
            .filter(|line| !line.contains("per hour") && !line.contains("(audio)"))
            .collect();
    }
    let price = if input.first()?.contains("prompts <= 200k") {
        let both = |lines: &Vec<&str>| lines.len() == 2 && lines[1].contains("prompts > 200k");
        if ![&input, &output, &read].into_iter().all(both) {
            return None;
        }
        let rates = |i: usize| rates(input[i], output[i], read[i], "-", "-");
        ModelPrice {
            standard: rates(0)?,
            above: Some(200_000),
            long: Some(rates(1)?),
        }
    } else {
        let [input, output, read] = [&input, &output, &read].map(|lines| current(lines, now));
        rates(input?, output?, read?, "-", "-")?.into()
    };
    Some((id.to_owned(), price))
}

fn cells(row: &str) -> Vec<&str> {
    let split = |text, marks: [&str; 2]| {
        let parts = marks
            .into_iter()
            .filter_map(|mark| str::split_once(text, mark));
        parts.min_by_key(|(first, _)| first.len())
    };
    let mut cells = Vec::new();
    let mut rest = row;
    while let Some((_, cell)) = split(rest, ["<td>", "<th>"])
        && let Some((cell, next)) = split(cell, ["</td>", "</th>"])
    {
        cells.push(cell.trim());
        rest = next;
    }
    cells
}

/// A promotional price can share a cell with the one that follows it on a given date.
fn current<'a>(lines: &[&'a str], now: i64) -> Option<&'a str> {
    let (first, next) = match lines {
        [price] => return Some(price),
        [first, next] => (first, next),
        _ => return None,
    };
    let date = after(next, "starting ")?;
    let (date, _) = NaiveDate::parse_and_remainder(date, "%B %d, %Y").ok()?;
    let change = date.and_time(NaiveTime::MIN).and_utc().timestamp_millis();
    Some(if now < change { first } else { next })
}
