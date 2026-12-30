//! Integers, columns and compressed blocks. Knows nothing about events or SQLite.
//!
//! ```text
//! block = format byte | checksum, 4 bytes | raw length | one zstd frame
//! raw   = column count | (tag byte, length) per column | column bytes
//! other = checksum, 4 bytes | content
//! ```
//!
//! The checksum is the start of blake3 over a `Seal` and all other bytes of the value. So it also
//! fails for a valid value that is read in the place of another one. zstd's own checksum covers
//! only the decompressed content, and some bits of a frame can change without changing it.
use anyhow::{Context, Result, ensure};
use zstd::bulk::{Compressor, Decompressor};

const FORMAT: u8 = 1;
const LEVEL: i32 = 3;
/// Larger blocks are refused before any memory is reserved for them.
const MAX_RAW: usize = 64 << 20;
const CHECKSUM: usize = 4;
const HEAD: usize = 1 + CHECKSUM;

/// What a stored value is. The numbers go into its checksum, so append only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Role {
    Core = 1,
    Refs = 2,
    Rollup = 3,
    Identity = 4,
}

/// What a stored value is and the number of its row. Neither is stored with the value, but its
/// checksum covers both.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seal {
    pub role: Role,
    pub id: i64,
}
impl Seal {
    /// The start of a value that is not a block. Append the content and `close` it.
    pub fn space() -> Vec<u8> {
        vec![0; CHECKSUM]
    }
    pub fn close(self, value: &mut [u8]) {
        let (space, content) = value.split_at_mut(CHECKSUM);
        space.copy_from_slice(&self.checksum(&[content]));
    }
    pub fn open(self, value: &[u8]) -> Result<&[u8]> {
        let (checksum, content) = value.split_at_checked(CHECKSUM).context("Damaged data")?;
        ensure!(self.checksum(&[content]) == checksum, "Damaged data");
        Ok(content)
    }

    fn checksum(self, parts: &[&[u8]]) -> [u8; CHECKSUM] {
        let mut hasher = blake3::Hasher::new();
        hasher.update(&[self.role as u8]);
        hasher.update(&self.id.to_le_bytes());
        for part in parts {
            hasher.update(part);
        }
        let mut start = [0; CHECKSUM];
        start.copy_from_slice(&hasher.finalize().as_bytes()[..CHECKSUM]);
        start
    }
}

pub fn put(out: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        out.push(value as u8 | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

pub fn put_signed(out: &mut Vec<u8>, value: i64) {
    put(out, ((value << 1) ^ (value >> 63)) as u64);
}

pub fn put_delta(out: &mut Vec<u8>, from: i64, to: i64) {
    put_signed(out, to.wrapping_sub(from));
}

/// 0 means none and other values are stored plus one. Negative values follow an escape, because
/// `Option<i64>` has one value more than a `u64`.
pub fn put_optional(out: &mut Vec<u8>, value: Option<i64>) {
    match value {
        None => put(out, 0),
        Some(value) if value >= 0 => put(out, value as u64 + 1),
        Some(value) => {
            put(out, u64::MAX);
            put_signed(out, value);
        }
    }
}

pub fn put_runs(out: &mut Vec<u8>, values: impl IntoIterator<Item = u32>) {
    let mut before = 0;
    let mut run: Option<(u32, u64)> = None;
    let mut flush = |(value, count): (u32, u64)| {
        put_delta(out, before, value.into());
        put(out, count);
        before = value.into();
    };
    for value in values {
        match &mut run {
            Some((current, count)) if *current == value => *count += 1,
            _ => {
                if let Some(done) = run.replace((value, 1)) {
                    flush(done);
                }
            }
        }
    }
    if let Some(done) = run {
        flush(done);
    }
}

/// The distinct values in order of appearance, then one index per row unless there is only one
/// value. Meant for few distinct values. `Reader::dictionary` reads it.
pub fn put_dictionary(out: &mut Vec<u8>, values: &[u32]) {
    let mut list = Vec::new();
    let mut indexes = Vec::with_capacity(values.len());
    for value in values {
        let index = list.iter().position(|v| v == value).unwrap_or_else(|| {
            list.push(*value);
            list.len() - 1
        });
        indexes.push(index);
    }
    if list.is_empty() {
        return;
    }
    put(out, list.len() as u64);
    for &value in &list {
        put(out, value.into());
    }
    if list.len() > 1 {
        for index in indexes {
            put(out, index as u64);
        }
    }
}

#[derive(Default)]
pub struct Sparse {
    bytes: Vec<u8>,
    next: usize,
}
impl Sparse {
    /// Starts the value of `row` and returns where to write it. Rows must ascend.
    pub fn at(&mut self, row: usize) -> &mut Vec<u8> {
        put(&mut self.bytes, row.wrapping_sub(self.next) as u64);
        self.next = row + 1;
        &mut self.bytes
    }
    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }
}

/// Reads one column and never panics. After a read past the end or an impossible value every
/// further read gives 0, `is_empty` is true and `finish` reports it, so callers check only once.
#[derive(Clone, Debug, Default)]
pub struct Reader<'a> {
    bytes: &'a [u8],
    damaged: bool,
}
impl<'a> Reader<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Self {
            bytes,
            damaged: false,
        }
    }

    /// Nothing is left to read. True from the start for a column that was not recorded.
    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    pub fn fail(&mut self) {
        self.bytes = &[];
        self.damaged = true;
    }

    /// Whether every read so far was valid. Bytes that were not read are no error.
    pub fn finish(&self) -> Result<()> {
        ensure!(!self.damaged, "Damaged column");
        Ok(())
    }

    #[inline]
    pub fn byte(&mut self) -> u8 {
        match self.bytes.split_first() {
            Some((&byte, rest)) => {
                self.bytes = rest;
                byte
            }
            None => {
                self.fail();
                0
            }
        }
    }

    pub fn take(&mut self, count: usize) -> &'a [u8] {
        match self.bytes.split_at_checked(count) {
            Some((taken, rest)) => {
                self.bytes = rest;
                taken
            }
            None => {
                self.fail();
                &[]
            }
        }
    }

    #[inline]
    pub fn unsigned(&mut self) -> u64 {
        let first = self.byte();
        if first < 0x80 {
            return first.into();
        }
        let mut value = u64::from(first & 0x7f);
        for shift in (7..64).step_by(7) {
            let byte = self.byte();
            // The tenth byte has room for one more bit.
            if self.damaged || (shift == 63 && byte > 1) {
                break;
            }
            value |= u64::from(byte & 0x7f) << shift;
            if byte < 0x80 {
                return value;
            }
        }
        self.fail();
        0
    }

    #[inline]
    pub fn signed(&mut self) -> i64 {
        let value = self.unsigned();
        (value >> 1) as i64 ^ -((value & 1) as i64)
    }

    #[inline]
    pub fn delta(&mut self, from: i64) -> i64 {
        from.wrapping_add(self.signed())
    }

    #[inline]
    pub fn optional(&mut self) -> Option<i64> {
        match self.unsigned() {
            0 => None,
            u64::MAX => Some(self.signed()),
            value => match i64::try_from(value - 1) {
                Ok(value) => Some(value),
                Err(_) => {
                    self.fail();
                    None
                }
            },
        }
    }

    #[inline]
    pub fn number(&mut self) -> u32 {
        match u32::try_from(self.unsigned()) {
            Ok(value) => value,
            Err(_) => {
                self.fail();
                0
            }
        }
    }

    /// A number of items, at most `limit`. Use it for everything that reserves memory or repeats.
    #[inline]
    pub fn count(&mut self, limit: usize) -> usize {
        match usize::try_from(self.unsigned()) {
            Ok(value) if value <= limit => value,
            _ => {
                self.fail();
                0
            }
        }
    }

    /// Calls `run(value, count)` for runs that cover exactly `rows` rows. A column that was not
    /// recorded has no runs.
    pub fn runs(&mut self, rows: usize, mut run: impl FnMut(u32, usize)) {
        if self.is_empty() {
            return;
        }
        let mut left = rows;
        let mut value = 0;
        while left > 0 {
            value = self.delta(value);
            let count = self.count(left);
            let Ok(value) = u32::try_from(value) else {
                return self.fail();
            };
            if count == 0 {
                return self.fail();
            }
            run(value, count);
            left -= count;
        }
        if !self.is_empty() {
            self.fail();
        }
    }

    /// Replaces `out` with one value per row. It stays empty when the column was not recorded or
    /// is damaged.
    pub fn dictionary(&mut self, rows: usize, out: &mut Vec<u32>) {
        out.clear();
        if self.is_empty() {
            return;
        }
        // The list sits in front of the rows until they are resolved, which saves a buffer.
        let distinct = self.count(rows);
        for _ in 0..distinct {
            out.push(self.number());
        }
        match distinct {
            0 => self.fail(),
            1 => out.resize(rows, out[0]),
            _ => {
                for _ in 0..rows {
                    let index = self.count(distinct - 1);
                    out.push(out[index]);
                }
                out.drain(..distinct);
            }
        }
        if self.damaged {
            out.clear();
        }
    }

    /// Calls `value(row, reader)` for every recorded row, in ascending order and below `rows`.
    /// The callback reads exactly what was written for that row.
    pub fn sparse(&mut self, rows: usize, mut value: impl FnMut(usize, &mut Self)) {
        let mut next = 0;
        while !self.is_empty() {
            let gap = self.count(rows);
            if self.damaged || gap >= rows - next {
                return self.fail();
            }
            next += gap;
            value(next, self);
            next += 1;
        }
    }
}

/// Builds blocks. Keep one per writing thread, because its zstd context is large.
pub struct Packer {
    zstd: Compressor<'static>,
    raw: Vec<u8>,
}
impl Packer {
    pub fn new() -> Result<Self> {
        Ok(Self {
            zstd: Compressor::new(LEVEL)?,
            raw: Vec::new(),
        })
    }

    /// One block of (tag, bytes) columns. Empty columns are left out and tags must be distinct.
    /// Only the same seal opens it again.
    pub fn pack(&mut self, seal: Seal, columns: &[(u8, Vec<u8>)]) -> Result<Vec<u8>> {
        let used = || columns.iter().filter(|(_, bytes)| !bytes.is_empty());
        self.raw.clear();
        put(&mut self.raw, used().count() as u64);
        for (i, (tag, bytes)) in used().enumerate() {
            ensure!(
                used().take(i).all(|(other, _)| other != tag),
                "Column {tag} appears twice"
            );
            self.raw.push(*tag);
            put(&mut self.raw, bytes.len() as u64);
        }
        for (_, bytes) in used() {
            self.raw.extend_from_slice(bytes);
        }
        ensure!(self.raw.len() <= MAX_RAW, "Block is too large");
        let mut block = vec![0; HEAD];
        put(&mut block, self.raw.len() as u64);
        block.extend(self.zstd.compress(&self.raw)?);
        block[0] = FORMAT;
        let checksum = seal.checksum(&[&[FORMAT], &block[HEAD..]]);
        block[1..HEAD].copy_from_slice(&checksum);
        Ok(block)
    }
}

/// Opens blocks. Keep one per reading thread.
pub struct Unpacker {
    zstd: Decompressor<'static>,
}
impl Unpacker {
    pub fn new() -> Result<Self> {
        Ok(Self {
            zstd: Decompressor::new()?,
        })
    }

    /// Checks and decompresses `block`, or copies the raw columns that a reader of the history projects,
    /// into `raw`, a buffer that the caller reuses. A block that
    /// was packed with another seal is damaged.
    pub fn unpack<'a>(
        &mut self,
        seal: Seal,
        block: &[u8],
        raw: &'a mut Vec<u8>,
    ) -> Result<Columns<'a>> {
        if block.first() == Some(&0) {
            let data = seal.open(&block[1..])?;
            ensure!(data.len() <= MAX_RAW, "Oversized projected block");
            raw.clear();
            raw.extend_from_slice(data);
            return Columns::new(raw);
        }
        let (head, body) = block.split_at_checked(HEAD).context("Damaged block")?;
        ensure!(head[0] == FORMAT, "Unknown block format {}", head[0]);
        ensure!(
            seal.checksum(&[&[FORMAT], body]) == head[1..],
            "Damaged block"
        );
        let mut body = Reader::new(body);
        let length = body.count(MAX_RAW);
        body.finish().context("Damaged block")?;
        raw.clear();
        raw.reserve(length);
        let written = self
            .zstd
            .decompress_to_buffer(body.bytes, raw)
            .context("Damaged block")?;
        ensure!(written == length, "Damaged block");
        Columns::new(raw)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Columns<'a> {
    count: usize,
    directory: &'a [u8],
    bytes: &'a [u8],
}
impl<'a> Columns<'a> {
    pub(crate) fn new(raw: &'a [u8]) -> Result<Self> {
        let mut reader = Reader::new(raw);
        let count = reader.count(usize::from(u8::MAX) + 1);
        let directory = reader.bytes;
        let mut total = 0usize;
        for _ in 0..count {
            reader.byte();
            total = total.saturating_add(reader.count(MAX_RAW));
        }
        reader.finish().context("Damaged block")?;
        ensure!(reader.bytes.len() == total, "Damaged block");
        Ok(Self {
            count,
            directory,
            bytes: reader.bytes,
        })
    }

    /// The column with this tag. One that was not recorded is an empty reader.
    pub fn get(&self, tag: u8) -> Reader<'a> {
        let mut directory = Reader::new(self.directory);
        let mut bytes = Reader::new(self.bytes);
        for _ in 0..self.count {
            let found = directory.byte();
            let column = bytes.take(directory.count(MAX_RAW));
            if found == tag {
                return Reader::new(column);
            }
        }
        Reader::default()
    }
}
