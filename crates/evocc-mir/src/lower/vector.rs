//! `vec.pack`, `vec.extract` and `vec.bitcast` (EvoMIR Section 2.7), and the
//! registers that a vector value lives in.

use super::*;
use std::cell::Cell;

/// Where a vector of 8 or 16 bytes lives.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Representation {
    /// `simd64` and `simd128`: AArch64.
    Simd,
    /// `simd64` and `vec128`: x86-64, whose `simd128` is also the `f80`.
    Sse,
    /// `gpr64`, and a pair of them for 16 bytes: RISC-V64 has no vector register.
    General,
}

thread_local! {
    static REPRESENTATION: Cell<Representation> = const { Cell::new(Representation::Simd) };
}

/// While the value lives, lowering for `target` holds a vector in the
/// registers of that target.
pub(crate) struct Scope(Representation);

impl Drop for Scope {
    fn drop(&mut self) {
        REPRESENTATION.with(|flag| flag.set(self.0));
    }
}

pub(crate) fn scope(target: Target) -> Scope {
    let before = REPRESENTATION.with(Cell::get);
    REPRESENTATION.with(|flag| {
        flag.set(match target.isa() {
            crate::Isa::Aarch64 => Representation::Simd,
            crate::Isa::X86_64 => Representation::Sse,
            crate::Isa::Riscv64 => Representation::General,
        })
    });
    Scope(before)
}

/// The class of a vector value (or of each half of a 16-byte one).
pub(crate) fn class(ty: &EvoIRType) -> Result<RegClass, (&'static str, &'static str)> {
    let representation = REPRESENTATION.with(Cell::get);
    match (vector_bytes(ty), representation) {
        (Some(1 | 2 | 4), _) => Ok(RegClass::Gpr32),
        (Some(8), Representation::General) | (Some(16), Representation::General) => {
            Ok(RegClass::Gpr64)
        }
        (Some(8), _) => Ok(RegClass::Simd64),
        (Some(16), Representation::Sse) => Ok(RegClass::Vec128),
        (Some(16), Representation::Simd) => Ok(RegClass::Simd128),
        _ => Err(E4002),
    }
}

/// The load and the store of a vector of 8 bytes: a `gpr64` access on RISC-V64,
/// and the `d` access of a `simd64` elsewhere.
pub(crate) fn eight_bytes() -> (LoadKind, StoreKind) {
    if REPRESENTATION.with(Cell::get) == Representation::General {
        (LoadKind::X, StoreKind::X)
    } else {
        (LoadKind::D, StoreKind::D)
    }
}

/// Whether `ty` is a 16-byte vector in two general registers.
pub(crate) fn pair(ty: &EvoIRType) -> bool {
    REPRESENTATION.with(Cell::get) == Representation::General && vector_bytes(ty) == Some(16)
}

pub(super) fn lower_vector(
    lowerer: &mut Lowerer,
    insts: &mut Vec<MInst>,
    vector: &evocc_evoir::VectorInst,
) -> Result<(), String> {
    use evocc_evoir::VectorOp;
    vector.validate()?;
    let bytes = vector_bytes(&vector.result.ty)
        .or_else(|| vector_bytes(&vector.arguments[0].ty))
        .ok_or("invalid vector representation size")? as u8;
    match vector.op {
        VectorOp::Aes(op) => {
            let dst = lowerer.fresh(RegClass::Simd128);
            insts.push(MInst::Aes {
                dst,
                op,
                args: vector
                    .arguments
                    .iter()
                    .map(|v| lowerer.reg(v))
                    .collect::<Result<_, _>>()?,
            });
            lowerer.bind(&vector.result, dst);
            Ok(())
        }
        VectorOp::Pack => pack(lowerer, insts, vector, bytes),
        VectorOp::Extract => extract(lowerer, insts, vector, bytes),
        VectorOp::Bitcast => bitcast(lowerer, insts, vector, bytes),
    }
}

fn pack(
    lowerer: &mut Lowerer,
    insts: &mut Vec<MInst>,
    vector: &evocc_evoir::VectorInst,
    bytes: u8,
) -> Result<(), String> {
    let (result, args) = (&vector.result, &vector.arguments);
    let (_, lane_bits) = evocc_evoir::vector_shape(&result.ty).ok_or("invalid vector shape")?;
    let dst = lowerer.fresh(class_of(&result.ty).map_err(|e| e.1)?);
    let (lane_bits, arguments) =
        if let Some((_, kind)) = evocc_evoir::floating_vector_shape(&result.ty) {
            // Section 2.7: a floating lane moves to a general register as its
            // exact bits, and the integer lane move packs it.
            let mut lanes = Vec::with_capacity(args.len());
            for value in args {
                let source = lowerer.reg(value)?;
                let raw = lowerer.fresh(if lane_bits == 32 {
                    RegClass::Gpr32
                } else {
                    RegClass::Gpr64
                });
                insts.push(MInst::Floating {
                    strict: false,
                    integer_bits: 0,
                    dst: raw,
                    op: evocc_evoir::FloatingOp::ToBits,
                    kind,
                    args: vec![source],
                });
                lanes.push(raw);
            }
            (lane_bits, lanes)
        } else if lane_bits == 128 {
            (
                64,
                args.iter()
                    .map(|v| lowerer.registers(v))
                    .collect::<Result<Vec<_>, _>>()?
                    .into_iter()
                    .flatten()
                    .collect(),
            )
        } else {
            (
                lane_bits,
                args.iter()
                    .map(|v| lowerer.reg(v))
                    .collect::<Result<Vec<_>, _>>()?,
            )
        };
    if REPRESENTATION.with(Cell::get) == Representation::Simd {
        insts.push(MInst::Vector {
            dst,
            extract: false,
            lane_bits,
            bytes,
            args: arguments,
        });
        lowerer.bind(result, dst);
    } else {
        join_lanes(lowerer, insts, (result, &arguments), (lane_bits, bytes));
    }
    Ok(())
}

fn extract(
    lowerer: &mut Lowerer,
    insts: &mut Vec<MInst>,
    vector: &evocc_evoir::VectorInst,
    bytes: u8,
) -> Result<(), String> {
    let (result, args) = (&vector.result, &vector.arguments);
    let (_, lane_bits) = evocc_evoir::vector_shape(&args[0].ty).ok_or("invalid vector shape")?;
    let lanes = u64::from(bytes) * 8 / u64::from(lane_bits);
    let index = vector_index(lowerer, insts, &args[1], lanes)?;
    // The lane, as the bits of an integer: a pair holds a vector of 16 bytes
    // in two words, and the word of the lane is picked first.
    let (source, index) = if pair(&args[0].ty) && lane_bits < 128 {
        select_word(lowerer, insts, &args[0], index, lane_bits)?
    } else {
        (lowerer.reg(&args[0])?, index)
    };
    let word_bytes = if pair(&args[0].ty) { 8 } else { bytes };
    if lane_bits == 128 {
        // There is one 128-bit lane in a short vector. Keep the original
        // index check by extracting its first 64-bit half.
        let twice = lowerer.word_binary_imm(insts, BinOp::Lsl, index, 1);
        if pair(&args[0].ty) {
            let (_, high) = lowerer.pair(&args[0])?;
            let low = lowerer.fresh(RegClass::Gpr64);
            insts.push(MInst::Vector {
                dst: low,
                extract: true,
                lane_bits: 64,
                bytes: 8,
                args: vec![source, twice],
            });
            lowerer.bind_pair(result, low, high);
            return Ok(());
        }
        let second = lowerer.word_binary_imm(insts, BinOp::Add, twice, 1);
        let (low, high) = lowerer.fresh_pair();
        for (dst, index) in [(low, twice), (high, second)] {
            insts.push(MInst::Vector {
                dst,
                extract: true,
                lane_bits: 64,
                bytes,
                args: vec![source, index],
            });
        }
        lowerer.bind_pair(result, low, high);
        return Ok(());
    }
    // Section 2.7: a floating lane is read as the integer of its bits, and an
    // exact bit move gives the floating value.
    let floating = evocc_evoir::floating_vector_shape(&args[0].ty).map(|(_, kind)| kind);
    let lane_class = match (floating, lane_bits) {
        (Some(_), 32) => RegClass::Gpr32,
        (Some(_), _) => RegClass::Gpr64,
        (None, _) => class_of(&result.ty).map_err(|e| e.1)?,
    };
    let raw = lowerer.fresh(lane_class);
    insts.push(MInst::Vector {
        dst: raw,
        extract: true,
        lane_bits,
        bytes: word_bytes,
        args: vec![source, index],
    });
    if let Some(kind) = floating {
        let dst = lowerer.fresh(class_of(&result.ty).map_err(|e| e.1)?);
        insts.push(MInst::Floating {
            strict: false,
            integer_bits: 0,
            dst,
            op: evocc_evoir::FloatingOp::FromBits,
            kind,
            args: vec![raw],
        });
        lowerer.bind(result, dst);
    } else {
        lowerer.bind(result, raw);
    }
    Ok(())
}

/// The word of a vector of 16 bytes in two registers that holds lane `index`
/// of `lane_bits` bits, and the lane's index inside the word. The index of an
/// invalid lane is the count of lanes, and it stays out of range in the word.
fn select_word(
    lowerer: &mut Lowerer,
    insts: &mut Vec<MInst>,
    vector: &Value,
    index: VReg,
    lane_bits: u16,
) -> Result<(VReg, VReg), String> {
    let (low, high) = lowerer.pair(vector)?;
    let per_word = lowerer.word(insts, u64::from(64 / lane_bits));
    let flags = lowerer.fresh(RegClass::Flags);
    insts.push(MInst::Cmp {
        dst: flags,
        lhs: index,
        rhs: per_word,
        width: Width::X,
    });
    let word = lowerer.fresh(RegClass::Gpr64);
    insts.push(MInst::Csel {
        dst: word,
        flags,
        lhs: low,
        rhs: high,
        cond: Cond::Lo,
        width: Width::X,
    });
    // A flags value has one consumer: the other selection compares again.
    let zero = lowerer.word(insts, 0);
    let flags = lowerer.fresh(RegClass::Flags);
    insts.push(MInst::Cmp {
        dst: flags,
        lhs: index,
        rhs: per_word,
        width: Width::X,
    });
    let skipped = lowerer.fresh(RegClass::Gpr64);
    insts.push(MInst::Csel {
        dst: skipped,
        flags,
        lhs: zero,
        rhs: per_word,
        cond: Cond::Lo,
        width: Width::X,
    });
    let inside = lowerer.word_binary(insts, BinOp::Sub, index, skipped);
    Ok((word, inside))
}

fn bitcast(
    lowerer: &mut Lowerer,
    insts: &mut Vec<MInst>,
    vector: &evocc_evoir::VectorInst,
    bytes: u8,
) -> Result<(), String> {
    let (result, args) = (&vector.result, &vector.arguments);
    let lane_bits = u16::from(bytes).min(8) * 8;
    if vector_bytes(&result.ty).is_some() && vector_bytes(&args[0].ty).is_some() {
        lowerer.bind(result, lowerer.reg(&args[0])?);
        if let Ok((_, high)) = lowerer.pair(&args[0]) {
            let low = lowerer.reg(&args[0])?;
            lowerer.bind_pair(result, low, high);
        }
    } else if vector_bytes(&result.ty).is_some() {
        let words = lowerer.registers(&args[0])?;
        if REPRESENTATION.with(Cell::get) == Representation::Simd {
            let dst = lowerer.fresh(class_of(&result.ty).map_err(|e| e.1)?);
            insts.push(MInst::Vector {
                dst,
                extract: false,
                lane_bits,
                bytes,
                args: words,
            });
            lowerer.bind(result, dst);
        } else {
            join_lanes(lowerer, insts, (result, &words), (lane_bits, bytes));
        }
    } else if REPRESENTATION.with(Cell::get) == Representation::General {
        // A vector is its bits in general registers.
        let words = lowerer.registers(&args[0])?;
        match words[..] {
            [low, high] => lowerer.bind_pair(result, low, high),
            _ => lowerer.bind(result, words[0]),
        }
    } else {
        let source = lowerer.reg(&args[0])?;
        let low = lowerer.fresh(class_of(&result.ty).map_err(|e| e.1)?);
        let zero = lowerer.word(insts, 0);
        insts.push(MInst::Vector {
            dst: low,
            extract: true,
            lane_bits,
            bytes,
            args: vec![source, zero],
        });
        if is_pair(&result.ty) {
            let high = lowerer.fresh(RegClass::Gpr64);
            let one = lowerer.word(insts, 1);
            insts.push(MInst::Vector {
                dst: high,
                extract: true,
                lane_bits: 64,
                bytes,
                args: vec![source, one],
            });
            lowerer.bind_pair(result, low, high);
        } else {
            lowerer.bind(result, low);
        }
    }
    Ok(())
}

/// Bind `result` to the vector that `lanes` make, in the registers of a target
/// that builds no vector with a machine form: the lanes join into words of 32
/// bits (a vector of 1, 2 or 4 bytes) or 64 bits, in general registers. x86-64
/// then moves a word into the `simd64` of an 8-byte vector, and two into the
/// `vec128` of a 16-byte one.
fn join_lanes(
    lowerer: &mut Lowerer,
    insts: &mut Vec<MInst>,
    (result, lanes): (&Value, &[VReg]),
    (lane_bits, bytes): (u16, u8),
) {
    let (width, word_bits) = if bytes <= 4 {
        (Width::W, u16::from(bytes) * 8)
    } else {
        (Width::X, 64)
    };
    let words: Vec<VReg> = lanes
        .chunks(usize::from(word_bits / lane_bits))
        .map(|chunk| {
            let mut word = lowerer.zero_extend(insts, chunk[0], lane_bits, width);
            for (index, lane) in chunk.iter().enumerate().skip(1) {
                let lane = lowerer.zero_extend(insts, *lane, lane_bits, width);
                let shift = index as u64 * u64::from(lane_bits);
                let lane = lowerer.binary_imm(insts, BinOp::Lsl, lane, shift, width);
                word = lowerer.binary(insts, BinOp::Orr, word, lane, width);
            }
            word
        })
        .collect();
    match (REPRESENTATION.with(Cell::get), bytes) {
        (Representation::Sse, 8) => {
            let dst = lowerer.fresh(RegClass::Simd64);
            insts.push(MInst::Floating {
                strict: false,
                integer_bits: 0,
                dst,
                op: evocc_evoir::FloatingOp::FromBits,
                kind: evocc_types::FloatKind::F64,
                args: words,
            });
            lowerer.bind(result, dst);
        }
        (Representation::Sse, 16) => {
            let dst = lowerer.fresh(RegClass::Vec128);
            insts.push(MInst::Vector {
                dst,
                extract: false,
                lane_bits: 64,
                bytes,
                args: words,
            });
            lowerer.bind(result, dst);
        }
        _ if words.len() == 2 => lowerer.bind_pair(result, words[0], words[1]),
        _ => lowerer.bind(result, words[0]),
    }
}

/// Preserve an invalid full-width index as an out-of-range sentinel before
/// selecting machine-width lanes. In particular, do not truncate bits<128>
/// or multiply a large index before checking it.
fn vector_index(
    lowerer: &mut Lowerer,
    insts: &mut Vec<MInst>,
    value: &Value,
    lanes: u64,
) -> Result<VReg, String> {
    let parts = lowerer.registers(value)?;
    let low = lowerer.fresh(RegClass::Gpr64);
    insts.push(MInst::Mov {
        dst: low,
        src: parts[0],
    });
    let limit = lowerer.word(insts, lanes);
    let flags = lowerer.fresh(RegClass::Flags);
    insts.push(MInst::Cmp {
        dst: flags,
        lhs: low,
        rhs: limit,
        width: Width::X,
    });
    let bounded = lowerer.fresh(RegClass::Gpr64);
    insts.push(MInst::Csel {
        dst: bounded,
        flags,
        lhs: low,
        rhs: limit,
        cond: Cond::Lo,
        width: Width::X,
    });
    if let Some(high) = parts.get(1) {
        let zero = lowerer.word(insts, 0);
        let flags = lowerer.fresh(RegClass::Flags);
        insts.push(MInst::Cmp {
            dst: flags,
            lhs: *high,
            rhs: zero,
            width: Width::X,
        });
        let result = lowerer.fresh(RegClass::Gpr64);
        insts.push(MInst::Csel {
            dst: result,
            flags,
            lhs: bounded,
            rhs: limit,
            cond: Cond::Eq,
            width: Width::X,
        });
        Ok(result)
    } else {
        Ok(bounded)
    }
}
