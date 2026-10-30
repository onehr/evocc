//! Constants in a general register (`docs/design/riscv64-linux.md`, Section
//! 4.8, `MovImm`): deterministic `lui`/`addiw` and `slli`/`addi` chunks with
//! the sign-carry correction, never the assembler's `li`, whose expansion each
//! assembler chooses for itself.

use super::emit::Body;

/// Whether `value` is a 12-bit signed immediate.
#[must_use]
pub(super) const fn fits_i12(value: i64) -> bool {
    -2048 <= value && value <= 2047
}

/// The low 12 bits of `value`, sign-extended.
const fn low12(value: i64) -> i64 {
    (value << 52) >> 52
}

/// Write the 64-bit `value` into `rd`. Only `rd` is written.
pub(super) fn materialize(body: &mut Body, rd: &str, value: u64) {
    chunk(body, rd, value as i64);
}

fn chunk(body: &mut Body, rd: &str, value: i64) {
    let low = low12(value);
    if i32::try_from(value).is_ok() {
        // `lui` writes the sign extension of bits 31 to 12, and `addiw` adds
        // the signed low part modulo 2^32, so the carry of a negative low part
        // is taken from the upper part first.
        let high = ((value - low) >> 12) & 0xf_ffff;
        match (high, low) {
            (0, low) => body.op(format_args!("addi {rd}, zero, {low}")),
            (high, 0) => body.op(format_args!("lui {rd}, {high}")),
            (high, low) => {
                body.op(format_args!("lui {rd}, {high}"));
                body.op(format_args!("addiw {rd}, {rd}, {low}"));
            }
        }
        return;
    }
    // Arithmetic modulo 2^64: the upper part may wrap, and the shift and add
    // below wrap back to `value`.
    chunk(body, rd, value.wrapping_sub(low) >> 12);
    body.op(format_args!("slli {rd}, {rd}, 12"));
    if low != 0 {
        body.op(format_args!("addi {rd}, {rd}, {low}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Evaluate the chunks as RV64 does.
    fn evaluate(text: &str) -> u64 {
        let mut value = 0_u64;
        for line in text.lines() {
            let words: Vec<&str> = line
                .split([' ', ','])
                .filter(|word| !word.is_empty())
                .collect();
            let immediate: i64 = words.last().unwrap().parse().unwrap();
            value = match words[0] {
                "addi" if words[2] == "zero" => immediate as u64,
                "addi" => value.wrapping_add(immediate as u64),
                "lui" => i64::from(((immediate as u32) << 12) as i32) as u64,
                "addiw" => i64::from((value as u32).wrapping_add(immediate as u32) as i32) as u64,
                "slli" => value << immediate,
                other => panic!("unexpected {other}"),
            };
        }
        value
    }

    #[test]
    fn every_boundary_constant_is_exact() {
        let mut values = vec![0, 1, u64::MAX, 1 << 63, (1 << 63) - 1];
        for bit in 0..64 {
            let power = 1_u64 << bit;
            values.extend([power, power - 1, power.wrapping_neg(), !power]);
        }
        for base in [
            0x7ff_u64,
            0x800,
            0xfff,
            0x1000,
            0x7fff_f7ff,
            0x7fff_f800,
            0x8000_0000,
        ] {
            values.extend([base, base.wrapping_neg(), base << 32, (base << 32) | 0x800]);
        }
        values.extend([
            0x5555_5555_5555_5555,
            0xaaaa_aaaa_aaaa_aaaa,
            0x0123_4567_89ab_cdef,
        ]);
        for value in values {
            let mut body = Body::new("f");
            materialize(&mut body, "a0", value);
            assert_eq!(evaluate(&body.text), value, "{value:#x}:\n{}", body.text);
            assert!(body.instructions <= 8, "{value:#x}: {}", body.instructions);
        }
    }
}
