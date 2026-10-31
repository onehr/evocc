use crate::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VaListKind {
    Aapcs64Record,
    Pointer,
    SysvArray,
}

impl TargetDataLayout {
    #[must_use]
    pub const fn aarch64_unknown_linux_gnu() -> Self {
        Self {
            platform: TargetPlatform::Aarch64UnknownLinuxGnu,
            short_wchar: false,
            int_wchar: false,
            signed_char: false,
            va_list_kind: VaListKind::Aapcs64Record,
            anonymous_on_stack: false,
            long_double_format: FloatKind::F128,
            narrow_call_extension: false,
            sixteen_byte_lock_free: false,
            power_of_two_atomics: false,
            clang_atomic_builtins: false,
            compiler_rt_complex: false,
            long_long_masks: false,
            bfloat16_constants: true,
            mixed_half_composites: true,
            clang_extensions: false,
        }
    }

    #[must_use]
    pub const fn aarch64_apple_darwin() -> Self {
        Self {
            platform: TargetPlatform::Aarch64AppleDarwin,
            short_wchar: false,
            int_wchar: true,
            signed_char: false,
            va_list_kind: VaListKind::Pointer,
            anonymous_on_stack: true,
            long_double_format: FloatKind::F64,
            narrow_call_extension: true,
            sixteen_byte_lock_free: true,
            power_of_two_atomics: true,
            clang_atomic_builtins: true,
            compiler_rt_complex: true,
            long_long_masks: true,
            bfloat16_constants: false,
            mixed_half_composites: false,
            clang_extensions: true,
        }
    }

    #[must_use]
    pub const fn x86_64_unknown_linux_gnu() -> Self {
        Self {
            platform: TargetPlatform::X86_64UnknownLinuxGnu,
            short_wchar: false,
            int_wchar: true,
            signed_char: true,
            va_list_kind: VaListKind::SysvArray,
            anonymous_on_stack: false,
            long_double_format: FloatKind::X87,
            narrow_call_extension: false,
            sixteen_byte_lock_free: false,
            power_of_two_atomics: false,
            clang_atomic_builtins: false,
            compiler_rt_complex: false,
            long_long_masks: false,
            bfloat16_constants: false,
            mixed_half_composites: false,
            clang_extensions: false,
        }
    }

    /// RV64GC with the LP64D convention, as GCC 14 lays it out
    /// (`docs/design/riscv64-linux.md`, Section 3.2): an unsigned plain
    /// `char`, a signed `int` `wchar_t`, a pointer `va_list` and binary128
    /// `long double`. A narrow integer argument or result is extended by its
    /// type to 32 bits.
    #[must_use]
    pub const fn riscv64_unknown_linux_gnu() -> Self {
        Self {
            platform: TargetPlatform::Riscv64UnknownLinuxGnu,
            short_wchar: false,
            int_wchar: true,
            signed_char: false,
            va_list_kind: VaListKind::Pointer,
            anonymous_on_stack: false,
            long_double_format: FloatKind::F128,
            narrow_call_extension: true,
            sixteen_byte_lock_free: false,
            power_of_two_atomics: false,
            clang_atomic_builtins: false,
            compiler_rt_complex: false,
            long_long_masks: false,
            bfloat16_constants: false,
            mixed_half_composites: false,
            clang_extensions: false,
        }
    }

    /// Whether the target's headers are written for Clang, so the front end
    /// refuses Clang's extensions by name: Blocks, `overloadable`,
    /// `__builtin_os_log_format` and the ACLE builtins (EvoIR 10.1.9 and
    /// 10.1.14). GCC 14 on Linux has none of them.
    #[must_use]
    pub const fn names_clang_extensions(&self) -> bool {
        self.clang_extensions
    }

    /// Whether complex multiplication and division call compiler-rt's
    /// helpers, as on Darwin, rather than libgcc's. Only the qualified
    /// libgcc helpers have an execution model ([`floating::libgcc_complex`]);
    /// the interpreters and constant folding refuse the others.
    #[must_use]
    pub const fn compiler_rt_complex(&self) -> bool {
        self.compiler_rt_complex
    }

    /// Whether a comparison of `double` vector lanes gives `long long` mask
    /// lanes, as Apple clang does. GCC 14 gives `long`. Both have the same
    /// representation and ABI.
    #[must_use]
    pub const fn long_long_vector_masks(&self) -> bool {
        self.long_long_masks
    }

    /// Whether `__atomic_always_lock_free(16, 0)` is true. Apple clang
    /// answers 1; GCC 14 on Linux answers 0. EvoCC admits no 16-byte atomic
    /// operation either way (EvoIR 10.1.14).
    #[must_use]
    pub const fn sixteen_byte_atomics_are_lock_free(&self) -> bool {
        self.sixteen_byte_lock_free
    }

    /// Whether the target's `<stdatomic.h>` is Clang's, so the front end
    /// provides the `__c11_atomic_*` builtins that it uses (EvoIR 10.1.21).
    /// Apple clang has them; GCC 14 on Linux has none.
    #[must_use]
    pub const fn provides_clang_atomic_builtins(&self) -> bool {
        self.clang_atomic_builtins
    }

    /// The layout of an `_Atomic` type whose non-atomic type has layout
    /// `natural` (EvoIR 10.1.21). GCC 14 on Linux keeps the size and raises
    /// the alignment of a 1-, 2-, 4-, 8- or 16-byte type to its size. Apple
    /// clang rounds a size of at most 16 bytes up to a power of two and uses
    /// that size as the alignment; the extra bytes are padding. A larger type
    /// keeps its layout on both targets.
    #[must_use]
    pub const fn atomic_layout(&self, natural: TypeLayout) -> TypeLayout {
        let size = natural.size_bytes;
        if size == 0 || size > 16 {
            return natural;
        }
        if self.power_of_two_atomics {
            let rounded = size.next_power_of_two();
            let align = if natural.align_bytes as u64 > rounded {
                natural.align_bytes
            } else {
                rounded as u32
            };
            return TypeLayout::new(rounded, align);
        }
        if size.is_power_of_two() && natural.align_bytes < size as u32 {
            return TypeLayout::new(size, size as u32);
        }
        natural
    }

    /// Whether a call extends an integer argument or result narrower than 32
    /// bits to 32 bits by its C signedness: the caller extends an argument
    /// and the callee a result. The Apple arm64 convention requires it.
    #[must_use]
    pub const fn extends_narrow_call_integers(&self) -> bool {
        self.narrow_call_extension
    }

    /// Whether an anonymous `_Float16` or `__bf16` argument has an admitted
    /// convention. AAPCS64 passes it unpromoted, as GCC 14 and Clang 19 do
    /// on Linux; Apple clang has no stable convention for it on Darwin
    /// (EvoIR 3.13.6).
    #[must_use]
    pub const fn passes_half_anonymous_arguments(&self) -> bool {
        !self.anonymous_on_stack
    }

    /// Whether a floating constant can have the `bf16` or `BF16` suffix.
    /// GCC 14 accepts it on Linux; Apple clang rejects it (EvoIR 3.13.6).
    #[must_use]
    pub const fn accepts_bfloat16_constants(&self) -> bool {
        self.bfloat16_constants
    }

    /// Whether a record of binary16 and bfloat16 members that is an HFA by
    /// member size passes as an ordinary composite. AAPCS64 gives the two
    /// formats two fundamental types, so the record is no HFA, and GCC 14
    /// passes it in general registers on Linux. Apple clang passes it in
    /// vector registers, so it has no admitted convention on Darwin (EvoIR
    /// 3.13.6).
    #[must_use]
    pub const fn passes_mixed_half_records(&self) -> bool {
        self.mixed_half_composites
    }

    /// Whether `long double` has the binary64 format of `double`. It stays a
    /// distinct C type in either case.
    #[must_use]
    pub const fn long_double_is_binary64(&self) -> bool {
        matches!(self.long_double_format, FloatKind::F64)
    }

    /// The value format of the C floating type of `kind`. `FloatKind::F128`
    /// names `long double`, whose format the target chooses.
    #[must_use]
    pub const fn float_format(&self, kind: FloatKind) -> FloatKind {
        match kind {
            FloatKind::F128 => self.long_double_format,
            kind => kind,
        }
    }

    /// The value format of the parts of a complex floating type.
    #[must_use]
    pub const fn complex_format(&self, base: ComplexBase) -> ComplexBase {
        match (base, self.long_double_format) {
            (ComplexBase::CF128, FloatKind::F64) => ComplexBase::CF64,
            (ComplexBase::CF128, FloatKind::X87) => ComplexBase::CX87,
            (base, _) => base,
        }
    }

    #[must_use]
    pub const fn with_signed_char(mut self, enabled: bool) -> Self {
        self.signed_char = enabled;
        self
    }

    #[must_use]
    pub const fn plain_char_is_signed(&self) -> bool {
        self.signed_char
    }

    /// Select the target ABI's optional 16-bit wide-character representation.
    #[must_use]
    pub const fn with_short_wchar(mut self, enabled: bool) -> Self {
        self.short_wchar = enabled;
        self
    }

    #[must_use]
    pub const fn wide_character_rank(&self) -> IntRank {
        if self.short_wchar {
            IntRank::UShort
        } else if self.int_wchar {
            IntRank::Int
        } else {
            IntRank::UInt
        }
    }

    #[must_use]
    pub const fn va_list_layout(&self) -> TypeLayout {
        match self.va_list_kind {
            VaListKind::Pointer => TypeLayout::new(8, 8),
            VaListKind::Aapcs64Record => TypeLayout::new(32, 8),
            VaListKind::SysvArray => TypeLayout::new(24, 8),
        }
    }

    /// Byte order of scalar and pointer object representations.
    #[must_use]
    pub const fn byte_order(&self) -> ByteOrder {
        ByteOrder::Little
    }

    /// Layout of an object pointer in the target ABI.
    #[must_use]
    pub const fn pointer_layout(&self) -> TypeLayout {
        TypeLayout::new(8, 8)
    }

    /// Compute the layout of a complete canonical object type.
    pub fn layout_of(&self, types: &TypeInterner, ty: TypeId) -> Result<TypeLayout, LayoutError> {
        LayoutContext::new(self, types).layout_type(ty)
    }

    /// ABI classification ignores a typedef's alignment adjustment.
    pub fn abi_alignment_of(&self, types: &TypeInterner, ty: TypeId) -> Result<u32, LayoutError> {
        let canonical = types.get(ty).ok_or(LayoutError::UnknownType(ty))?;
        let mut layout = LayoutContext::new(self, types).layout_kind(ty, canonical.kind.clone())?;
        if canonical.qualifiers.is_atomic {
            layout = self.atomic_layout(layout);
        }
        Ok(layout.align_bytes)
    }

    /// Extent and natural alignment known for a separately defined symbol.
    /// An incomplete declaration can name an address without making its type
    /// allocatable. Object-level alignment is combined by the caller.
    pub fn external_object_layout(
        &self,
        types: &TypeInterner,
        ty: TypeId,
    ) -> Result<(Option<u64>, u32), LayoutError> {
        match self.layout_of(types, ty) {
            Ok(layout) => Ok((Some(layout.size_bytes), layout.align_bytes)),
            Err(LayoutError::IncompleteTag(tag)) => {
                let declaration = types.tag(tag).ok_or(LayoutError::UnknownTag(tag))?;
                Ok((None, declaration.layout.aligned.unwrap_or(1)))
            }
            Err(LayoutError::IncompleteArray(_)) => Ok((None, self.alignof_type(types, ty)?)),
            Err(LayoutError::NonObjectType(_))
                if types
                    .get(ty)
                    .is_some_and(|ty| matches!(ty.kind, TypeKind::Void)) =>
            {
                Ok((None, self.alignof_type(types, ty)?))
            }
            Err(error) => Err(error),
        }
    }

    /// Compute the GNU C `sizeof` value for a canonical type.
    ///
    /// `void` and function types are not object types and deliberately remain
    /// invalid inputs to [`Self::layout_of`]. GNU C nevertheless defines
    /// `sizeof` of either as one byte, so that extension lives at this narrow
    /// query boundary instead of making either type allocatable.
    pub fn sizeof_type(&self, types: &TypeInterner, ty: TypeId) -> Result<u64, LayoutError> {
        let canonical = types.get(ty).ok_or(LayoutError::UnknownType(ty))?;
        match &canonical.kind {
            TypeKind::Void | TypeKind::Function { .. } => Ok(1),
            _ => self.layout_of(types, ty).map(|layout| layout.size_bytes),
        }
    }

    /// Factor an array's runtime byte size into a constant and captured
    /// bounds. This does not manufacture a static layout for a variable type.
    pub fn array_size_factors(
        &self,
        types: &TypeInterner,
        mut ty: TypeId,
    ) -> Result<(u64, Vec<u32>), LayoutError> {
        let mut fixed = 1_u64;
        let mut captures = Vec::new();
        while let TypeKind::Array { element, bound } =
            &types.get(ty).ok_or(LayoutError::UnknownType(ty))?.kind
        {
            match bound {
                ArrayBound::Fixed(count) => {
                    fixed = fixed
                        .checked_mul(*count)
                        .ok_or(LayoutError::ArithmeticOverflow)?;
                }
                ArrayBound::Captured(symbol) => captures.push(*symbol),
                ArrayBound::Variable => return Err(LayoutError::VariableLengthArray(ty)),
                ArrayBound::Unbounded => return Err(LayoutError::IncompleteArray(ty)),
            }
            ty = *element;
        }
        let bytes = fixed
            .checked_mul(self.sizeof_type(types, ty)?)
            .ok_or(LayoutError::ArithmeticOverflow)?;
        Ok((bytes, captures))
    }

    /// GNU alignment queries do not make non-object types allocatable.
    pub fn alignof_type(&self, types: &TypeInterner, ty: TypeId) -> Result<u32, LayoutError> {
        let canonical = types.get(ty).ok_or(LayoutError::UnknownType(ty))?;
        match &canonical.kind {
            TypeKind::Void => Ok(1),
            // A designator query carries its declaration's alignment on the
            // query type, while the canonical function type remains unaligned.
            TypeKind::Function { .. } => {
                let minimum = match self.isa() {
                    Isa::Aarch64 | Isa::Riscv64 => 4,
                    Isa::X86_64 => 1,
                };
                Ok(canonical.qualifiers.aligned.unwrap_or(minimum).max(minimum))
            }
            // Alignment is defined by the element even when no array bound is
            // known. This query must not manufacture an allocatable layout.
            TypeKind::Array { element, .. } => self
                .alignof_type(types, *element)
                .map(|alignment| alignment.max(canonical.qualifiers.aligned.unwrap_or(1))),
            _ => self.layout_of(types, ty).map(|layout| layout.align_bytes),
        }
    }

    /// Compute source-order field placement and padding for a struct or union.
    pub fn record_layout(
        &self,
        types: &TypeInterner,
        tag: TagId,
    ) -> Result<RecordLayout, LayoutError> {
        LayoutContext::new(self, types).layout_record(tag)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Isa {
    Aarch64,
    Riscv64,
    X86_64,
}

impl Isa {
    /// The instruction of a C fence. On RISC-V an acquire fence orders
    /// earlier loads before later accesses, and every other order is a full
    /// fence.
    pub const fn memory_barrier(self, acquire_only: bool) -> &'static str {
        match (self, acquire_only) {
            (Self::Aarch64, true) => "dmb ishld",
            (Self::Aarch64, false) => "dmb ish",
            (Self::Riscv64, true) => "fence r,rw",
            (Self::Riscv64, false) => "fence rw,rw",
            (Self::X86_64, true) => "lfence",
            (Self::X86_64, false) => "mfence",
        }
    }
}

impl RecordShape {
    pub const fn new(size: u64, align: u32) -> Self {
        Self {
            size,
            align,
            vector: None,
            floating: None,
            sysv: None,
            lp64d: None,
        }
    }
    pub fn valid(self) -> bool {
        self.align.is_power_of_two()
            && !(self.sysv.is_some() && self.lp64d.is_some())
            && self.sysv.is_none_or(|s| {
                s.valid(self.size) && self.vector.is_none() && self.floating.is_none()
            })
            && !(self.vector.is_some() && self.floating.is_some())
            && self.lp64d.is_none_or(|pieces| {
                pieces.valid(self.size) && self.vector.is_none() && self.floating.is_none()
            })
            && self.floating.is_none_or(|f| {
                // A bfloat16 HFA has no admitted convention: GCC 14 and
                // AAPCS64 disagree (GCC PR 120007).
                matches!(
                    f.kind,
                    FloatKind::F16 | FloatKind::F32 | FloatKind::F64 | FloatKind::F128
                ) && (1..=4).contains(&f.count)
                    && matches!(f.abi_align, 8 | 16)
                    && (f.abi_align == 8 || self.align >= 16)
                    && (f.kind != FloatKind::F128 || f.abi_align == 16)
                    && self.size == u64::from(f.count) * float_layout(f.kind).size_bytes
            })
            && self.vector.is_none_or(|v| {
                matches!(v.bits, 8 | 16 | 32 | 64 | 128)
                    && v.lanes.is_power_of_two()
                    && matches!(u64::from(v.lanes) * u64::from(v.bits) / 8, 8 | 16)
                    && (1..=4).contains(&v.count)
                    && self.size == u64::from(v.lanes) * u64::from(v.bits) / 8 * u64::from(v.count)
            })
    }

    pub fn simd_members(self) -> Option<(u8, u64)> {
        self.floating
            .map(|f| (f.count, float_layout(f.kind).size_bytes))
            .or_else(|| {
                self.vector
                    .map(|v| (v.count, u64::from(v.lanes) * u64::from(v.bits) / 8))
            })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OperatingSystem {
    Darwin,
    Linux,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ObjectFormat {
    MachO,
    Elf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TargetPlatform {
    Aarch64UnknownLinuxGnu,
    Aarch64AppleDarwin,
    Riscv64UnknownLinuxGnu,
    X86_64UnknownLinuxGnu,
}

impl TargetPlatform {
    pub fn parse(triple: &str) -> Option<Self> {
        match triple {
            "aarch64-unknown-linux-gnu" => Some(Self::Aarch64UnknownLinuxGnu),
            "aarch64-apple-darwin" => Some(Self::Aarch64AppleDarwin),
            "riscv64-unknown-linux-gnu" => Some(Self::Riscv64UnknownLinuxGnu),
            "x86_64-unknown-linux-gnu" => Some(Self::X86_64UnknownLinuxGnu),
            _ => None,
        }
    }

    pub const fn isa(self) -> Isa {
        match self {
            Self::Aarch64UnknownLinuxGnu | Self::Aarch64AppleDarwin => Isa::Aarch64,
            Self::Riscv64UnknownLinuxGnu => Isa::Riscv64,
            Self::X86_64UnknownLinuxGnu => Isa::X86_64,
        }
    }

    /// Whether an unnamed bit-field raises the alignment of its record. GCC 14
    /// and Clang 19 do so on AArch64 Linux. Apple clang on Darwin, and both
    /// compilers on x86-64 and RISC-V64, do not (EvoIR 10.1.3).
    pub const fn anonymous_bit_fields_align(self) -> bool {
        matches!(self, Self::Aarch64UnknownLinuxGnu)
    }

    pub const fn operating_system(self) -> OperatingSystem {
        match self {
            Self::Aarch64UnknownLinuxGnu
            | Self::Riscv64UnknownLinuxGnu
            | Self::X86_64UnknownLinuxGnu => OperatingSystem::Linux,
            Self::Aarch64AppleDarwin => OperatingSystem::Darwin,
        }
    }

    pub const fn object_format(self) -> ObjectFormat {
        match self {
            Self::Aarch64UnknownLinuxGnu
            | Self::Riscv64UnknownLinuxGnu
            | Self::X86_64UnknownLinuxGnu => ObjectFormat::Elf,
            Self::Aarch64AppleDarwin => ObjectFormat::MachO,
        }
    }

    pub const fn layout(self) -> TargetDataLayout {
        match self {
            Self::Aarch64UnknownLinuxGnu => TargetDataLayout::aarch64_unknown_linux_gnu(),
            Self::Aarch64AppleDarwin => TargetDataLayout::aarch64_apple_darwin(),
            Self::Riscv64UnknownLinuxGnu => TargetDataLayout::riscv64_unknown_linux_gnu(),
            Self::X86_64UnknownLinuxGnu => TargetDataLayout::x86_64_unknown_linux_gnu(),
        }
    }

    pub const fn evoir_layout_key(self) -> &'static str {
        match self {
            Self::Aarch64UnknownLinuxGnu => {
                "aarch64-unknown-linux-gnu/evoir-layout-v4-hfa-natural-alignment\n"
            }
            Self::Aarch64AppleDarwin => {
                "aarch64-apple-darwin/evoir-layout-v1-long-double-binary64\n"
            }
            Self::Riscv64UnknownLinuxGnu => {
                "riscv64-unknown-linux-gnu/evoir-layout-v1-lp64d-pointer-va-list\n"
            }
            Self::X86_64UnknownLinuxGnu => "x86_64-unknown-linux-gnu/evoir-layout-v1-sysv-x87\n",
        }
    }
}

impl TargetDataLayout {
    pub const fn platform(&self) -> TargetPlatform {
        self.platform
    }

    pub const fn isa(&self) -> Isa {
        self.platform.isa()
    }

    pub const fn anonymous_bit_fields_align(&self) -> bool {
        self.platform.anonymous_bit_fields_align()
    }

    pub const fn anonymous_arguments_on_stack(&self) -> bool {
        self.anonymous_on_stack
    }

    pub const fn va_list_is_pointer(&self) -> bool {
        matches!(self.va_list_kind, VaListKind::Pointer)
    }

    pub const fn va_list_kind(&self) -> VaListKind {
        self.va_list_kind
    }

    pub const fn with_variadic_abi(
        mut self,
        pointer_va_list: bool,
        anonymous_on_stack: bool,
    ) -> Self {
        self.va_list_kind = if pointer_va_list {
            VaListKind::Pointer
        } else {
            VaListKind::Aapcs64Record
        };
        self.anonymous_on_stack = anonymous_on_stack;
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SysvClass {
    NoClass,
    Integer,
    Sse,
}

impl SysvClass {
    pub const fn mnemonic(self) -> &'static str {
        match self {
            Self::NoClass => "none",
            Self::Integer => "integer",
            Self::Sse => "sse",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SysvClasses {
    Empty,
    Memory,
    One(SysvClass),
    Two(SysvClass, SysvClass),
}

impl SysvClasses {
    pub fn valid(self, size: u64) -> bool {
        match self {
            Self::Empty => size == 0,
            Self::Memory => size > 0,
            Self::One(class) => (1..=8).contains(&size) && class != SysvClass::NoClass,
            Self::Two(a, b) => {
                (9..=16).contains(&size) && (a != SysvClass::NoClass || b != SysvClass::NoClass)
            }
        }
    }
}

impl std::fmt::Display for SysvClasses {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => f.write_str("empty"),
            Self::Memory => f.write_str("memory"),
            Self::One(a) => f.write_str(a.mnemonic()),
            Self::Two(a, b) => write!(f, "{}.{}", a.mnemonic(), b.mnemonic()),
        }
    }
}

impl std::str::FromStr for SysvClasses {
    type Err = String;
    fn from_str(text: &str) -> Result<Self, String> {
        let class = |name| match name {
            "none" => Ok(SysvClass::NoClass),
            "integer" => Ok(SysvClass::Integer),
            "sse" => Ok(SysvClass::Sse),
            _ => Err("unknown SysV eightbyte class".to_owned()),
        };
        match text {
            "empty" => Ok(Self::Empty),
            "memory" => Ok(Self::Memory),
            _ => match text.split_once('.') {
                Some((a, b)) => Ok(Self::Two(class(a)?, class(b)?)),
                None => Ok(Self::One(class(text)?)),
            },
        }
    }
}
