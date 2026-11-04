//! The template of an `asm` with its operands (design Section 3.11). The
//! lowering from C has written the width of every general-register reference
//! as `B H W K Q` (EvoIR Section 3.11), so a register prints at the width of
//! its operand; `c` prints an immediate without the `$`.

use super::{physical, regfile, Emitter};
use crate::{AsmBody, AsmConstraint, AsmOperand, AsmValue, VReg};

/// The registers that have a high byte: `ah`, `ch`, `dh` and `bh`.
const HIGH_BYTE: [&str; 4] = ["ah", "ch", "dh", "bh"];

impl Emitter<'_> {
    /// An `asm`: its template with every reference replaced, one instruction
    /// to a line. `%%` is one percent. Text that is no reference stays, so a
    /// template with no operand keeps its register names. `%l[N]` is the label
    /// of the Nth successor of an `asm goto`, in declaration order.
    pub(super) fn assembly(
        &mut self,
        body: &AsmBody,
        labels: &[(u32, Vec<VReg>)],
    ) -> Result<(), String> {
        let operands = body.numbered();
        let template: Vec<char> = body.template.chars().collect();
        let mut text = String::new();
        let mut at = 0;
        while at < template.len() {
            if template[at] != '%' {
                text.push(template[at]);
                at += 1;
                continue;
            }
            if template.get(at + 1) == Some(&'%') {
                text.push('%');
                at += 2;
                continue;
            }
            if template.get(at + 1) == Some(&'l') && template.get(at + 2) == Some(&'[') {
                let close = template[at + 3..]
                    .iter()
                    .position(|candidate| *candidate == ']')
                    .map(|offset| at + 3 + offset)
                    .ok_or("an asm template has an unterminated label reference")?;
                let position: String = template[at + 3..close].iter().collect();
                let (block, _) = position
                    .parse::<usize>()
                    .ok()
                    .and_then(|position| labels.get(position))
                    .ok_or("an asm template names a label that is absent")?;
                text.push_str(&self.label(*block));
                at = close + 1;
                continue;
            }
            let letter = template
                .get(at + 1)
                .copied()
                .filter(|letter| letter.is_ascii_alphabetic())
                .filter(|_| {
                    template
                        .get(at + 2)
                        .is_some_and(|next| next.is_ascii_digit() || *next == '[')
                });
            if let Some(letter) = letter.filter(|letter| !"BHWKQc".contains(*letter)) {
                return Err(format!(
                    "x86-64 inline assembly modifier '{letter}' is outside the subset"
                ));
            }
            let start = at + 1 + usize::from(letter.is_some());
            let (operand, end) = match template.get(start) {
                Some(digit) if digit.is_ascii_digit() => {
                    let number = *digit as usize - '0' as usize;
                    (operands.get(number).copied(), start + 1)
                }
                Some('[') => {
                    let close = template[start..]
                        .iter()
                        .position(|candidate| *candidate == ']')
                        .map(|offset| start + offset)
                        .ok_or("an asm template has an unterminated operand name")?;
                    let name: String = template[start + 1..close].iter().collect();
                    let found = operands
                        .iter()
                        .copied()
                        .find(|operand| operand.name.as_deref() == Some(name.as_str()));
                    (found, close + 1)
                }
                _ => {
                    text.push('%');
                    at += 1;
                    continue;
                }
            };
            let operand = operand.ok_or("an asm template names an operand that is absent")?;
            text.push_str(&self.operand(operand, letter)?);
            at = end;
        }
        for line in text.lines() {
            let line = line.trim();
            if !line.is_empty() {
                self.line(line);
            }
        }
        Ok(())
    }

    fn operand(&self, operand: &AsmOperand, letter: Option<char>) -> Result<String, String> {
        let bare = letter == Some('c');
        match &operand.value {
            AsmValue::Imm(value) if bare => Ok(value.to_string()),
            AsmValue::Imm(value) => Ok(format!("${value}")),
            AsmValue::Symbol { name, addend } => {
                if name.contains("^b") {
                    return Err("x86-64 inline assembly does not admit a block address".into());
                }
                let symbol = if *addend == 0 {
                    name.clone()
                } else {
                    format!("{name}{addend:+}")
                };
                Ok(if bare { symbol } else { format!("${symbol}") })
            }
            AsmValue::Zero(_) => Err("x86-64 has no zero register".into()),
            AsmValue::Reg(reg) => {
                let number = self.allocated.assignment[&reg.id];
                if matches!(operand.constraint, AsmConstraint::Memory { .. }) {
                    return Ok(format!("({})", physical(number, 64)));
                }
                if reg.class.is_simd() {
                    return Ok(format!("%{}", regfile::SIMD128_VIEW.spell(number)));
                }
                match letter {
                    Some('B') => Ok(physical(number, 8)),
                    Some('W') => Ok(physical(number, 16)),
                    Some('K') => Ok(physical(number, 32)),
                    Some('Q') => Ok(physical(number, 64)),
                    Some('H') => HIGH_BYTE
                        .get(usize::from(number))
                        .map(|name| format!("%{name}"))
                        .ok_or_else(|| {
                            "x86-64 inline assembly %h needs the register a, b, c or d".to_owned()
                        }),
                    // A template that EvoIR text wrote without a width: the
                    // class of the register decides.
                    _ => Ok(physical(
                        number,
                        if reg.class == crate::RegClass::Gpr64 {
                            64
                        } else {
                            32
                        },
                    )),
                }
            }
        }
    }
}
