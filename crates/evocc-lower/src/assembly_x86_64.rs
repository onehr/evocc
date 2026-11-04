//! Inline assembly on x86-64 (EvoIR Section 3.11). The constraint letters of
//! GCC become the vocabulary of the section, and each register reference of
//! the template names the width of its operand, because EvoMIR keeps only
//! the class `gpr32` or `gpr64` of a register.

use evocc_evoir::{AssemblyInput, AssemblyOutput, EvoIRType};

/// The registers that the letters `a b c d S D` name.
fn fixed(letter: char) -> Option<&'static str> {
    Some(match letter {
        'a' => "rax",
        'b' => "rbx",
        'c' => "rcx",
        'd' => "rdx",
        'S' => "rsi",
        'D' => "rdi",
        _ => return None,
    })
}

fn outside(what: &str) -> String {
    format!("x86-64 inline assembly {what} is outside the subset")
}

/// One constraint string, read: the marker and the alternatives it offers.
#[derive(Default)]
struct Parsed {
    marker: &'static str,
    register: bool,
    memory: bool,
    simd: bool,
    fixed: Option<&'static str>,
    immediate: Option<char>,
    tie: Option<char>,
}

fn parse(constraint: &str, output: bool) -> Result<Parsed, String> {
    let mut rest = constraint;
    let mut parsed = Parsed::default();
    if rest.starts_with("=@") || rest.starts_with("+@") {
        return Err(format!(
            "x86-64 inline assembly does not admit a flag output ('{constraint}')"
        ));
    }
    let mut early = false;
    let mut direction = "";
    if let Some(tail) = rest.strip_prefix('=') {
        direction = "=";
        rest = tail;
    } else if let Some(tail) = rest.strip_prefix('+') {
        direction = "+";
        rest = tail;
    }
    if let Some(tail) = rest.strip_prefix('&') {
        early = true;
        rest = tail;
    }
    if output != !direction.is_empty() || (early && direction.is_empty()) {
        return Err(outside(&format!("constraint '{constraint}'")));
    }
    parsed.marker = match (direction, early) {
        ("=", false) => "=",
        ("=", true) => "=&",
        ("+", false) => "+",
        ("+", true) => "+&",
        _ => "",
    };
    if rest.is_empty() {
        return Err(outside(&format!("constraint '{constraint}'")));
    }
    for letter in rest.chars() {
        match letter {
            'r' | 'q' => parsed.register = true,
            'g' => {
                parsed.register = true;
                parsed.memory = true;
                parsed.immediate.get_or_insert('n');
            }
            'm' => parsed.memory = true,
            'x' => parsed.simd = true,
            'i' => parsed.immediate = Some('i'),
            'n' => {
                parsed.immediate.get_or_insert('n');
            }
            '0'..='9' => parsed.tie = Some(letter),
            't' | 'u' | 'f' => {
                return Err(format!(
                    "x86-64 inline assembly does not admit the x87 constraint '{letter}'"
                ))
            }
            letter if fixed(letter).is_some() => {
                if parsed.fixed.is_some_and(|old| Some(old) != fixed(letter)) {
                    return Err(outside(&format!("constraint '{constraint}'")));
                }
                parsed.fixed = fixed(letter);
            }
            letter => return Err(outside(&format!("constraint '{letter}'"))),
        }
    }
    let kinds = [
        parsed.fixed.is_some(),
        parsed.simd,
        parsed.tie.is_some(),
        parsed.register || parsed.memory || parsed.immediate.is_some(),
    ];
    if kinds.iter().filter(|kind| **kind).count() != 1 || (rest.len() > 1 && parsed.tie.is_some()) {
        return Err(outside(&format!("constraint '{constraint}'")));
    }
    Ok(parsed)
}

/// The EvoIR constraint of an output. A register is preferred to memory, as
/// for the alternatives `rm` and `g` of AArch64.
pub(super) fn output(constraint: &str) -> Result<String, String> {
    let parsed = parse(constraint, true)?;
    if parsed.tie.is_some() || parsed.immediate.is_some() && !parsed.register && !parsed.memory {
        return Err(outside(&format!("constraint '{constraint}'")));
    }
    Ok(if let Some(register) = parsed.fixed {
        format!("{}r@{register}", parsed.marker)
    } else if parsed.simd {
        format!("{}w", parsed.marker)
    } else if parsed.register {
        format!("{}r", parsed.marker)
    } else if parsed.marker.contains('&') {
        return Err(outside(&format!("constraint '{constraint}'")));
    } else {
        format!("{}Q", parsed.marker)
    })
}

/// What an input becomes.
pub(super) enum Input {
    /// A digit: the operand shares the location of that output.
    Tie,
    /// A constant: the letter `i` or `n`.
    Immediate(char),
    /// A register or memory constraint of the section.
    Constraint(String),
}

/// Whether the input may be a constant, which lowering must test first.
pub(super) fn takes_immediate(constraint: &str) -> Result<Option<char>, String> {
    Ok(parse(constraint, false)?.immediate)
}

/// The constraint of an input. A constant takes the immediate form when the
/// string allows one, then a register, then memory.
pub(super) fn input(constraint: &str, constant: bool) -> Result<Input, String> {
    let parsed = parse(constraint, false)?;
    if parsed.tie.is_some() {
        return Ok(Input::Tie);
    }
    if let (true, Some(letter)) = (constant, parsed.immediate) {
        return Ok(Input::Immediate(letter));
    }
    Ok(Input::Constraint(if let Some(register) = parsed.fixed {
        format!("r@{register}")
    } else if parsed.simd {
        "w".to_owned()
    } else if parsed.register {
        "r".to_owned()
    } else if parsed.memory {
        "Q".to_owned()
    } else {
        return Err(format!(
            "x86-64 inline assembly constraint '{constraint}' needs a constant"
        ));
    }))
}

#[derive(Clone, Copy, PartialEq)]
enum Class {
    General,
    Other,
}

/// The name, the class and the width of one operand of the template.
struct Reference<'a> {
    name: &'a str,
    class: Class,
    bits: u64,
}

fn bits_of(ty: &EvoIRType) -> u64 {
    match ty {
        EvoIRType::Bits(bits) => u64::from(*bits),
        _ => 64,
    }
}

/// Write the width of every general-register reference: a reference with no
/// width modifier takes the width of its operand, and `b h w k q` become the
/// letters `B H W K Q` of Section 3.11. Another modifier but `c` is outside
/// the subset.
pub(super) fn template(
    source: &str,
    outputs: &[AssemblyOutput],
    inputs: &[AssemblyInput],
) -> Result<String, String> {
    let kind = |constraint: &str, earlier: &[Reference<'_>]| -> Class {
        let base = constraint.trim_start_matches(['=', '+', '&']);
        let base = base.split('@').next().unwrap_or(base);
        match base.as_bytes().first() {
            Some(b'r') => Class::General,
            Some(digit) if digit.is_ascii_digit() => earlier
                .get(usize::from(digit - b'0'))
                .map_or(Class::Other, |output| output.class),
            _ => Class::Other,
        }
    };
    let mut operands: Vec<Reference<'_>> = Vec::new();
    for output in outputs {
        let class = kind(&output.constraint, &operands);
        operands.push(Reference {
            name: &output.name,
            class,
            bits: bits_of(&output.ty),
        });
    }
    let outputs_only = operands.len();
    for input in inputs {
        let class = kind(&input.constraint, &operands[..outputs_only]);
        operands.push(Reference {
            name: &input.name,
            class,
            bits: bits_of(&input.value.ty),
        });
    }
    let characters: Vec<char> = source.chars().collect();
    let mut text = String::with_capacity(source.len() + 8);
    let mut at = 0;
    while at < characters.len() {
        if characters[at] != '%' {
            text.push(characters[at]);
            at += 1;
            continue;
        }
        if characters.get(at + 1) == Some(&'%') {
            text.push_str("%%");
            at += 2;
            continue;
        }
        // The label of an `asm goto` is no operand: lowering has written it as
        // `%l[name]`, and EvoMIR numbers it.
        if characters.get(at + 1) == Some(&'l') && characters.get(at + 2) == Some(&'[') {
            if let Some(close) = characters[at..].iter().position(|letter| *letter == ']') {
                text.extend(&characters[at..=at + close]);
                at += close + 1;
                continue;
            }
        }
        let modifier = characters
            .get(at + 1)
            .copied()
            .filter(|letter| letter.is_ascii_alphabetic())
            .filter(|_| {
                characters
                    .get(at + 2)
                    .is_some_and(|next| next.is_ascii_digit() || *next == '[')
            });
        let start = at + 1 + usize::from(modifier.is_some());
        let (operand, end) = match characters.get(start) {
            Some(digit) if digit.is_ascii_digit() => {
                (operands.get(*digit as usize - '0' as usize), start + 1)
            }
            Some('[') => {
                let close = characters[start..]
                    .iter()
                    .position(|letter| *letter == ']')
                    .map(|offset| start + offset);
                let Some(close) = close else {
                    text.push('%');
                    at += 1;
                    continue;
                };
                let name: String = characters[start + 1..close].iter().collect();
                (
                    operands
                        .iter()
                        .find(|operand| !name.is_empty() && operand.name == name),
                    close + 1,
                )
            }
            _ => {
                text.push('%');
                at += 1;
                continue;
            }
        };
        let reference: String = characters[start..end].iter().collect();
        let view = match modifier {
            None | Some('c') => None,
            Some(letter @ ('b' | 'h' | 'w' | 'k' | 'q')) => Some(letter.to_ascii_uppercase()),
            Some(letter) => return Err(outside(&format!("modifier '{letter}'"))),
        };
        text.push('%');
        match (operand, view, modifier) {
            (Some(operand), view, None) if operand.class == Class::General => {
                text.push(view.unwrap_or(match operand.bits {
                    0..=8 => 'B',
                    9..=16 => 'W',
                    17..=32 => 'K',
                    _ => 'Q',
                }));
            }
            (Some(operand), Some(view), _) if operand.class == Class::General => text.push(view),
            (_, _, Some('c')) => text.push('c'),
            _ => {}
        }
        text.push_str(&reference);
        at = end;
    }
    Ok(text)
}

/// An `x` operand is a scalar `float` or `double`, or a vector of 8 or 16
/// bytes.
pub(super) fn check_types(
    outputs: &[AssemblyOutput],
    inputs: &[AssemblyInput],
) -> Result<(), String> {
    let operands = outputs
        .iter()
        .map(|output| (&output.constraint, &output.ty))
        .chain(
            inputs
                .iter()
                .map(|input| (&input.constraint, &input.value.ty)),
        );
    for (constraint, ty) in operands {
        let base = constraint.trim_start_matches(['=', '+', '&']);
        if base != "w" {
            continue;
        }
        match ty {
            EvoIRType::F32 | EvoIRType::F64 => {}
            EvoIRType::Vec(..)
                if evocc_evoir::vector_shape(ty).is_some_and(|(lanes, bits)| {
                    matches!(u32::from(lanes) * u32::from(bits), 64 | 128)
                }) => {}
            _ => {
                return Err(
                    "x86-64 constraint 'x' takes a float, a double or a vector of 8 or 16 bytes"
                        .to_owned(),
                )
            }
        }
    }
    Ok(())
}
