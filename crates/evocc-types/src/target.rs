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

    /// Whether GNU vector expressions follow Apple clang, not GCC 14. Apple
    /// clang converts any two vectors of one size where GCC 14 converts only a
    /// comparison result, and it refuses `++`, `--`, the address of a lane and
    /// an unsigned scalar for a signed lane of the same width.
    #[must_use]
    pub const fn follows_clang_vector_rules(&self) -> bool {
        self.clang_extensions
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

    /// The alignment of a GNU vector of `bytes` bytes: GCC 14 aligns it to its
    /// size on x86-64, and to at most 16 bytes on AArch64 and RISC-V64.
    #[must_use]
    pub fn vector_alignment(&self, bytes: u64) -> u32 {
        let natural = u32::try_from(bytes).unwrap_or(u32::MAX);
        if self.isa() == Isa::X86_64 {
            natural
        } else {
            natural.min(16)
        }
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
                // GCC 14 gives FUNCTION_BOUNDARY / 8. RV64GC has the C
                // extension, so a function there is 2-byte aligned.
                let minimum = match self.isa() {
                    Isa::Aarch64 => 4,
                    Isa::Riscv64 => 2,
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

    /// `_Alignof` of a type. GCC 14 caps the alignment of a type that no
    /// attribute raised at 16 bytes on x86-64 (`BIGGEST_ALIGNMENT`), so a
    /// vector of 32 bytes, and a record that holds one, give 16 where
    /// `__alignof__` gives 32.
    pub fn c11_alignof_type(&self, types: &TypeInterner, ty: TypeId) -> Result<u32, LayoutError> {
        let natural = self.alignof_type(types, ty)?;
        let capped =
            self.isa() == Isa::X86_64 && natural > 16 && !self.declares_alignment(types, ty);
        Ok(if capped { 16 } else { natural })
    }

    /// Whether an `aligned` attribute asks for the alignment of `ty`, of an
    /// element of it, or of a member of it. GCC 14 drops the attribute of a
    /// member when `aligned(N)` is below the alignment of the member's type,
    /// unless the member is packed or a bit-field.
    fn declares_alignment(&self, types: &TypeInterner, ty: TypeId) -> bool {
        let Some(canonical) = types.get(ty) else {
            return false;
        };
        if canonical.qualifiers.aligned.is_some() {
            return true;
        }
        match &canonical.kind {
            TypeKind::Array { element, .. } => self.declares_alignment(types, *element),
            TypeKind::Struct(tag) | TypeKind::Union(tag) => {
                let Some(info) = types.tag(*tag) else {
                    return false;
                };
                let TagState::Complete(
                    TagDefinition::Struct(fields) | TagDefinition::Union(fields),
                ) = &info.state
                else {
                    return false;
                };
                info.layout.aligned.is_some()
                    || fields.iter().any(|field| {
                        let raises = field.layout.aligned.is_some_and(|aligned| {
                            field.bit_field.is_some()
                                || info.layout.packed
                                || field.layout.packed
                                || self
                                    .alignof_type(types, field.ty)
                                    .map_or(true, |natural| aligned >= natural)
                        });
                        raises || self.declares_alignment(types, field.ty)
                    })
            }
            _ => false,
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
            abi_align: None,
        }
    }

    /// The alignment that places the record in an argument list: the object
    /// alignment, or the lower alignment of its members.
    pub fn argument_align(self) -> u32 {
        self.abi_align.map_or(self.align, u32::from)
    }

    pub fn valid(self) -> bool {
        self.align.is_power_of_two()
            && self.abi_align.is_none_or(|align| {
                align == 8
                    && self.align == 16
                    && self.vector.is_none()
                    && self.floating.is_none()
                    && self.sysv.is_none()
                    && self.lp64d.is_none()
            })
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
                    // A packed record of binary128 members has alignment below
                    // 16 and transports at 8, as GCC 14 passes it.
                    && (f.kind != FloatKind::F128 || f.abi_align == 16 || self.align < 16)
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
                "aarch64-unknown-linux-gnu/evoir-layout-v5-bit-field-references\n"
            }
            Self::Aarch64AppleDarwin => {
                "aarch64-apple-darwin/evoir-layout-v2-bit-field-references\n"
            }
            Self::Riscv64UnknownLinuxGnu => {
                "riscv64-unknown-linux-gnu/evoir-layout-v2-bit-field-references\n"
            }
            Self::X86_64UnknownLinuxGnu => {
                "x86_64-unknown-linux-gnu/evoir-layout-v2-bit-field-references\n"
            }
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

    /// Whether `aligned(N)` on a bit-field follows Apple clang and not GCC 14
    /// (EvoIR 10.1.3). Apple clang fits the bit-field into the storage unit of
    /// its type first and rounds its start to `N` after, so a bit-field can
    /// straddle the unit. Under `#pragma pack(M)` it ignores an `N` above `M`,
    /// where GCC 14 rounds to `M`.
    pub const fn clang_bit_field_alignment(&self) -> bool {
        matches!(self.platform, TargetPlatform::Aarch64AppleDarwin)
    }

    /// Whether a bit-field adds no member to a homogeneous floating or vector
    /// aggregate (GCC `aapcs_vfp_sub_candidate`; EvoIR 10.1.3). A zero-width
    /// bit-field adds none in a struct on both AArch64 targets. In a union
    /// Apple clang skips it and GCC 14 counts it, so that union is no HFA or
    /// HVA on Linux.
    pub const fn hfa_skips_bit_field(&self, spec: BitFieldSpec, union: bool) -> bool {
        spec.width_bits == 0
            && (!union || matches!(self.platform, TargetPlatform::Aarch64AppleDarwin))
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
    /// The upper eightbyte of a 16-byte vector: it follows `Sse` and travels
    /// in the same register.
    SseUp,
}

impl SysvClass {
    pub const fn mnemonic(self) -> &'static str {
        match self {
            Self::NoClass => "none",
            Self::Integer => "integer",
            Self::Sse => "sse",
            Self::SseUp => "sseup",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SysvClasses {
    Empty,
    Memory,
    One(SysvClass),
    Two(SysvClass, SysvClass),
    /// A record of 16 bytes whose eightbytes are X87 and X87UP: memory as an
    /// argument, `%st(0)` as a result.
    X87,
    /// A `_Complex long double` (COMPLEX_X87): memory as an argument, `%st(0)`
    /// and `%st(1)` as a result. A record that holds one is memory.
    ComplexX87,
}

impl SysvClasses {
    pub fn valid(self, size: u64) -> bool {
        match self {
            Self::Empty => size == 0,
            Self::Memory => size > 0,
            Self::X87 => size == 16,
            Self::ComplexX87 => size == 32,
            Self::One(class) => {
                (1..=8).contains(&size) && !matches!(class, SysvClass::NoClass | SysvClass::SseUp)
            }
            // SSEUP follows SSE, and nothing else follows or precedes it.
            Self::Two(a, b) => {
                (9..=16).contains(&size)
                    && a != SysvClass::SseUp
                    && (b != SysvClass::SseUp || a == SysvClass::Sse)
                    && (a != SysvClass::NoClass || b != SysvClass::NoClass)
            }
        }
    }
}

impl std::fmt::Display for SysvClasses {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => f.write_str("empty"),
            Self::Memory => f.write_str("memory"),
            Self::X87 => f.write_str("x87"),
            Self::ComplexX87 => f.write_str("cx87"),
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
            "sseup" => Ok(SysvClass::SseUp),
            _ => Err("unknown SysV eightbyte class".to_owned()),
        };
        match text {
            "empty" => Ok(Self::Empty),
            "memory" => Ok(Self::Memory),
            "x87" => Ok(Self::X87),
            "cx87" => Ok(Self::ComplexX87),
            _ => match text.split_once('.') {
                Some((a, b)) => Ok(Self::Two(class(a)?, class(b)?)),
                None => Ok(Self::One(class(text)?)),
            },
        }
    }
}

/// The alignment of a bit-field member. A zero-width bit-field takes the
/// alignment of its type whatever `packed` and `#pragma pack` say, because GCC
/// `layout_decl` does not let packing influence it. Under `#pragma pack` the
/// other bit-fields ignore `packed` and keep the cap: GCC 14, Clang 19 and
/// Apple clang give `{ int f : 17 __attribute__((packed)); }` alignment 4
/// there, and 1 without the pragma.
pub(crate) fn bit_field_layout(
    base: TypeLayout,
    record: TagLayoutAttributes,
    field: &RecordField,
) -> TypeLayout {
    let zero_width = field.bit_field.is_some_and(|spec| spec.width_bits == 0);
    if !zero_width && record.max_align.is_none() {
        return member_layout(base, record, field.layout);
    }
    let unpacked = FieldLayoutAttributes {
        packed: false,
        ..field.layout
    };
    let record = if zero_width {
        TagLayoutAttributes::default()
    } else {
        TagLayoutAttributes {
            packed: false,
            ..record
        }
    };
    member_layout(base, record, unpacked)
}

/// Whether a bit-field takes the next free bit: `packed` on the member or the
/// record, or `#pragma pack`, which GCC 14, Clang 19 and Apple clang treat alike.
pub(crate) fn packs_bit_field(record: TagLayoutAttributes, field: &RecordField) -> bool {
    record.packed || field.layout.packed || record.max_align.is_some()
}

/// Where a bit-field starts, and whether it needs a window of bytes instead of
/// the storage unit of its type. `cursor_bits` and `unit_bits` are the first
/// free bit and the size of that unit. GCC 14 rounds the cursor to the stated
/// alignment before it fits the bit-field into the unit; Apple clang rounds
/// the start after, so it can straddle the unit.
pub(crate) fn place_bit_field(
    target: &TargetDataLayout,
    (cursor_bits, unit_bits): (u64, u64),
    spec: BitFieldSpec,
    packed: bool,
    explicit: Option<u32>,
) -> Result<(u64, bool), LayoutError> {
    let explicit = explicit.map(|bytes| u64::from(bytes) * 8);
    let after = target.clang_bit_field_alignment();
    let mut cursor = cursor_bits;
    if let Some(bits) = explicit.filter(|_| !after) {
        cursor = checked_align_up(cursor, bits)?;
    }
    let width = u64::from(spec.width_bits);
    let mut start = if width == 0 {
        checked_align_up(cursor, unit_bits)?
    } else if packed || cursor % unit_bits + width <= unit_bits {
        cursor
    } else {
        checked_align_up(cursor, unit_bits)?
    };
    if let Some(bits) = explicit.filter(|_| after) {
        start = checked_align_up(start, bits)?;
    }
    Ok((
        start,
        width != 0 && (packed || start % unit_bits + width > unit_bits),
    ))
}

/// The alignment a bit-field's `aligned` attribute gives its bit position: the
/// stated value, not the larger alignment of the type (GCC `place_field`
/// rounds to `DECL_ALIGN`). Under `#pragma pack(M)` GCC 14 caps it at `M`.
/// Apple clang ignores a value above `M`. A zero-width bit-field keeps it.
pub(crate) fn explicit_alignment(
    target: &TargetDataLayout,
    record: TagLayoutAttributes,
    field: &RecordField,
) -> Option<u32> {
    let stated = field.layout.aligned?;
    let zero_width = field.bit_field.is_some_and(|spec| spec.width_bits == 0);
    match record.max_align {
        Some(cap) if stated > cap && !zero_width => {
            (!target.clang_bit_field_alignment()).then_some(cap)
        }
        _ => Some(stated),
    }
}

impl RecordLayout {
    /// The largest alignment among the members, before any `aligned` on the
    /// record itself. AAPCS64 places a record argument by it.
    #[must_use]
    pub fn member_align_bytes(&self) -> u32 {
        self.fields
            .iter()
            .map(|field| field.layout.align_bytes)
            .max()
            .unwrap_or(1)
    }
}

/// The mark at one parameter position of a canonical mark list.
#[must_use]
pub fn param_mark(marks: &[ParamMark], index: usize) -> ParamMark {
    marks.get(index).copied().unwrap_or(ParamMark::None)
}

/// The canonical form of a mark list for `count` parameters: empty when every
/// mark is [`ParamMark::None`], and otherwise the list itself.
#[must_use]
pub fn canonical_marks(marks: Vec<ParamMark>, count: usize) -> Vec<ParamMark> {
    if marks.iter().all(|mark| matches!(mark, ParamMark::None)) {
        return Vec::new();
    }
    let mut marks = marks;
    marks.resize(count, ParamMark::None);
    marks
}
