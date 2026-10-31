use crate::generic::abi::{AbiFacts, AbiSpec};

pub use super::abi_tables::LINUX;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VaListLayout {
    pub general_offset: i64,
    pub vector_offset: i64,
    pub overflow_arg_area: i64,
    pub reg_save_area: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct X86_64Abi {
    pub facts: AbiFacts,
    pub record_register_bytes: u64,
    pub va_list: VaListLayout,
    pub trap_status: u8,
    pub va_list_bytes: u64,
    pub variadic_vector_count: u8,
}

impl AbiSpec for X86_64Abi {
    fn facts(&self) -> &AbiFacts {
        &self.facts
    }
}
