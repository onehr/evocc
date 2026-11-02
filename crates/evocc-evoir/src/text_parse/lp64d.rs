//! The `sysv=`, `lp64d=` and `abi_align=` keys of a record mark (`spec/evoir.md`, Section 9.3).

use super::{Cursor, ParseResult};
use evocc_types::{Lp64dPiece, Lp64dPieces, SysvClasses};

impl Cursor<'_> {
    /// `", sysv=" class_list`.
    pub(super) fn sysv(&mut self) -> ParseResult<Option<SysvClasses>> {
        if !self.at(", sysv=") {
            return Ok(None);
        }
        self.expect(", sysv=")?;
        Ok(Some(self.ident()?.parse::<SysvClasses>()?))
    }

    /// `", lp64d=" piece ("+" piece)?`, where a piece is `f32`, `f64`, `i8`,
    /// `i16`, `i32` or `i64` followed by `@` and a byte offset.
    pub(super) fn lp64d(&mut self) -> ParseResult<Option<Lp64dPieces>> {
        if !self.at(", lp64d=") {
            return Ok(None);
        }
        self.expect(", lp64d=")?;
        let mut pieces = Vec::new();
        loop {
            let float = self.at("f");
            self.expect(if float { "f" } else { "i" })?;
            let bits = u8::try_from(self.index()?).map_err(|_| "invalid lp64d width")?;
            self.expect("@")?;
            let offset = u32::try_from(self.index()?).map_err(|_| "invalid lp64d offset")?;
            pieces.push(Lp64dPiece {
                offset,
                float,
                bits,
            });
            if !self.at("+") {
                break;
            }
            self.expect("+")?;
        }
        Lp64dPieces::new(&pieces)
            .map(Some)
            .ok_or_else(|| "a record mark has one or two lp64d pieces".into())
    }

    /// `", abi_align=" integer`.
    pub(super) fn abi_align(&mut self) -> ParseResult<Option<u8>> {
        if !self.at(", abi_align=") {
            return Ok(None);
        }
        self.expect(", abi_align=")?;
        let align = u8::try_from(self.index()?).map_err(|_| "invalid ABI alignment")?;
        Ok(Some(align))
    }
}
