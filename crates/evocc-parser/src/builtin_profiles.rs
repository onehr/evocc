//! Parser builtin profiles.

use super::*;

impl<'src, 'arena> Parser<'src, 'arena> {
    pub(super) fn x87_storage_type(&self, ty: TypeId) -> bool {
        match self.types.get(ty).map(|ty| &ty.kind) {
            Some(TypeKind::Float(kind)) => self.target_layout.float_format(*kind) == FloatKind::X87,
            Some(TypeKind::Complex(base)) => {
                self.target_layout.complex_format(*base) == ComplexBase::CX87
            }
            _ => false,
        }
    }

    fn x87_call_type(&self, ty: TypeId) -> bool {
        match self.types.get(ty).map(|ty| &ty.kind) {
            Some(TypeKind::Pointer(pointee)) => self.x87_call_type(*pointee),
            Some(TypeKind::Function {
                return_type,
                parameters,
            }) => {
                self.x87_storage_type(*return_type)
                    || matches!(parameters, FunctionParameters::Prototype { types, .. }
                        if types.iter().any(|ty| self.x87_storage_type(*ty)))
            }
            _ => false,
        }
    }

    fn x87_value_expression(&self, expression: &CHirExpr<'_>) -> bool {
        match self.expression_type(expression).map(|inferred| inferred.ty) {
            Some(InferredType::Real(kind)) => {
                self.target_layout.float_format(kind) == FloatKind::X87
            }
            Some(InferredType::Complex(base)) => {
                self.target_layout.complex_format(base) == ComplexBase::CX87
            }
            Some(InferredType::Canonical(ty)) => self.x87_storage_type(ty),
            _ => false,
        }
    }

    fn x87_expression_use<'a>(
        &self,
        expression: &'a CHirExpr<'a>,
        addressed: &mut HashSet<*const CHirExpr<'a>>,
    ) -> Option<SourceSpan> {
        if let CHirExpr::Unary(UnaryOp::AddrOf, operand, _) = expression {
            addressed.insert(*operand as *const _);
        }
        if let CHirExpr::CompoundLit(_, initializer, _) = expression {
            if let Some(span) = self.x87_initializer_refusal(initializer.plan()) {
                return Some(span);
            }
        }
        if self.x87_value_expression(expression) && !addressed.contains(&(expression as *const _)) {
            return Some(expression.span());
        }
        if let CHirExpr::Call(callee, _, span) = expression {
            let ty = match self.expression_type(callee)?.ty {
                InferredType::Canonical(ty) => ty,
                InferredType::Pointer(pointer) => pointer.pointee,
                _ => return None,
            };
            if self.x87_call_type(ty) {
                return Some(*span);
            }
        }
        None
    }

    /// An explicit cast. GCC spells the double limits of `<float.h>` as
    /// `((double)2.2e-16L)`, so the cast of an x87 literal to `float` or
    /// `double` is a constant of that type: the literal rounds to the x87
    /// format first, then to the target.
    pub(super) fn cast_expression(
        &mut self,
        target: TypeId,
        operand: &'arena CHirExpr<'arena>,
        span: SourceSpan,
    ) -> &'arena CHirExpr<'arena> {
        let narrowed = match (operand, self.types.get(target).map(|ty| &ty.kind)) {
            (CHirExpr::FloatLit(literal, _), Some(TypeKind::Float(kind))) => literal
                .value
                .real()
                .filter(|value| value.kind() == FloatKind::X87)
                .zip(match kind {
                    FloatKind::F32 => Some(FloatSuffix::F),
                    FloatKind::F64 => Some(FloatSuffix::None),
                    _ => None,
                })
                .and_then(|(value, suffix)| {
                    let converted = value.convert(self.target_layout.float_format(*kind))?;
                    Some(FloatLit {
                        value: evocc_chir::FloatConstant::Real(converted),
                        suffix,
                    })
                }),
            _ => None,
        };
        self.alloc_node(match narrowed {
            Some(literal) => CHirExpr::FloatLit(literal, span),
            None => CHirExpr::Cast(target, operand, span),
        })
    }

    pub(super) fn x87_expression_refusal(&self, expression: &CHirExpr<'_>) -> Option<SourceSpan> {
        if self.target_layout.float_format(FloatKind::F128) != FloatKind::X87 {
            return None;
        }
        let mut addressed = HashSet::new();
        let mut refused = None;
        evocc_chir::inline::for_each_expression(expression, |expression| {
            refused = refused.or_else(|| self.x87_expression_use(expression, &mut addressed));
        });
        refused
    }

    pub(super) fn refuse_x87_values(&mut self, declarations: &[&'arena CHirDecl<'arena>]) {
        if self.target_layout.float_format(FloatKind::F128) != FloatKind::X87 {
            return;
        }
        for declaration in declarations {
            let function = match declaration {
                CHirDecl::Function(function) if function.body.is_some() => Some(function),
                _ => None,
            };
            let mut refused = function
                .filter(|f| self.x87_call_type(f.ty))
                .map(|f| f.span);
            let mut addressed = HashSet::new();
            let mut initializer_refusal = None;
            evocc_chir::inline::for_each_expression_in_declaration(
                declaration,
                |declaration| {
                    if let CHirDecl::Object(object) = declaration {
                        initializer_refusal = initializer_refusal.or_else(|| {
                            object
                                .initializer
                                .as_ref()
                                .and_then(|i| self.x87_initializer_refusal(i.plan()))
                        });
                    }
                },
                |expression| {
                    refused =
                        refused.or_else(|| self.x87_expression_use(expression, &mut addressed));
                },
            );
            let refused = refused.or(initializer_refusal);
            let Some(span) = refused else { continue };
            if let Some(function) = function {
                self.profile_refusals.push((
                    evocc_chir::ProfileRefusal {
                        function: function.symbol,
                        code: "E2970",
                        message: "x87-long-double-value-unsupported",
                        span,
                    },
                    self.diagnostics.len(),
                    None,
                ));
            } else {
                self.report("E2970", "x87-long-double-value-unsupported", span);
            }
        }
    }

    fn x87_initializer_refusal(&self, plan: &InitPlan<'_>) -> Option<SourceSpan> {
        plan.actions().iter().find_map(|action| match action {
            InitAction::StoreScalar {
                destination_type,
                value,
                ..
            } if self.x87_storage_type(*destination_type) => Some(value.span()),
            _ => None,
        })
    }

    pub(super) fn refuse_x87_constant(&mut self, expression: &CHirExpr<'_>) {
        if let Some(span) = self.x87_expression_refusal(expression) {
            self.report("E2970", "x87-long-double-value-unsupported", span);
        }
    }

    pub(super) fn normalize_x87_initializer(
        &mut self,
        target: TypeId,
        path: &SubobjectPath,
        value: &'arena CHirExpr<'arena>,
        actions: &mut Vec<InitAction<'arena>>,
    ) -> bool {
        if !self.x87_storage_type(target) {
            return false;
        }
        let zero = self
            .eval_integer_constant_expression(value)
            .is_ok_and(|v| v.raw_bits() == 0)
            || matches!(value, CHirExpr::FloatLit(literal, _) if literal.value.real().is_some_and(|v| v.bits() == 0));
        if zero
            && self
                .x87_expression_refusal(value)
                .is_none_or(|_| matches!(value, CHirExpr::FloatLit(..)))
        {
            actions.push(InitAction::zero_scalar(path.clone(), target));
        } else {
            actions.push(InitAction::store_scalar(
                path.clone(),
                target,
                value,
                value.span(),
            ));
        }
        true
    }
}

pub(super) fn legacy_atomic(
    name: &str,
) -> Option<(
    Option<evocc_chir::AtomicRmwOp>,
    evocc_chir::AtomicRmwReturn,
    evocc_chir::AtomicOrder,
)> {
    use evocc_chir::{AtomicOrder as O, AtomicRmwOp as R, AtomicRmwReturn as V};
    let name = name.strip_prefix("__sync_")?;
    let result = match name {
        "bool_compare_and_swap" => (Some(R::CompareExchange), V::Success, O::SeqCst),
        "val_compare_and_swap" => (Some(R::CompareExchange), V::Old, O::SeqCst),
        "lock_test_and_set" => (Some(R::Exchange), V::Old, O::Acquire),
        "lock_release" => (None, V::Old, O::Release),
        _ => {
            let (operation, result) = if let Some(op) = name.strip_prefix("fetch_and_") {
                (op, V::Old)
            } else {
                (name.strip_suffix("_and_fetch")?, V::New)
            };
            let operation = R::from_mnemonic(operation)?;
            if matches!(operation, R::Exchange | R::CompareExchange) {
                return None;
            }
            (Some(operation), result, O::SeqCst)
        }
    };
    Some(result)
}

pub(super) fn gnu_atomic(name: &str) -> Option<GnuAtomic> {
    use evocc_chir::{AtomicCopyOp as C, AtomicRmwOp as R, AtomicRmwReturn as V};
    let name = name.strip_prefix("__atomic_")?;
    Some(match name {
        "load" => GnuAtomic::Generic(C::Load),
        "store" => GnuAtomic::Generic(C::Store),
        "exchange" => GnuAtomic::Generic(C::Exchange),
        "compare_exchange" => GnuAtomic::Generic(C::CompareExchange),
        "exchange_n" => GnuAtomic::Update(R::Exchange, V::Old),
        "compare_exchange_n" => GnuAtomic::CompareExchange,
        "test_and_set" => GnuAtomic::TestAndSet,
        "clear" => GnuAtomic::Clear,
        "always_lock_free" => GnuAtomic::AlwaysLockFree,
        "is_lock_free" => GnuAtomic::IsLockFree,
        _ => {
            let (operation, result) = if let Some(op) = name.strip_prefix("fetch_") {
                (op, V::Old)
            } else {
                (name.strip_suffix("_fetch")?, V::New)
            };
            let operation = R::from_mnemonic(operation)
                .filter(|op| !matches!(op, R::Exchange | R::CompareExchange))?;
            GnuAtomic::Update(operation, result)
        }
    })
}

pub(super) fn clang_atomic(name: &str) -> Option<ClangAtomic> {
    use evocc_chir::AtomicRmwOp as R;
    Some(match name.strip_prefix("__c11_atomic_")? {
        "init" => ClangAtomic::Init,
        "load" => ClangAtomic::Load,
        "store" => ClangAtomic::Store,
        "exchange" => ClangAtomic::Exchange,
        "compare_exchange_strong" | "compare_exchange_weak" => ClangAtomic::CompareExchange,
        "fetch_add" => ClangAtomic::Fetch(R::Add),
        "fetch_sub" => ClangAtomic::Fetch(R::Sub),
        "fetch_and" => ClangAtomic::Fetch(R::And),
        "fetch_or" => ClangAtomic::Fetch(R::Or),
        "fetch_xor" => ClangAtomic::Fetch(R::Xor),
        "is_lock_free" => ClangAtomic::IsLockFree,
        _ => return None,
    })
}

/// The order a compare-exchange carries in EvoIR: its success order,
/// strengthened to acq_rel when a release success pairs with an acquiring
/// failure. Each half of an admitted pair is at most as strong as this order.
pub(super) fn merged_exchange_order(
    success: evocc_chir::AtomicOrder,
    failure: evocc_chir::AtomicOrder,
) -> evocc_chir::AtomicOrder {
    use evocc_chir::AtomicOrder as O;
    if success == O::Release && matches!(failure, O::Consume | O::Acquire) {
        O::AcqRel
    } else {
        success
    }
}

/// The order of a Clang compare-exchange. Apple clang admits a failure order
/// stronger than the success order. Such a failure order is consume or
/// acquire after a relaxed or consume success, or seq_cst, so it is at least
/// as strong as both halves; the other pairs merge as the GNU ones do.
pub(super) fn merged_clang_exchange_order(
    success: evocc_chir::AtomicOrder,
    failure: evocc_chir::AtomicOrder,
) -> evocc_chir::AtomicOrder {
    if failure as u8 > success as u8 {
        failure
    } else {
        merged_exchange_order(success, failure)
    }
}
