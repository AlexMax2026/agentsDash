//! Names in the order in which people read them, as the system sorts them.
use std::{cmp::Ordering, iter::Peekable, str::Chars};

const SIGNS: &str = " _-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Piece {
    Sign(usize),
    /// The number of digits and the digits, without leading zeros.
    Number(usize, String),
    Letter(char),
}

struct Pieces<'a>(Peekable<Chars<'a>>);
impl Iterator for Pieces<'_> {
    type Item = Piece;
    fn next(&mut self) -> Option<Piece> {
        let next = self.0.next()?;
        if let Some(place) = SIGNS.find(next) {
            return Some(Piece::Sign(place));
        }
        if !next.is_ascii_digit() {
            return Some(Piece::Letter(next.to_lowercase().next().unwrap_or(next)));
        }
        let mut digits = String::from(next);
        while let Some(digit) = self.0.next_if(char::is_ascii_digit) {
            digits.push(digit);
        }
        let digits = digits.trim_start_matches('0');
        Some(Piece::Number(digits.len(), digits.to_owned()))
    }
}

/// Numbers by their value, whatever the case of letters. Only names that are equal by that depend on
/// how they are written.
pub fn compare(a: &str, b: &str) -> Ordering {
    let pieces = |name| Pieces(str::chars(name).peekable());
    pieces(a)
        .cmp(pieces(b))
        // Fewer zeros first, then lower case.
        .then_with(|| a.len().cmp(&b.len()))
        .then_with(|| b.cmp(a))
}
