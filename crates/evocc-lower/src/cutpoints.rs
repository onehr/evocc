//! The entry and the loop heads of a lowered function.
//!
//! The lowering knows what each block parameter holds, so it records that
//! while it builds the block. The driver prints the record as the untrusted
//! cutpoint proposal of `evo prove` and the checker decides.

use super::*;

/// What a block parameter holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParameterKey {
    /// The value of a local variable or parameter of the source function.
    Local(SymbolId),
    /// The memory token.
    Memory,
    /// The world token.
    World,
    /// Any other value. A function in the profile `core-v1` has none.
    Other,
}

/// A block of a lowered function: its entry or the head of a loop.
#[derive(Debug, Clone, PartialEq)]
pub struct Cutpoint {
    /// The span of the loop statement. `None` for the entry.
    pub loop_span: Option<SourceSpan>,
    /// The id of the block in the module.
    pub block: u32,
    /// The value id and the key of each block parameter, in parameter order.
    pub parameters: Vec<(u32, ParameterKey)>,
}

/// What the lowering keeps beside the module.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Keep {
    pub origins: bool,
    pub cutpoints: bool,
}

impl Keep {
    pub(super) const NOTHING: Self = Self {
        origins: false,
        cutpoints: false,
    };
    pub(super) const ORIGINS: Self = Self {
        origins: true,
        ..Self::NOTHING
    };
    pub(super) const CUTPOINTS: Self = Self {
        cutpoints: true,
        ..Self::NOTHING
    };

    pub(super) fn any(self) -> bool {
        self.origins || self.cutpoints
    }
}

impl SourceLocations {
    /// The entry, then the loop heads in lowering order. The entry has no loop
    /// span. A loop that the lowering removed has no head. Empty if the
    /// lowering did not keep the cutpoints.
    pub fn cutpoints(&self, function: &str) -> &[Cutpoint] {
        self.cutpoints.get(function).map_or(&[], Vec::as_slice)
    }
}

/// The records of one function, before its values get their final numbers.
pub(super) struct Records {
    values: Option<BTreeMap<u32, SourceSpan>>,
    cutpoints: Option<Vec<Cutpoint>>,
}

impl Records {
    /// Follow `renumber_function`: `value_map` gives the final value ids.
    pub(super) fn keep(
        self,
        locations: &mut Option<SourceLocations>,
        function: &str,
        span: SourceSpan,
        value_map: &HashMap<u32, u32>,
    ) {
        let Some(locations) = locations else {
            return;
        };
        if let Some(values) = self.values {
            let values = values
                .into_iter()
                .filter_map(|(id, span)| value_map.get(&id).map(|new| (*new, span)))
                .collect();
            locations
                .functions
                .insert(function.to_owned(), (span, values));
        }
        if let Some(cutpoints) = self.cutpoints {
            let renumber = |mut cutpoint: Cutpoint| {
                for (value, _) in &mut cutpoint.parameters {
                    *value = *value_map.get(value)?;
                }
                Some(cutpoint)
            };
            let cutpoints = cutpoints.into_iter().filter_map(renumber).collect();
            locations.cutpoints.insert(function.to_owned(), cutpoints);
        }
    }
}

impl FunctionLowerer<'_> {
    /// Start the records that `locations` asks for. The cutpoints of an
    /// optimized function are not kept: its passes change the block parameters.
    pub(super) fn begin_records(&mut self, locations: &Option<SourceLocations>) {
        let keep = locations.as_ref().map_or(Keep::NOTHING, |l| l.keep);
        self.source_values = keep.origins.then(BTreeMap::new);
        self.loop_heads = (keep.cutpoints && !self.optimize).then(Vec::new);
    }

    /// `new_block_from` calls this with the header block of a loop. The span
    /// of the loop statement is the current source span.
    pub(super) fn note_loop_head(&mut self, block: BlockId) {
        let span = self.source_span;
        if let Some(heads) = &mut self.loop_heads {
            heads.push((block, span));
        }
    }

    /// Take the records. Call this before `finish_blocks`, which consumes the
    /// keys of the block parameters.
    pub(super) fn take_records(&mut self) -> Records {
        let heads = self.loop_heads.take();
        let cutpoint = |span: Option<SourceSpan>, position: usize| Cutpoint {
            loop_span: span,
            // The final id of a block is its position.
            block: position as u32,
            parameters: self.blocks[position]
                .args
                .iter()
                .map(|(key, argument)| (argument.value.id, parameter_key(*key)))
                .collect(),
        };
        // A loop whose header was unreachable has no block any more.
        let cutpoints = heads.map(|heads| {
            let loops = heads.into_iter().filter_map(|(id, span)| {
                let position = self.blocks.iter().position(|block| block.id == id)?;
                Some(cutpoint(Some(span), position))
            });
            std::iter::once(cutpoint(None, 0)).chain(loops).collect()
        });
        Records {
            values: self.source_values.take(),
            cutpoints,
        }
    }
}

fn parameter_key(key: EnvKey) -> ParameterKey {
    match key {
        EnvKey::Local(symbol) => ParameterKey::Local(symbol),
        EnvKey::Memory => ParameterKey::Memory,
        EnvKey::World => ParameterKey::World,
        _ => ParameterKey::Other,
    }
}
