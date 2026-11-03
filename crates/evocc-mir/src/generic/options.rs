//! The variants of allocation.

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct AllocationOptions {
    pub copy_hints: bool,
    pub reload_reuse: bool,
    /// General registers (bit `n` is register `n`) that no value may take: the
    /// registers that the reservation table of the module lists (EvoIR 10.1.18).
    /// They are no variant, so they are not part of the name of the options.
    pub reserved: u32,
}

impl AllocationOptions {
    pub fn parse(value: &str) -> Result<Self, String> {
        let mut options = Self::default();
        for name in value.split(',') {
            let enabled = match name {
                "copy-hints" => &mut options.copy_hints,
                "reload-reuse" => &mut options.reload_reuse,
                _ => {
                    return Err(format!(
                        "unknown allocation variant {name:?}; supported: copy-hints,reload-reuse"
                    ))
                }
            };
            if *enabled {
                return Err(format!("duplicate allocation variant {name:?}"));
            }
            *enabled = true;
        }
        Ok(options)
    }

    #[must_use]
    pub const fn name(self) -> Option<&'static str> {
        match (self.copy_hints, self.reload_reuse) {
            (false, false) => None,
            (true, false) => Some("copy-hints"),
            (false, true) => Some("reload-reuse"),
            (true, true) => Some("copy-hints,reload-reuse"),
        }
    }
}
