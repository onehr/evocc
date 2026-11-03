//! `vec.pack` and `vec.extract` on x86-64 (`spec/evomir.md` Section 2.7).
//!
//! A vector lives in a `gpr32` (1, 2 or 4 bytes), a `simd64` (8 bytes) or a
//! `vec128` (16 bytes). The lanes of a pack go to the 16 bytes below `%rsp`
//! with one store each, and one load fills the register. An extract stores
//! the register there and loads the lane through the index, scaled by the
//! width of a lane. No call and no push comes between the stores and the
//! loads, so the red zone holds nothing else at that point. An index that
//! lies outside the vector stops with `E3011` before the load reads it.

use super::{suffix, Emitter};
use crate::{MInst, RegClass, VReg};

/// The `E3011` reason that a lane index outside the vector leaves in `ud1l`.
const INDEX_TRAP: u64 = 3011;
/// The vector in transit.
const TRANSIT: i64 = -16;

impl Emitter<'_> {
    /// A `vec.pack` or a `vec.extract`.
    pub(super) fn vector(&mut self, inst: &MInst) -> Result<(), String> {
        let MInst::Vector {
            dst,
            extract,
            lane_bits,
            bytes,
            args,
        } = inst
        else {
            unreachable!("a vector form")
        };
        if *extract {
            self.vector_extract(*dst, (args[0], args[1]), *lane_bits, *bytes)
        } else {
            self.vector_pack(*dst, args, *lane_bits, *bytes)
        }
    }

    fn vector_extract(
        &mut self,
        dst: VReg,
        (source, index): (VReg, VReg),
        lane_bits: u16,
        bytes: u8,
    ) -> Result<(), String> {
        let lanes = u64::from(bytes) * 8 / u64::from(lane_bits);
        let index = if index.class == RegClass::Gpr32 {
            self.line(format!("movl {}, %r10d", self.reg(index, 32)));
            "%r10".to_owned()
        } else {
            self.reg(index, 64)
        };
        let inside = self.local_label();
        self.line(format!("cmpq ${lanes}, {index}"));
        self.line(format!("jb {inside}"));
        self.line(format!("ud1l {INDEX_TRAP}(%eax), %eax"));
        self.place_label(&inside);
        self.vector_to_transit(source, bytes)?;
        let (load, bits) = match lane_bits {
            8 => ("movzbl", 32),
            16 => ("movzwl", 32),
            32 => ("movl", 32),
            64 => ("movq", 64),
            _ => return Err("a vector lane has 8, 16, 32 or 64 bits".into()),
        };
        self.line(format!(
            "{load} {TRANSIT}(%rsp,{index},{}), {}",
            lane_bits / 8,
            self.reg(dst, bits)
        ));
        Ok(())
    }

    fn vector_pack(
        &mut self,
        dst: VReg,
        lanes: &[VReg],
        lane_bits: u16,
        bytes: u8,
    ) -> Result<(), String> {
        for (index, lane) in lanes.iter().enumerate() {
            self.line(format!(
                "mov{} {}, {}(%rsp)",
                suffix(lane_bits),
                self.reg(*lane, lane_bits),
                TRANSIT + index as i64 * i64::from(lane_bits / 8)
            ));
        }
        let at = format!("{TRANSIT}(%rsp)");
        match (dst.class, bytes) {
            (RegClass::Gpr32, 1) => self.line(format!("movzbl {at}, {}", self.reg(dst, 32))),
            (RegClass::Gpr32, 2) => self.line(format!("movzwl {at}, {}", self.reg(dst, 32))),
            (RegClass::Gpr32, 4) => self.line(format!("movl {at}, {}", self.reg(dst, 32))),
            (RegClass::Simd64, 8) => self.line(format!("movq {at}, {}", self.xmm(dst))),
            (RegClass::Vec128, 16) => self.line(format!("movups {at}, {}", self.xmm(dst))),
            _ => return Err("x86-64 keeps a vector in a gpr32, a simd64 or a vec128".into()),
        }
        Ok(())
    }

    /// The vector in `source` goes to the transit bytes.
    fn vector_to_transit(&mut self, source: VReg, bytes: u8) -> Result<(), String> {
        let at = format!("{TRANSIT}(%rsp)");
        match (source.class, bytes) {
            (RegClass::Gpr32, 1 | 2 | 4) => {
                let bits = u16::from(bytes) * 8;
                self.line(format!(
                    "mov{} {}, {at}",
                    suffix(bits),
                    self.reg(source, bits)
                ));
            }
            (RegClass::Simd64, 8) => self.line(format!("movq {}, {at}", self.xmm(source))),
            (RegClass::Vec128, 16) => self.line(format!("movups {}, {at}", self.xmm(source))),
            _ => return Err("x86-64 keeps a vector in a gpr32, a simd64 or a vec128".into()),
        }
        Ok(())
    }
}
