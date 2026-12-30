//! Most significant bit first. A zero private address index means absent.
use crate::infra::net::overlay;
use anyhow::{Context, Result, bail, ensure};
use ring::rand::{SecureRandom, SystemRandom};
use std::net::Ipv4Addr;

pub(super) const FIRST: u16 = 17460;
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const PRIVATE: [(u32, u32); 3] = [
    (0x0a00_0000, 1 << 24),
    (0xac10_0000, 1 << 20),
    (0xc0a8_0000, 1 << 16),
];
const TAIL: u32 = 0x6440_0000;

fn private_index(ip: u32) -> Option<u32> {
    let mut index = 1;
    for (base, count) in PRIVATE {
        if (base..base + count).contains(&ip) {
            return Some(index + ip - base);
        }
        index += count;
    }
    None
}

fn private_ip(mut index: u32) -> Result<u32> {
    if index == 0 {
        return Ok(0);
    }
    index -= 1;
    for (base, count) in PRIVATE {
        if index < count {
            return Ok(base + index);
        }
        index -= count;
    }
    bail!("invalid private address")
}

// The degree-14 CRC detects every changed five-bit symbol, including at field boundaries.
fn checksum(bits: &[u8]) -> u64 {
    let mut crc = 0u64;
    for &bit in bits {
        let carry = (crc >> 13) ^ u64::from(bit);
        crc = (crc << 1) & 0x3fff;
        if carry != 0 {
            crc ^= 0x0805;
        }
    }
    crc
}

pub(super) struct Code {
    pub port: u16,
    pub addresses: Vec<String>,
    pub secret: [u8; 8],
}

impl Code {
    pub fn generate(port: u16, addresses: &[String]) -> Result<(String, Self)> {
        ensure!(
            (FIRST..FIRST + 16).contains(&port),
            "invalid connection port"
        );
        let mut first = 0;
        let mut second = 0;
        let mut tail = 0;
        for ip in addresses.iter().filter_map(|s| s.parse::<Ipv4Addr>().ok()) {
            if overlay(ip) && u32::from(ip) != TAIL {
                tail = u32::from(ip) - TAIL;
            } else if first == 0 {
                first = ip.into();
            } else if second == 0 && u32::from(ip) != first {
                second = private_index(ip.into()).unwrap_or(0);
            }
        }
        let mut random = [0; 8];
        SystemRandom::new()
            .fill(&mut random)
            .map_err(|_| anyhow::anyhow!("no randomness"))?;
        let secret = u64::from_be_bytes(random) >> 4;
        let mut bits = Vec::with_capacity(160);
        for (value, width) in [
            (1, 3),
            (u64::from(port - FIRST), 4),
            (u64::from(first), 32),
            (u64::from(second), 25),
            (u64::from(tail), 22),
            (secret, 60),
        ] {
            bits.extend((0..width).rev().map(|i| ((value >> i) & 1) as u8));
        }
        let crc = checksum(&bits);
        bits.extend((0..14).rev().map(|i| ((crc >> i) & 1) as u8));
        let mut text = String::new();
        for (i, chunk) in bits.as_chunks::<5>().0.iter().enumerate() {
            if i > 0 && i % 4 == 0 {
                text.push('-');
            }
            let index = chunk.iter().fold(0usize, |n, b| n * 2 + usize::from(*b));
            text.push(ALPHABET[index] as char);
        }
        let code = Self::parse(&text)?;
        Ok((text, code))
    }

    pub fn parse(text: &str) -> Result<Self> {
        let mut bits = Vec::with_capacity(160);
        for byte in text.bytes() {
            let symbol = match byte.to_ascii_uppercase() {
                b'-' | b' ' => continue,
                b'O' => b'0',
                b'I' | b'L' => b'1',
                other => other,
            };
            ensure!(bits.len() < 160, "wrong code length");
            let index = ALPHABET
                .iter()
                .position(|&c| c == symbol)
                .context("invalid code character")?;
            bits.extend((0..5).rev().map(|i| ((index >> i) & 1) as u8));
        }
        ensure!(bits.len() == 160, "wrong code length");
        let crc = checksum(&bits[..146]);
        let mut bits = bits.into_iter();
        let mut take = |width| {
            bits.by_ref()
                .take(width)
                .fold(0u64, |n, b| 2 * n + u64::from(b))
        };
        ensure!(take(3) == 1, "unsupported pairing version");
        let port = FIRST + take(4) as u16;
        let first = take(32) as u32;
        let second = private_ip(take(25) as u32)?;
        let tail = take(22) as u32;
        let secret = take(60).to_be_bytes();
        ensure!(take(14) == crc, "wrong code checksum");
        let addresses = [first, second, if tail == 0 { 0 } else { TAIL + tail }]
            .into_iter()
            .filter(|ip| *ip != 0)
            .map(|ip| Ipv4Addr::from(ip).to_string())
            .collect();
        Ok(Self {
            port,
            addresses,
            secret,
        })
    }
}

pub fn check_code(text: &str) -> Result<()> {
    Code::parse(text).map(|_| ())
}
