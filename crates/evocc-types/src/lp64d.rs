//! The scalars of a record that RISC-V LP64D passes in floating-point
//! registers (`spec/evoir.md`, Section 9.3, `lp64d_mark`).

use std::fmt;

/// One scalar of a flattened record, with its place in the record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Lp64dPiece {
    /// Byte offset from the start of the record.
    pub offset: u32,
    /// A floating-point scalar; otherwise an integer one.
    pub float: bool,
    /// Width in bits: 32 or 64 for a float, 8, 16, 32 or 64 for an integer.
    pub bits: u8,
}

impl Lp64dPiece {
    #[must_use]
    pub const fn bytes(self) -> u64 {
        self.bits as u64 / 8
    }

    const fn valid(self) -> bool {
        if self.float {
            matches!(self.bits, 32 | 64)
        } else {
            matches!(self.bits, 8 | 16 | 32 | 64)
        }
    }
}

/// The one or two scalars that GCC 14 finds in a record by flattening it, in
/// the order of its members. At least one is a float: a record without a
/// float travels in integer registers and carries no pieces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Lp64dPieces {
    first: Lp64dPiece,
    second: Option<Lp64dPiece>,
}

impl Lp64dPieces {
    /// The pieces, or `None` unless there are one or two.
    #[must_use]
    pub fn new(pieces: &[Lp64dPiece]) -> Option<Self> {
        match *pieces {
            [first] => Some(Self {
                first,
                second: None,
            }),
            [first, second] => Some(Self {
                first,
                second: Some(second),
            }),
            _ => None,
        }
    }

    pub fn iter(self) -> impl Iterator<Item = Lp64dPiece> {
        std::iter::once(self.first).chain(self.second)
    }

    /// Whether the pieces lie in order inside a record of `size` bytes.
    pub(crate) fn valid(self, size: u64) -> bool {
        let mut end = 0;
        self.iter().any(|piece| piece.float)
            && self.iter().all(|piece| {
                let fits = piece.valid() && u64::from(piece.offset) >= end;
                end = u64::from(piece.offset) + piece.bytes();
                fits && end <= size
            })
    }
}

impl fmt::Display for Lp64dPieces {
    /// `f64@0+i32@8`: a kind letter, the width in bits, and the byte offset.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, piece) in self.iter().enumerate() {
            let kind = if piece.float { 'f' } else { 'i' };
            let plus = if index == 0 { "" } else { "+" };
            write!(f, "{plus}{kind}{}@{}", piece.bits, piece.offset)?;
        }
        Ok(())
    }
}
