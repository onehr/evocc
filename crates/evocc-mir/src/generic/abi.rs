//! Shared argument placement over an operating-system ABI description.
//!
//! The target still classifies each source value into register-sized pieces;
//! this module only places those pieces. Every register bank has its own
//! argument counter and all banks share one stack cursor counted in slots.

use super::register::RegisterList;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArgumentPlacement {
    Stack {
        argument: usize,
        align: u32,
    },
    Memory {
        argument: usize,
        size: u64,
        align: u32,
    },
}

impl ArgumentPlacement {
    #[must_use]
    pub const fn argument(self) -> usize {
        match self {
            Self::Stack { argument, .. } | Self::Memory { argument, .. } => argument,
        }
    }

    #[must_use]
    pub const fn alignment(self) -> u32 {
        match self {
            Self::Stack { align, .. } | Self::Memory { align, .. } => align,
        }
    }

    fn validate(self) -> Result<(), String> {
        if !self.alignment().is_power_of_two() {
            return Err("argument alignment must be a nonzero power of two".into());
        }
        if matches!(self, Self::Memory { size: 0, .. }) {
            return Err("a memory argument must have nonzero size".into());
        }
        Ok(())
    }

    pub fn validate_list(items: &[Self], arguments: usize) -> Result<(), String> {
        let mut previous = None;
        for item in items {
            item.validate()?;
            let index = item.argument();
            if index >= arguments || previous.is_some_and(|previous| previous >= index) {
                return Err("argument placements must name ordered distinct arguments".into());
            }
            previous = Some(index);
        }
        Ok(())
    }

    pub fn place(
        self,
        cursor: &mut ArgumentCursor<'_>,
        words: u32,
        slot_bytes: u64,
    ) -> Result<u32, String> {
        self.validate()?;
        if !slot_bytes.is_power_of_two() {
            return Err("ABI stack slots must have power-of-two size".into());
        }
        let words = match self {
            Self::Stack { .. } => words,
            Self::Memory { size, .. } => u32::try_from(size.div_ceil(slot_bytes))
                .map_err(|_| "memory argument exceeds the stack slot range")?,
        };
        let alignment = u32::try_from(u64::from(self.alignment()).div_ceil(slot_bytes))
            .map_err(|_| "argument alignment exceeds the stack slot range")?;
        cursor.stack(words, alignment)
    }
}

fn decimal<T: std::str::FromStr>(text: &str) -> Result<T, String> {
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err("argument placement requires unsigned decimal fields".into());
    }
    text.parse()
        .map_err(|_| "argument placement field is out of range".into())
}

impl std::str::FromStr for ArgumentPlacement {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let (argument, body) = text.split_once('=').ok_or("argument placement needs '='")?;
        let argument = decimal(argument)?;
        let result = if let Some(align) = body
            .strip_prefix("stack(")
            .and_then(|s| s.strip_suffix(')'))
        {
            Self::Stack {
                argument,
                align: decimal(align)?,
            }
        } else if let Some(fields) = body
            .strip_prefix("memory(")
            .and_then(|s| s.strip_suffix(')'))
        {
            let (size, align) = fields
                .split_once(',')
                .ok_or("memory placement needs size and alignment")?;
            Self::Memory {
                argument,
                size: decimal(size)?,
                align: decimal(align)?,
            }
        } else {
            return Err("unknown argument placement".into());
        };
        result.validate()?;
        Ok(result)
    }
}

impl std::fmt::Display for ArgumentPlacement {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Stack { argument, align } => write!(formatter, "{argument}=stack({align})"),
            Self::Memory {
                argument,
                size,
                align,
            } => write!(formatter, "{argument}=memory({size},{align})"),
        }
    }
}

/// The generated facts of one ABI. Banks are indexed by the allocator's
/// register-bank number, so a bank's argument registers and its variadic save
/// width share an index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AbiFacts {
    pub name: &'static str,
    pub argument_banks: &'static [RegisterList],
    pub result_banks: &'static [RegisterList],
    /// Where a caller passes the destination of a memory-returned result.
    pub indirect_result: Option<u8>,
    /// The existing location of a result beyond its bank's result registers.
    pub result_overflow: Option<u8>,
    pub stack_slot_bytes: u64,
    pub stack_alignment_bytes: u64,
    /// Whether arguments beyond the general registers are lowered at all.
    pub stack_arguments: bool,
    pub callee_saved: &'static [u8],
    pub call_clobbers: &'static [u8],
    /// Registers of which a callee preserves only the low bytes.
    pub partially_preserved: &'static [u8],
    pub partially_preserved_bytes: u64,
    /// Bytes between the frame pointer and the first incoming stack slot.
    pub frame_record_bytes: u64,
    pub save_slot_bytes: u64,
    /// Bytes one argument register occupies in a variadic save area, per bank.
    pub variadic_save_bytes: &'static [u64],
    pub variadic_save_alignment: u64,
}

impl AbiFacts {
    pub fn require_indirect_result(&self) -> Result<u8, String> {
        self.indirect_result
            .ok_or_else(|| "ABI has no indirect-result register".into())
    }

    pub fn result_register(&self, location: Result<u8, u32>) -> Result<u8, String> {
        location
            .ok()
            .or(self.result_overflow)
            .ok_or_else(|| "ABI has no overflow-result register".into())
    }

    #[must_use]
    pub const fn stack_alignment_words(&self) -> u64 {
        self.stack_alignment_bytes / self.stack_slot_bytes
    }

    /// One bank's variadic register save area.
    #[must_use]
    pub fn variadic_save_area_bytes(&self, bank: usize) -> u64 {
        self.argument_banks[bank].count() as u64 * self.variadic_save_bytes[bank]
    }

    /// The adjacent save areas of every bank, in bank order.
    #[must_use]
    pub fn variadic_save_total_bytes(&self) -> u64 {
        (0..self.argument_banks.len())
            .map(|bank| self.variadic_save_area_bytes(bank))
            .sum()
    }

    /// The offset of incoming stack slot `slot` from the frame pointer.
    #[must_use]
    pub fn incoming_argument_offset(&self, slot: u32) -> u64 {
        self.frame_record_bytes + u64::from(slot) * self.stack_slot_bytes
    }

    /// The offset of outgoing stack slot `slot` from the caller's stack pointer.
    #[must_use]
    pub fn outgoing_argument_offset(&self, slot: u32) -> u64 {
        u64::from(slot) * self.stack_slot_bytes
    }

    /// The outgoing area for `slots` words, rounded to the stack alignment.
    #[must_use]
    pub fn outgoing_area_bytes(&self, slots: u32) -> u64 {
        u64::from(slots).next_multiple_of(self.stack_alignment_words()) * self.stack_slot_bytes
    }
}

/// An operating-system ABI as the shared algorithms see it. The target's own
/// classifier facts stay with its implementation.
pub trait AbiSpec {
    fn facts(&self) -> &AbiFacts;
}

impl AbiSpec for AbiFacts {
    fn facts(&self) -> &AbiFacts {
        self
    }
}

/// Independent per-bank register counters over one shared stack cursor.
#[derive(Debug, Clone)]
pub struct ArgumentCursor<'a> {
    banks: &'a [RegisterList],
    used: Vec<usize>,
    stack: u32,
}

impl<'a> ArgumentCursor<'a> {
    #[must_use]
    pub fn new(banks: &'a [RegisterList]) -> Self {
        Self {
            banks,
            used: vec![0; banks.len()],
            stack: 0,
        }
    }

    /// Place one piece of `bank`: its next register, or a stack slot aligned
    /// to the piece's own `words`. An exhausted bank never takes a register
    /// back once a piece has gone to the stack.
    pub fn place(&mut self, bank: usize, words: u32) -> Result<u8, u32> {
        let limit = self.banks[bank];
        let next = &mut self.used[bank];
        if let Some(number) = limit.nth(*next) {
            *next += 1;
            Ok(number)
        } else {
            self.stack = self.stack.next_multiple_of(words);
            let slot = self.stack;
            self.stack += words;
            Err(slot)
        }
    }

    pub fn place_checked(&mut self, bank: usize, words: u32) -> Result<Result<u8, u32>, String> {
        let registers = self
            .banks
            .get(bank)
            .ok_or("argument register bank is absent")?;
        let used = self
            .used
            .get_mut(bank)
            .ok_or("argument register bank is absent")?;
        if words == 0 || !words.is_power_of_two() {
            return Err("argument width must occupy power-of-two slots".into());
        }
        if let Some(number) = registers.nth(*used) {
            *used += 1;
            Ok(Ok(number))
        } else {
            self.stack(words, words).map(Err)
        }
    }

    pub fn stack(&mut self, words: u32, align_words: u32) -> Result<u32, String> {
        if words == 0 || !align_words.is_power_of_two() {
            return Err("stack argument needs a size and power-of-two alignment".into());
        }
        let slot = self
            .stack
            .checked_next_multiple_of(align_words)
            .ok_or("stack argument alignment overflows")?;
        let end = slot
            .checked_add(words)
            .ok_or("stack argument extent overflows")?;
        self.stack = end;
        Ok(slot)
    }

    /// Registers of `bank` consumed so far.
    #[must_use]
    pub fn used(&self, bank: usize) -> usize {
        self.used[bank]
    }

    #[must_use]
    pub const fn stack_words(&self) -> u32 {
        self.stack
    }

    #[must_use]
    pub fn stack_bytes(&self, abi: &impl AbiSpec) -> u64 {
        u64::from(self.stack) * abi.facts().stack_slot_bytes
    }

    /// Positions to skip so that a two-position piece of `bank` starts at an
    /// even register, or at an even stack slot once the bank is exhausted.
    #[must_use]
    pub fn pair_padding(&self, bank: usize) -> usize {
        if self.used[bank] < self.banks[bank].count() {
            self.used[bank] % 2
        } else {
            (self.stack % 2) as usize
        }
    }
}
