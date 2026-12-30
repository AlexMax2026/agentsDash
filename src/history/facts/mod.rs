//! A book's authoritative records. No report types in this layer.
mod brake;
pub(crate) mod choices;
pub(crate) mod clocks;
pub(crate) mod damage;
pub mod events;
mod kind;
mod record;
pub mod reduced;
pub(crate) use brake::Paused;
pub use brake::{Cause, Removals};
pub(crate) use damage::{Damaged, SOUND};
pub use kind::*;
pub use record::verify;
pub use record::{Change, Record};
pub(crate) use record::{Row, own_body, put_record, store_record, sync};

use crate::history::store::codec::{Reader, put};
use anyhow::{Result, ensure};
use std::collections::BTreeMap;

pub const MAX_BODY: usize = 16 << 20;
// The bulk decoder otherwise reserves the full limit for every small frame.
// Streams without a size use the same bounded decoder.
fn decoded_size(frame: &[u8]) -> Result<usize> {
    const LIMIT: u64 = 32 << 20;
    let size = zstd::zstd_safe::get_frame_content_size(frame)
        .map_err(|_| anyhow::anyhow!("Invalid history frame"))?
        .unwrap_or(LIMIT);
    ensure!(size <= LIMIT, "Oversized history frame");
    Ok(size as usize)
}
pub(crate) fn decompress(frame: &[u8]) -> Result<Vec<u8>> {
    Ok(zstd::bulk::decompress(frame, decoded_size(frame)?)?)
}

pub fn field(out: &mut Vec<u8>, value: &[u8]) {
    put(out, value.len() as u64);
    out.extend_from_slice(value);
}
pub fn take<'a>(r: &mut Reader<'a>) -> Result<&'a [u8]> {
    let len = r.count(MAX_BODY);
    let v = r.take(len);
    r.finish()?;
    Ok(v)
}
pub fn end(r: &Reader<'_>) -> Result<()> {
    r.finish()?;
    ensure!(r.is_empty(), "Trailing bytes");
    Ok(())
}
#[derive(Default, Debug, PartialEq, Eq, Clone)]
pub struct Fields(pub BTreeMap<u32, Vec<u8>>);
impl Fields {
    pub fn set(&mut self, tag: u32, value: impl Into<Vec<u8>>) {
        self.0.insert(tag, value.into());
    }
    pub fn number(&mut self, tag: u32, n: u64) {
        let mut v = vec![];
        put(&mut v, n);
        self.set(tag, v);
    }
    pub fn encode(&self) -> Vec<u8> {
        let mut out = vec![];
        for (tag, value) in &self.0 {
            put(&mut out, u64::from(*tag));
            field(&mut out, value);
        }
        out
    }
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let mut r = Reader::new(bytes);
        let mut fields = Self::default();
        let mut last = 0;
        while !r.is_empty() {
            let tag = r.number();
            ensure!(tag > last, "Unordered record fields");
            last = tag;
            fields.set(tag, take(&mut r)?);
        }
        end(&r)?;
        Ok(fields)
    }
}
