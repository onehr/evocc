//! The `va_list` of a target whose list is an array: `struct __va_list_tag[1]`
//! on x86-64 (psABI 3.5.7). The array decays to a pointer when it is passed,
//! and a parameter of the type is the pointer to the tag, so `vsnprintf` and
//! the function that calls it share one list.

use super::*;
use evocc_types::{ArrayBound, RecordField, TagDefinition, TagKind, VaListKind};

impl<'src, 'arena> Parser<'src, 'arena> {
    pub(super) fn va_list_is_array(&self) -> bool {
        self.target_layout.va_list_kind() == VaListKind::SysvArray
    }

    /// `struct __va_list_tag`, made on first use.
    fn va_list_tag_type(&mut self) -> TypeId {
        let tag = match self.va_list_tag {
            Some(tag) => tag,
            None => {
                let tag = self
                    .types
                    .declare_tag(TagKind::Struct, Some("__va_list_tag".to_owned()));
                let unsigned = self.intern(TypeKind::Int(IntRank::UInt), Qualifiers::default());
                let void = self.intern(TypeKind::Void, Qualifiers::default());
                let pointer = self.intern(TypeKind::Pointer(void), Qualifiers::default());
                let field = |name: &str, ty| RecordField {
                    name: Some(name.to_owned()),
                    ty,
                    layout: Default::default(),
                    bit_field: None,
                };
                self.types
                    .complete_tag(
                        tag,
                        TagDefinition::Struct(vec![
                            field("gp_offset", unsigned),
                            field("fp_offset", unsigned),
                            field("overflow_arg_area", pointer),
                            field("reg_save_area", pointer),
                        ]),
                    )
                    .expect("a fresh tag completes");
                self.va_list_tag = Some(tag);
                tag
            }
        };
        self.intern(TypeKind::Struct(tag), Qualifiers::default())
    }

    /// The type that a builtin type specifier names: `__builtin_va_list` is an
    /// array of one tag where the list is an array, and any other kind stays.
    pub(super) fn va_list_kind(&mut self, kind: TypeKind) -> TypeKind {
        if kind != TypeKind::BuiltinVaList || !self.va_list_is_array() {
            return kind;
        }
        let element = self.va_list_tag_type();
        TypeKind::Array {
            element,
            bound: ArrayBound::Fixed(1),
        }
    }

    /// The type of a parameter of type `va_list`.
    pub(super) fn va_list_pointer_kind(&mut self) -> TypeKind {
        TypeKind::Pointer(self.va_list_tag_type())
    }

    /// Whether `ty` is the array, or the pointer it decays to, that names a
    /// `va_list`.
    pub(super) fn is_array_va_list(&self, ty: TypeId) -> bool {
        let Some(tag) = self.va_list_tag else {
            return false;
        };
        let is_tag = |element: TypeId| {
            matches!(
                self.types.get(element).map(|element| &element.kind),
                Some(TypeKind::Struct(found)) if *found == tag
            )
        };
        match self.types.get(ty).map(|ty| &ty.kind) {
            Some(TypeKind::Array { element, .. } | TypeKind::Pointer(element)) => is_tag(*element),
            _ => false,
        }
    }
}
