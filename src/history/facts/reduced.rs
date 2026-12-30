//! One answer (or open turn) in one quarter hour. Keep extensions on reserialization.
use super::{Fields, end};
use crate::history::store::{SLOT, codec::Reader};
use anyhow::{Context, Result, ensure};

#[derive(Debug, PartialEq, Eq)]
pub struct Reduced {
    pub slot: u8,
    pub first: u32,
    pub last: u32,
    pub minutes: u16,
    pub answer: u64,
    pub key: [u8; 7],
    pub turn: String,
    pub own: Vec<u8>,
    pub linked: Vec<u8>,
    pub usage: [u64; 8],
    pub bytes: [u64; 16],
    pub counts: [u64; 2],
    pub messages: [u64; 5],
    pub timing: [u64; 4],
    pub outcome: u8,
    pub first_use: Vec<u8>,
    pub extensions: Fields,
}
fn numbers<const N: usize>(v: &[u8]) -> Result<[u64; N]> {
    let mut r = Reader::new(v);
    let a = std::array::from_fn(|_| r.unsigned());
    end(&r)?;
    Ok(a)
}
impl Reduced {
    /// A standalone fixture is a single tagged row. A retained block
    /// transposes the same fields so similar counts compress together.
    pub fn block(bytes: &[u8]) -> Result<Vec<Self>> {
        if !bytes.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]) {
            return Ok(vec![Self::read(bytes)?]);
        }
        let raw = super::decompress(bytes)?;
        let mut r = Reader::new(&raw);
        let n = r.count(65536);
        ensure!(n != 0, "Empty retained block");
        let mut rows = vec![Fields::default(); n];
        let mut last = 0;
        while !r.is_empty() {
            let tag = r.number();
            ensure!(tag > last, "Unordered reduced columns");
            last = tag;
            for row in &mut rows {
                let size = r.count(super::MAX_BODY + 1);
                if size > 0 {
                    let value = r.take(size - 1);
                    r.finish()?;
                    row.set(tag, value);
                }
            }
            r.finish()?;
        }
        end(&r)?;
        rows.into_iter().map(Self::from_fields).collect()
    }

    pub fn read(data: &[u8]) -> Result<Self> {
        Self::from_fields(Fields::decode(data)?)
    }

    fn from_fields(mut raw: Fields) -> Result<Self> {
        let mut field = |tag| raw.0.remove(&tag).context("Missing reduced event field");
        let slot = numbers::<1>(&field(1)?)?[0].try_into()?;
        let first = numbers::<1>(&field(2)?)?[0].try_into()?;
        let last = numbers::<1>(&field(3)?)?[0].try_into()?;
        let minutes = numbers::<1>(&field(4)?)?[0].try_into()?;
        ensure!(
            slot < 96 && first <= last && i64::from(last) < SLOT && (1..32768).contains(&minutes),
            "Invalid reduced time"
        );
        let value = Self {
            slot,
            first,
            last,
            minutes,
            answer: numbers::<1>(&field(5)?)?[0],
            key: field(6)?.as_slice().try_into()?,
            turn: String::from_utf8(field(7)?)?,
            own: field(8)?,
            linked: field(9)?,
            usage: numbers(&field(10)?)?,
            bytes: numbers(&field(11)?)?,
            counts: numbers(&field(12)?)?,
            messages: numbers(&field(13)?)?,
            timing: numbers(&field(14)?)?,
            outcome: numbers::<1>(&field(15)?)?[0].try_into()?,
            first_use: field(16)?,
            extensions: raw,
        };
        ensure!(
            value.counts[0] >= value.counts[1] && value.usage[7] <= 1,
            "Invalid reduced counts"
        );
        Ok(value)
    }
}
