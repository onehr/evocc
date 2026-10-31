use crate::{CarryOp, Cond, FlagOp, MInst, VReg};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    Subtract,
    Add,
    Logical,
}

impl Family {
    pub fn condition(self, cond: Cond) -> Result<&'static str, String> {
        Ok(match cond {
            Cond::Eq => "e",
            Cond::Ne => "ne",
            Cond::Lt => "l",
            Cond::Le => "le",
            Cond::Gt => "g",
            Cond::Ge => "ge",
            Cond::Vs => "o",
            Cond::Vc => "no",
            Cond::Lo | Cond::Cc => {
                if self == Self::Subtract {
                    "b"
                } else {
                    "ae"
                }
            }
            Cond::Hs | Cond::Cs => {
                if self == Self::Subtract {
                    "ae"
                } else {
                    "b"
                }
            }
            Cond::Hi if self == Self::Subtract => "a",
            Cond::Ls if self == Self::Subtract => "be",
            _ => {
                return Err(format!(
                    "x86-64 condition {} after {self:?} is unsupported",
                    cond.mnemonic()
                ))
            }
        })
    }

    #[must_use]
    pub fn invert_carry(self, op: CarryOp) -> bool {
        (op == CarryOp::Adc) == (self == Self::Subtract)
    }

    #[must_use]
    pub fn producer(inst: &MInst) -> Option<(VReg, Self)> {
        match inst {
            MInst::Cmp { dst, .. }
            | MInst::CmpImm { dst, .. }
            | MInst::SubCarryFlags { dst, .. } => Some((*dst, Self::Subtract)),
            MInst::AddCarryFlags { dst, .. } => Some((*dst, Self::Add)),
            MInst::FlagBinary { op, flags, .. } => Some((
                *flags,
                match op {
                    FlagOp::Adds => Self::Add,
                    FlagOp::Subs => Self::Subtract,
                },
            )),
            MInst::TstImm { dst, .. } => Some((*dst, Self::Logical)),
            _ => None,
        }
    }
}
