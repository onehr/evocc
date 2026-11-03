use crate::generic::abi::{ArgumentCursor, ArgumentPlacement};
use crate::generic::allocation::AllocClass;
use crate::lower::{class_of, EvoIRType, ParamMark, RecordPlan, RecordShape};
use crate::RegClass;
use evocc_types::{SysvClass, SysvClasses};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ArgumentKind {
    Scalar,
    Record(RecordShape),
    Memory(RecordShape),
    Destination(RecordShape),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Argument {
    pub index: usize,
    pub kind: ArgumentKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Plan {
    pub arguments: Vec<Argument>,
    pub placements: Vec<ArgumentPlacement>,
    pub flattened: usize,
    /// The registers of each bank and the bytes of stack that the arguments
    /// consume, which is where a variadic callee finds the first anonymous one.
    pub named: (u8, u8, u64),
}

/// One eightbyte of a record that travels in a register: its offset, the
/// bytes it holds and whether an SSE register carries it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Piece {
    pub offset: u64,
    pub size: u64,
    pub sse: bool,
}

/// Whether an argument of this record is copied to the stack: a record of
/// class MEMORY, X87 or COMPLEX_X87 takes no register.
pub(crate) fn passed_in_memory(shape: RecordShape) -> bool {
    matches!(
        shape.sysv,
        Some(SysvClasses::Memory | SysvClasses::X87 | SysvClasses::ComplexX87)
    )
}

/// The offsets of the x87 values in a result of class X87 or COMPLEX_X87:
/// `%st(0)`, then `%st(1)`. Each is the first ten bytes of a 16-byte value.
pub(crate) fn x87_offsets(shape: RecordShape) -> &'static [u64] {
    match shape.sysv {
        Some(SysvClasses::X87) => &[0],
        Some(SysvClasses::ComplexX87) => &[0, 16],
        _ => &[],
    }
}

pub(crate) fn pieces(shape: RecordShape) -> Result<Vec<Piece>, String> {
    if !shape.valid() {
        return Err("invalid SysV record shape".into());
    }
    let classes = match shape.sysv.ok_or("an x86-64 record requires a sysv mark")? {
        SysvClasses::Empty | SysvClasses::Memory | SysvClasses::X87 | SysvClasses::ComplexX87 => {
            return Ok(Vec::new())
        }
        // A 16-byte vector: one SSE register holds both eightbytes.
        SysvClasses::Two(SysvClass::Sse, SysvClass::SseUp) if shape.size == 16 => {
            return Ok(vec![Piece {
                offset: 0,
                size: 16,
                sse: true,
            }])
        }
        SysvClasses::One(a) => vec![a],
        SysvClasses::Two(a, b) => vec![a, b],
    };
    let parts: Vec<Piece> = classes
        .into_iter()
        .enumerate()
        .filter_map(|(index, class)| {
            let offset = index as u64 * 8;
            (class != SysvClass::NoClass).then_some(Piece {
                offset,
                size: (shape.size - offset).min(8),
                sse: class == SysvClass::Sse,
            })
        })
        .collect();
    // An SSE eightbyte holds a float or a double, two floats, or one to four
    // halves, and a half in a record is 2 bytes.
    if parts
        .iter()
        .any(|piece| piece.sse && !matches!(piece.size, 2 | 4 | 6 | 8))
    {
        return Err("an SSE eightbyte of a record holds two, four, six or eight bytes".into());
    }
    Ok(parts)
}

/// The general and the SSE registers that a record of these pieces needs.
fn registers(parts: &[Piece]) -> (usize, usize) {
    let sse = parts.iter().filter(|piece| piece.sse).count();
    (parts.len() - sse, sse)
}

fn classify(arguments: &[(EvoIRType, ParamMark)]) -> Result<Plan, String> {
    let facts = &super::abi::LINUX.facts;
    let limits = facts.argument_banks;
    // The cursor places what the allocator will place at the call and at the
    // entry, in the same order, so that the extent of the named arguments is
    // the allocator's.
    let mut cursor = ArgumentCursor::new(limits);
    let mut plan = Plan {
        arguments: Vec::new(),
        placements: Vec::new(),
        flattened: 0,
        named: (0, 0, 0),
    };
    let memory_result = arguments.iter().position(|(_, mark)|
        matches!(mark, ParamMark::Sret(shape) if shape.sysv == Some(SysvClasses::Memory)));
    let order = memory_result
        .into_iter()
        .chain((0..arguments.len()).filter(|i| Some(*i) != memory_result));
    for index in order {
        let (ty, mark) = &arguments[index];
        let start = plan.flattened;
        let kind = match *mark {
            ParamMark::Sret(shape) => {
                pieces(shape)?;
                if shape.sysv == Some(SysvClasses::Memory) {
                    let _ = cursor.place_checked(0, 1)?;
                    plan.flattened += 1;
                }
                ArgumentKind::Destination(shape)
            }
            ParamMark::ByVal(shape) => {
                let parts = pieces(shape)?;
                // All or nothing: a record that does not fit in the registers
                // left goes to the stack whole, and a later argument still
                // takes the registers that remain.
                let (general, vector) = registers(&parts);
                if passed_in_memory(shape)
                    || cursor.used(0) + general > limits[0].count()
                    || cursor.used(1) + vector > limits[1].count()
                {
                    let placement = ArgumentPlacement::Memory {
                        argument: start,
                        size: shape.size,
                        align: shape.align.max(8),
                    };
                    placement.place(&mut cursor, 1, facts.stack_slot_bytes)?;
                    plan.placements.push(placement);
                    plan.flattened += 1;
                    ArgumentKind::Memory(shape)
                } else {
                    for piece in &parts {
                        let _ = cursor.place_checked(usize::from(piece.sse), 1)?;
                    }
                    plan.flattened += parts.len();
                    ArgumentKind::Record(shape)
                }
            }
            ParamMark::None | ParamMark::SignExtend => {
                let pair = *ty == EvoIRType::Bits(128);
                let class = class_of(ty).map_err(|(_, detail)| detail)?;
                if class == RegClass::Vec128 && cursor.used(1) >= limits[1].count() {
                    // A 16-byte vector that finds no SSE register takes a
                    // stack slot aligned to 16.
                    let placement = ArgumentPlacement::Stack {
                        argument: start,
                        align: 16,
                    };
                    placement.place(&mut cursor, class.spill_words(), facts.stack_slot_bytes)?;
                    plan.placements.push(placement);
                } else if pair && cursor.used(0) + 2 > limits[0].count() {
                    let halves = [(start, 16), (start + 1, 8)]
                        .map(|(argument, align)| ArgumentPlacement::Stack { argument, align });
                    for half in halves {
                        half.place(&mut cursor, 1, facts.stack_slot_bytes)?;
                    }
                    plan.placements.extend(halves);
                } else if pair {
                    let _ = cursor.place_checked(0, 1)?;
                    let _ = cursor.place_checked(0, 1)?;
                } else if *ty == EvoIRType::F80 {
                    // An x87 value travels in memory, 16-byte aligned, and
                    // takes no register of either bank.
                    let placement = ArgumentPlacement::Stack {
                        argument: start,
                        align: 16,
                    };
                    placement.place(&mut cursor, class.spill_words(), facts.stack_slot_bytes)?;
                    plan.placements.push(placement);
                } else {
                    // A half travels in the low 16 bits of an SSE register.
                    let simd = class.is_simd() || *ty == EvoIRType::F16;
                    let _ = cursor.place_checked(usize::from(simd), class.spill_words())?;
                }
                plan.flattened += if pair { 2 } else { 1 };
                ArgumentKind::Scalar
            }
        };
        plan.arguments.push(Argument { index, kind });
    }
    plan.named = (
        cursor.used(0) as u8,
        cursor.used(1) as u8,
        cursor.stack_bytes(facts),
    );
    Ok(plan)
}

pub(crate) fn record_plan(arguments: &[(EvoIRType, ParamMark)]) -> RecordPlan {
    let (sysv, refused) = match classify(arguments) {
        Ok(plan) => (Some(plan), None),
        Err(error) => (None, Some(error)),
    };
    RecordPlan {
        items: Vec::new(),
        positions: sysv.as_ref().map_or(0, |p| p.flattened),
        indirect_result: false,
        anonymous: None,
        apple_stack_bytes: 0,
        apple_fill: (0, 0),
        refused,
        sysv,
    }
}
