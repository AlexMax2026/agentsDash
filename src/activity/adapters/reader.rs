use anyhow::Result;
use std::{
    fs::File,
    io::{BufRead, BufReader, Read, Seek, SeekFrom},
};

pub(crate) const MAX_LINE: u64 = 32 * 1024 * 1024;

pub(crate) fn reader(file: File, packed: bool, offset: u64) -> Result<Box<dyn BufRead>> {
    if packed {
        let mut d = zstd::Decoder::new(file)?;
        std::io::copy(&mut (&mut d).take(offset), &mut std::io::sink())?;
        Ok(Box::new(BufReader::new(d)))
    } else {
        let mut f = file;
        f.seek(SeekFrom::Start(offset))?;
        Ok(Box::new(BufReader::with_capacity(65536, f)))
    }
}
// A trailing partial line is retried at the exact byte offset after the next append.
pub(crate) fn read_line(r: &mut dyn BufRead, buf: &mut Vec<u8>) -> Result<(u64, bool)> {
    buf.clear();
    let mut n = 0;
    loop {
        let block = r.fill_buf()?;
        if block.is_empty() {
            return Ok((n, false));
        }
        let end = block.iter().position(|b| *b == b'\n').map(|i| i + 1);
        let count = end.unwrap_or(block.len());
        n += count as u64;
        if n <= MAX_LINE {
            buf.extend_from_slice(&block[..count])
        }
        r.consume(count);
        if end.is_some() {
            return Ok((n, true));
        }
    }
}
