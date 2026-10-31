use crate::generic::abi::ArgumentPlacement;
use crate::lower::{class_of, EvoIRType, ParamMark, RecordPlan, RecordShape};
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
}

pub(crate) fn pieces(shape: RecordShape) -> Result<Vec<(u64, u64)>, String> {
    if !shape.valid() {
        return Err("invalid SysV record shape".into());
    }
    let classes = match shape.sysv.ok_or("an x86-64 record requires a sysv mark")? {
        SysvClasses::Empty | SysvClasses::Memory => return Ok(Vec::new()),
        SysvClasses::One(a) => vec![a],
        SysvClasses::Two(a, b) => vec![a, b],
    };
    if classes.contains(&SysvClass::Sse) {
        return Err("x86-64 SSE record transport is not available".into());
    }
    Ok(classes
        .into_iter()
        .enumerate()
        .filter_map(|(index, class)| {
            let offset = index as u64 * 8;
            (class != SysvClass::NoClass).then_some((offset, (shape.size - offset).min(8)))
        })
        .collect())
}

fn classify(arguments: &[(EvoIRType, ParamMark)]) -> Result<Plan, String> {
    let limits = super::abi::LINUX.facts.argument_banks;
    let mut used = [0; 2];
    let mut plan = Plan {
        arguments: Vec::new(),
        placements: Vec::new(),
        flattened: 0,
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
                    used[0] += 1;
                    plan.flattened += 1;
                }
                ArgumentKind::Destination(shape)
            }
            ParamMark::ByVal(shape) => {
                let parts = pieces(shape)?;
                if shape.sysv == Some(SysvClasses::Memory)
                    || used[0] + parts.len() > limits[0].count()
                {
                    plan.placements.push(ArgumentPlacement::Memory {
                        argument: start,
                        size: shape.size,
                        align: shape.align.max(8),
                    });
                    plan.flattened += 1;
                    ArgumentKind::Memory(shape)
                } else {
                    used[0] += parts.len();
                    plan.flattened += parts.len();
                    ArgumentKind::Record(shape)
                }
            }
            ParamMark::None | ParamMark::SignExtend => {
                let pair = *ty == EvoIRType::Bits(128);
                let count = if pair { 2 } else { 1 };
                let bank = if pair {
                    0
                } else {
                    usize::from(class_of(ty).map_err(|(_, detail)| detail)?.is_simd())
                };
                if pair && used[bank] + count > limits[bank].count() {
                    plan.placements.extend([
                        ArgumentPlacement::Stack {
                            argument: start,
                            align: 16,
                        },
                        ArgumentPlacement::Stack {
                            argument: start + 1,
                            align: 8,
                        },
                    ]);
                } else {
                    used[bank] = (used[bank] + count).min(limits[bank].count());
                }
                plan.flattened += count;
                ArgumentKind::Scalar
            }
        };
        plan.arguments.push(Argument { index, kind });
    }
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
