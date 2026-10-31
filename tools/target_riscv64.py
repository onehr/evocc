"""The RISC-V64 expansion and encoding tables: their schema, checks and Rust output."""

from __future__ import annotations

from dataclasses import dataclass, field

from evocc_target_description import (
    TargetDescriptionError, identifier, insert, parse_envelope, quantity,
)

EXITS = {"b": "M1", "c": "M2", "d": "M3", "e": "M4", "outside": "Outside"}
ADMISSIONS = {"none": "Refused", "general": "General", "floating": "Floating"}
FLAG_EFFECTS = {"none": "None", "define": "Define", "use": "Use", "update": "Update"}
ROW_COLUMNS = ("exits", "admit", "scratch", "flags")
HEADER = ("march", "mabi", "emit")
# A copy cycle holds a live value in a cycle scratch register, and the software
# flags pass from a producer to its adjacent consumer in FLAGS_REGISTER. No
# expansion writes these as scratch.
PROTECTED_ROLES = ("SCRATCH", "SIMD_SCRATCH", "FLAGS_REGISTER")


@dataclass(frozen=True)
class ExpansionRow:
    family: str
    exits: tuple[str, ...]
    admit: str
    scratch: tuple[str, ...]
    flags: str


@dataclass
class ExpansionDescription:
    digest: str
    march: str = ""
    mabi: str = ""
    emit: tuple[str, ...] = ()
    instructions: list[ExpansionRow] = field(default_factory=list)
    terminators: list[ExpansionRow] = field(default_factory=list)


def parse_row(tokens: list[str], regfile) -> ExpansionRow:
    family, *columns = tokens
    values = {}
    for column, token in zip(ROW_COLUMNS, columns):
        key, equals, value = token.partition("=")
        if key != column or not equals or not value:
            raise TargetDescriptionError(f"expected expansion column {column}: {family}")
        values[column] = value
    exits = tuple(values["exits"].split(","))
    if len(set(exits)) != len(exits) or any(exit not in EXITS for exit in exits):
        raise TargetDescriptionError(f"unknown or repeated exit: {family}")
    if values["admit"] not in ADMISSIONS:
        raise TargetDescriptionError(f"unknown admission: {family}")
    if values["flags"] not in FLAG_EFFECTS:
        raise TargetDescriptionError(f"unknown flags effect: {family}")
    if "outside" in exits and (exits != ("outside",) or values["admit"] != "none"):
        raise TargetDescriptionError(f"an outside form has no other exit and is refused: {family}")
    scratch = () if values["scratch"] == "-" else tuple(values["scratch"].split(","))
    if len(set(scratch)) != len(scratch):
        raise TargetDescriptionError(f"repeated scratch role: {family}")
    protected = {regfile.roles[name].number for name in PROTECTED_ROLES}
    for role in scratch:
        if regfile.roles.get(role) is None:
            raise TargetDescriptionError(f"scratch names an unknown role: {role}")
        if regfile.roles[role].number in protected:
            raise TargetDescriptionError(f"scratch writes a copy-cycle or flags register: {family}")
    if values["admit"] == "none" and (scratch or values["flags"] != "none"):
        raise TargetDescriptionError(f"a refused form has no scratch or flags effect: {family}")
    return ExpansionRow(identifier(family), exits, values["admit"], scratch, values["flags"])


def parse_expansions(source: bytes, regfile, instructions, terminators,
                     target: str = "riscv64") -> ExpansionDescription:
    """Decode the table; `instructions` and `terminators` are the shared family order."""
    digest, lines = parse_envelope(source, "expansions.v1", target)
    if any(regfile.roles.get(name) is None for name in PROTECTED_ROLES):
        raise TargetDescriptionError("the register description lacks a protected role")
    description = ExpansionDescription(digest)
    header: dict[str, str] = {}
    for line in lines:
        kind, *tokens = line.split(" ")
        if kind in HEADER and len(tokens) == 1:
            insert(header, kind, tokens[0], "expansion header fact")
        elif kind in ("inst", "term") and len(tokens) == 1 + len(ROW_COLUMNS):
            rows = description.instructions if kind == "inst" else description.terminators
            rows.append(parse_row(tokens, regfile))
        else:
            raise TargetDescriptionError(f"unknown expansion fact or wrong arity: {line}")
    if set(header) != set(HEADER):
        raise TargetDescriptionError("missing expansion header fact")
    description.march, description.mabi = identifier(header["march"]), identifier(header["mabi"])
    description.emit = tuple(header["emit"].split(","))
    if len(set(description.emit)) != len(description.emit) or not all(
            extension.isalnum() and extension.islower() for extension in description.emit):
        raise TargetDescriptionError("invalid emitted extension list")
    for rows, families in ((description.instructions, instructions), (description.terminators, terminators)):
        names = [row.family for row in rows]
        if sorted(names) != sorted(families):
            raise TargetDescriptionError("missing, repeated or unknown expansion family")
        if names != list(families):
            raise TargetDescriptionError("noncanonical expansion family order")
    return description


EXPANSION_TYPES = """
/// The milestone of the RISC-V design that implements a form: M1 to M4 are
/// its exits R07b to R07e.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exit {
    M1,
    M2,
    M3,
    M4,
    /// Outside R07.
    Outside,
}

/// Whether the backend expands a form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Admission {
    /// Refused by name before emission.
    Refused,
    /// Expanded when every register operand is in a general class.
    General,
    /// Expanded when every register operand is in a general class or in a
    /// scalar floating-point class.
    Floating,
}

/// What an expansion does to the software flags register.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlagsEffect {
    None,
    Define,
    Use,
    Update,
}

/// One row of `targets/riscv64/expansions`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Expansion {
    pub family: &'static str,
    pub exits: &'static [Exit],
    pub admission: Admission,
    /// Reserved registers the expansion writes besides its destinations.
    pub scratch: &'static [u8],
    pub flags: FlagsEffect,
}
"""


def render_expansions(description: ExpansionDescription, regfile, pattern) -> str:
    """`pattern(family, fields, enum)` spells the match pattern of one family."""
    numbers = {name: role.number for name, role in regfile.roles.items() if role is not None}
    extensions = ", ".join(f'"{extension}"' for extension in description.emit)
    out = [
        "// Generated by tools/generate-target.py from targets/riscv64/expansions. Do not edit.\n",
        f'pub const DIGEST: &str = "{description.digest}";\n\n',
        "use crate::{MInst, MTerm};\n\n",
        f'pub const MARCH: &str = "{description.march}";\n',
        f'pub const MABI: &str = "{description.mabi}";\n',
        f"pub const EMITTED_EXTENSIONS: &[&str] = &[{extensions}];\n",
        EXPANSION_TYPES,
    ]
    tables = (("INST_EXPANSIONS", "inst_expansion", "MInst", description.instructions),
              ("TERM_EXPANSIONS", "term_expansion", "MTerm", description.terminators))
    for table, _, _, rows in tables:
        out.append(f"\n#[rustfmt::skip]\npub const {table}: &[Expansion] = &[\n")
        for row in rows:
            exits = ", ".join("Exit::" + EXITS[exit] for exit in row.exits)
            scratch = ", ".join(str(numbers[role]) for role in row.scratch)
            out.append(
                f'    Expansion {{ family: "{row.family}", exits: &[{exits}], '
                f"admission: Admission::{ADMISSIONS[row.admit]}, scratch: &[{scratch}], "
                f"flags: FlagsEffect::{FLAG_EFFECTS[row.flags]} }},\n")
        out.append("];\n")
    for table, function, enum, rows in tables:
        out.append(f"\n#[rustfmt::skip]\npub fn {function}(form: &{enum}) -> &'static Expansion {{\n"
                   "    match form {\n")
        for index, row in enumerate(rows):
            out.append(f"        {pattern(row.family, set(), enum)} => &{table}[{index}],\n")
        out.append("    }\n}\n")
    return "".join(out)


ENCODING_FIELDS = {
    "immediate": "signed", "upper": "unsigned", "branch": "signed", "jump": "signed",
    "shift_x": "unsigned", "shift_w": "unsigned",
}


@dataclass
class EncodingDescription:
    digest: str
    fields: dict[str, int] = field(default_factory=dict)
    shifts: dict[str, int] = field(default_factory=dict)
    scales: dict[str, int] = field(default_factory=dict)
    instruction: dict[str, int] = field(default_factory=dict)


def parse_encodings(source: bytes, target: str = "riscv64") -> EncodingDescription:
    digest, lines = parse_envelope(source, "encodings.v1", target)
    result = EncodingDescription(digest)
    for line in lines:
        kind, *args = line.split(" ")
        if kind == "field" and len(args) == 3:
            name, sign, bits = args
            if ENCODING_FIELDS.get(name) != sign or not 1 <= quantity(bits) <= 32:
                raise TargetDescriptionError(f"invalid encoding field kind or width: {line}")
            insert(result.fields, name, quantity(bits), "encoding field")
        elif kind in ("shift", "scale", "instruction") and len(args) == 2:
            mapping = {"shift": result.shifts, "scale": result.scales, "instruction": result.instruction}[kind]
            insert(mapping, args[0], quantity(args[1]), kind)
        else:
            raise TargetDescriptionError(f"unknown encoding row or wrong arity: {line}")
    for mapping, required in ((result.fields, set(ENCODING_FIELDS)), (result.shifts, {"upper"}),
                              (result.scales, {"branch", "jump"}), (result.instruction, {"bytes"})):
        if set(mapping) != required:
            raise TargetDescriptionError("missing or unknown encoding fact")
    if any(value == 0 or value > 16 or value & (value - 1)
           for value in (*result.scales.values(), *result.instruction.values())):
        raise TargetDescriptionError("encoding scales must be bounded powers of two")
    # RV64 shifts count to XLEN and W shifts to 32; an upper part leaves the
    # low bits that one signed immediate adds.
    if (1 << result.fields["shift_x"], 1 << result.fields["shift_w"]) != (64, 32):
        raise TargetDescriptionError("shift amount fields do not match RV64")
    if result.shifts["upper"] != result.fields["immediate"]:
        raise TargetDescriptionError("the upper shift must equal the immediate width")
    return result


ENCODING_FUNCTIONS = """
/// An I-type or S-type immediate: `addi`, `andi`, `slti` or an access offset.
pub const fn immediate(value: i64) -> bool {
    value >= IMMEDIATE_MIN && value <= IMMEDIATE_MAX
}

/// A shift amount that the immediate shift of `width` encodes.
pub const fn shift_amount(amount: u64, width: Width) -> bool {
    let maximum = match width {
        Width::W => SHIFT_W_MAX,
        Width::X => SHIFT_X_MAX,
    };
    amount <= maximum
}

const fn relative_offset(offset: i64, scale: i64, minimum: i64, maximum: i64) -> bool {
    offset % scale == 0 && offset / scale >= minimum && offset / scale <= maximum
}

/// A conditional-branch displacement in bytes.
pub const fn branch_offset(offset: i64) -> bool {
    relative_offset(offset, BRANCH_SCALE, BRANCH_MIN, BRANCH_MAX)
}

/// A `jal` displacement in bytes.
pub const fn jump_offset(offset: i64) -> bool {
    relative_offset(offset, JUMP_SCALE, JUMP_MIN, JUMP_MAX)
}

/// The spelled upper immediate of `lui` or `auipc` and the signed low part
/// that a following immediate adds. The machine sign-extends the upper part
/// from bit 31, so a split exists from `-2^31 - 2^11` to `2^31 - 2^11 - 1`.
pub const fn split_upper(value: i64) -> Option<(u64, i64)> {
    let half = (UPPER_MAX as i64 + 1) / 2;
    let Some(rounded) = value.checked_add(1 << (UPPER_SHIFT - 1)) else {
        return None;
    };
    let upper = rounded >> UPPER_SHIFT;
    if upper < -half || upper >= half {
        return None;
    }
    Some(((upper as u64) & UPPER_MAX, value - (upper << UPPER_SHIFT)))
}
"""


def render_encodings(description: EncodingDescription) -> str:
    out = [
        "// Generated by tools/generate-target.py from targets/riscv64/encodings. Do not edit.\n",
        f'pub const DIGEST: &str = "{description.digest}";\n\n',
        "use crate::Width;\n\n",
    ]
    for name, bits in description.fields.items():
        if ENCODING_FIELDS[name] == "unsigned":
            out.append(f"pub const {name.upper()}_MAX: u64 = {(1 << bits) - 1};\n")
        else:
            out.append(f"pub const {name.upper()}_MIN: i64 = {-(1 << (bits - 1))};\n")
            out.append(f"pub const {name.upper()}_MAX: i64 = {(1 << (bits - 1)) - 1};\n")
    for name, amount in description.shifts.items():
        out.append(f"pub const {name.upper()}_SHIFT: u32 = {amount};\n")
    for name, amount in description.scales.items():
        out.append(f"pub const {name.upper()}_SCALE: i64 = {amount};\n")
    out.append(f"pub const INSTRUCTION_SIZE: usize = {description.instruction['bytes']};\n")
    out.append(ENCODING_FUNCTIONS)
    return "".join(out)


def target_outputs(directory, machine, regfile, path, instructions, terminators, pattern) -> dict:
    """The generated modules of the expansion and encoding tables, by output path."""
    outputs = {}
    source = path("expansions_input", directory / "expansions")
    if source.is_file():
        decoded = parse_expansions(source.read_bytes(), regfile, instructions, terminators)
        outputs[path("expansions_output", machine / "expansions.rs")] = (
            render_expansions(decoded, regfile, pattern).encode())
    source = path("encodings_input", directory / "encodings")
    if source.is_file():
        outputs[path("encodings_output", machine / "encodings.rs")] = (
            render_encodings(parse_encodings(source.read_bytes())).encode())
    return outputs
