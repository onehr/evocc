//! The untrusted cutpoint proposal of a proof-required entry
//! (`spec/verification.md`, Section 2.3).
//!
//! The checker needs a row for the entry and for the head of each loop: the
//! source site, the label of the EvoIR block, the locals in scope, and the
//! links from the block parameters to the source locals. The lowering knows
//! the block and the key of each block parameter, and keeps them
//! (`SourceLocations::cutpoints`). This module numbers the sites as
//! `Core.Symbolic.sourceSites` does, over the tree that `core_export` exports,
//! and prints the rows. It decides nothing. A row that it cannot print is
//! missing, and the checker rejects the proposal.

use std::collections::BTreeSet;

use evocc_chir::core_profile::inspect_core;
use evocc_chir::initializer::InitAction;
use evocc_chir::{
    AssignmentOp, BinaryOp, CHirBlockItem, CHirDecl, CHirExpr, CHirForInit, CHirStmt, CHirUnit,
    FunctionDecl, ParameterSyntax, SymbolId,
};
use evocc_common::SourceSpan;
use evocc_lower::{Cutpoint, ParameterKey, SourceLocations};
use evocc_types::{TargetDataLayout, TypeId};

use crate::core_export::qualified_name;

/// The budget of every proposal, from 1 to 4096 (`readCutpoints`). A check uses
/// only the budget that it needs and takes the same time with more. The largest
/// pilot entry needs 118, and 1024 leaves eight times as much.
const BUDGET: u32 = 1024;

/// A local variable of the source function that is in scope.
#[derive(Clone)]
struct Local {
    symbol: SymbolId,
    ty: &'static str,
    constant: bool,
    initialized: bool,
}

/// The head of a loop in the source tree.
struct LoopHead {
    span: SourceSpan,
    site: usize,
    /// The locals in scope, the innermost first, as the Lean store lists them.
    shape: Vec<Local>,
}

/// The walk over the body of one function. It numbers the sites in the order
/// of `sourceSites`: each statement, and the test of each `while` and `for`.
struct Walk<'u, 'a> {
    unit: &'u CHirUnit<'a>,
    site: usize,
    /// The locals in scope, the innermost last. The parameters come first, in
    /// reverse order, so that the reverse of this list is the Lean store.
    scope: Vec<Local>,
    heads: Vec<LoopHead>,
}

impl Walk<'_, '_> {
    fn shape(&self) -> Vec<Local> {
        self.scope.iter().rev().cloned().collect()
    }

    fn flags(&self) -> Vec<bool> {
        self.scope.iter().map(|local| local.initialized).collect()
    }

    fn restore(&mut self, flags: &[bool]) {
        for (local, flag) in self.scope.iter_mut().zip(flags) {
            local.initialized = *flag;
        }
    }

    /// Mark the locals that evaluating `expression` always initializes.
    fn assign(&mut self, expression: &CHirExpr<'_>) {
        let mut found = BTreeSet::new();
        defined(expression, &mut found);
        for local in &mut self.scope {
            local.initialized |= found.contains(&local.symbol);
        }
    }

    fn push(&mut self, symbol: SymbolId, ty: TypeId, initialized: bool) -> Option<()> {
        let (ty, constant) = qualified_name(self.unit, ty)?;
        self.scope.push(Local {
            symbol,
            ty,
            constant,
            initialized,
        });
        Some(())
    }

    fn declare(&mut self, declaration: &CHirDecl<'_>) -> Option<()> {
        let CHirDecl::Object(object) = declaration else {
            return None;
        };
        if let Some(initializer) = &object.initializer {
            for action in initializer.plan().actions() {
                if let InitAction::StoreScalar { value, .. } = action {
                    self.assign(value);
                }
            }
        }
        self.push(object.symbol, object.ty, object.initializer.is_some())
    }

    fn head(&mut self, span: SourceSpan, site: usize) {
        let shape = self.shape();
        self.heads.push(LoopHead { span, site, shape });
    }

    /// Walk `statement`. The result says whether control can reach its end.
    /// Like the profile check, a loop keeps only the initialization that holds
    /// before its body.
    fn statement(&mut self, statement: &CHirStmt<'_>) -> Option<bool> {
        self.site += 1;
        Some(match statement {
            CHirStmt::Compound(items, _, _) => {
                let depth = self.scope.len();
                let mut reaches = true;
                for item in items {
                    match item {
                        CHirBlockItem::Declaration(declaration) => self.declare(declaration)?,
                        CHirBlockItem::Statement(inner) => reaches &= self.statement(inner)?,
                    }
                }
                self.scope.truncate(depth);
                reaches
            }
            CHirStmt::If(condition, yes, no, _) => {
                self.assign(condition);
                let before = self.flags();
                let yes_reaches = self.statement(yes)?;
                let after_yes = self.flags();
                self.restore(&before);
                let no_reaches = match no {
                    Some(no) => self.statement(no)?,
                    None => true,
                };
                match (yes_reaches, no_reaches) {
                    (true, true) => {
                        let now = self.flags();
                        let both = now.iter().zip(&after_yes).map(|(a, b)| *a && *b);
                        self.restore(&both.collect::<Vec<_>>());
                    }
                    (true, false) => self.restore(&after_yes),
                    _ => {}
                }
                yes_reaches || no_reaches
            }
            CHirStmt::While(condition, body, span) => {
                let test = self.site;
                self.site += 1;
                self.head(*span, test);
                self.assign(condition);
                let saved = self.flags();
                self.statement(body)?;
                self.restore(&saved);
                true
            }
            CHirStmt::DoWhile(body, _, span) => {
                // The head is the body, which is the next site.
                self.head(*span, self.site);
                let saved = self.flags();
                self.statement(body)?;
                self.restore(&saved);
                true
            }
            CHirStmt::For(init, condition, _, body, span) => {
                let depth = self.scope.len();
                match init {
                    CHirForInit::Empty => {}
                    CHirForInit::Expression(expression) => self.assign(expression),
                    CHirForInit::Declaration(declarations) => {
                        for declaration in declarations {
                            self.declare(declaration)?;
                        }
                    }
                }
                let test = self.site;
                self.site += 1;
                self.head(*span, test);
                if let Some(condition) = condition {
                    self.assign(condition);
                }
                let saved = self.flags();
                self.statement(body)?;
                self.restore(&saved);
                self.scope.truncate(depth);
                true
            }
            CHirStmt::Expr(expression, _) => {
                self.assign(expression);
                true
            }
            CHirStmt::Return(..) | CHirStmt::Break(_) | CHirStmt::Continue(_) => false,
            _ => true,
        })
    }
}

/// Add to `found` the locals that evaluating `expression` always initializes.
fn defined(expression: &CHirExpr<'_>, found: &mut BTreeSet<SymbolId>) {
    match expression {
        CHirExpr::Assign {
            op, place, value, ..
        } => {
            defined(value, found);
            if matches!(op, AssignmentOp::Simple) {
                found.insert(place.symbol());
            }
        }
        CHirExpr::Unary(_, operand, _) | CHirExpr::Cast(_, operand, _) => defined(operand, found),
        CHirExpr::Binary(BinaryOp::And | BinaryOp::Or, left, _, _) => defined(left, found),
        CHirExpr::Binary(_, left, right, _) | CHirExpr::Comma(left, right, _) => {
            defined(left, found);
            defined(right, found);
        }
        CHirExpr::Ternary(condition, yes, no, _) => {
            defined(condition, found);
            let (mut left, mut right) = (BTreeSet::new(), BTreeSet::new());
            defined(yes, &mut left);
            defined(no, &mut right);
            found.extend(left.intersection(&right));
        }
        CHirExpr::Call(_, arguments, _) => {
            for argument in arguments {
                defined(argument, found);
            }
        }
        _ => {}
    }
}

fn list(items: impl Iterator<Item = String>) -> String {
    items.collect::<Vec<_>>().join(",")
}

/// One row. A link needs an initialized source local: the checker reads its
/// value. `tokens` says whether the plan has the version with tokens.
fn row(site: usize, cutpoint: &Cutpoint, shape: &[Local], tokens: bool) -> String {
    let label = match cutpoint.block {
        0 => "entry".to_owned(),
        block => format!("b{block}"),
    };
    let locals = list(shape.iter().map(|local| {
        let (symbol, ty) = (local.symbol.raw(), local.ty);
        let (constant, initialized) = (local.constant, local.initialized);
        format!("[{symbol},\"{ty}\",{constant},{initialized}]")
    }));
    // The checker lists the parameters from the last to the first.
    let mut links = Vec::new();
    let mut held = Vec::new();
    for (value, key) in cutpoint.parameters.iter().rev() {
        match key {
            ParameterKey::Local(symbol) => {
                let local = shape
                    .iter()
                    .find(|local| local.symbol == *symbol && local.initialized);
                if let Some(local) = local {
                    links.push(format!("[{value},{},\"{}\"]", symbol.raw(), local.ty));
                }
            }
            ParameterKey::Memory => held.push(format!("[{value},\"mem\"]")),
            ParameterKey::World => held.push(format!("[{value},\"world\"]")),
            ParameterKey::Other => {}
        }
    }
    let links = links.join(",");
    let held = if tokens {
        format!(",[{}]", held.join(","))
    } else {
        String::new()
    };
    format!("[{site},\"{label}\",[{locals}],[{links}]{held}]")
}

/// The plan of one function with a loop head: the text. The entry row comes
/// first. A loop without a head in the lowering has no row.
fn plan(
    unit: &CHirUnit<'_>,
    function: &FunctionDecl<'_>,
    cutpoints: &[Cutpoint],
) -> Option<String> {
    let ParameterSyntax::Prototype {
        parameters,
        variadic: false,
    } = &function.parameters
    else {
        return None;
    };
    let mut walk = Walk {
        unit,
        site: 0,
        scope: Vec::new(),
        heads: Vec::new(),
    };
    for parameter in parameters.iter().rev() {
        walk.push(parameter.symbol?, parameter.ty, true)?;
    }
    let entry_shape = walk.shape();
    walk.statement(function.body?)?;

    let tokens = cutpoints
        .iter()
        .flat_map(|cutpoint| &cutpoint.parameters)
        .any(|(_, key)| matches!(key, ParameterKey::Memory | ParameterKey::World));
    let mut rows = Vec::new();
    if let Some(entry) = cutpoints
        .iter()
        .find(|cutpoint| cutpoint.loop_span.is_none())
    {
        rows.push(row(0, entry, &entry_shape, tokens));
    }
    let mut used = vec![false; cutpoints.len()];
    for head in &walk.heads {
        let found = cutpoints.iter().enumerate().find(|(at, cutpoint)| {
            !used[*at] && cutpoint.loop_span.is_some_and(|span| span == head.span)
        });
        if let Some((at, cutpoint)) = found {
            used[at] = true;
            rows.push(row(head.site, cutpoint, &head.shape, tokens));
        }
    }
    let version = if tokens { "v2" } else { "v1" };
    let rows = rows.join(",\n  ");
    Some(format!(
        "[\"core-cutpoints-{version}\",{BUDGET},[\n  {rows}\n]]"
    ))
}

/// The proposal for `entry`, or `None` if the lowering kept no loop head in its
/// closure. The entry alone gets the plan of the entry. If a callee has a loop,
/// the proposal names the plan of each function with a loop by its symbol.
pub(crate) fn propose(
    unit: &CHirUnit<'_>,
    target: &TargetDataLayout,
    entry: &str,
    locations: &SourceLocations,
) -> Option<String> {
    let inventory = inspect_core(unit, target, &[entry]).ok()?;
    let mut plans = Vec::new();
    for function in &inventory.functions {
        let cutpoints = locations.cutpoints(&function.name);
        if cutpoints
            .iter()
            .all(|cutpoint| cutpoint.loop_span.is_none())
        {
            continue;
        }
        let definition = unit
            .declarations()
            .iter()
            .find_map(|declaration| match declaration {
                CHirDecl::Function(f) if f.symbol == function.symbol && f.body.is_some() => Some(f),
                _ => None,
            })?;
        plans.push((function, plan(unit, definition, cutpoints)?));
    }
    match plans.as_slice() {
        [] => None,
        [(function, plan)] if function.name == entry => Some(format!("{plan}\n")),
        _ => {
            let plans = plans.iter().map(|(function, plan)| {
                let plan = plan.replace('\n', "\n  ");
                format!("  [{},{plan}]", function.symbol.raw())
            });
            let plans = plans.collect::<Vec<_>>().join(",\n");
            Some(format!(
                "[\"core-call-cutpoints-v1\",{BUDGET},[\n{plans}\n]]\n"
            ))
        }
    }
}
