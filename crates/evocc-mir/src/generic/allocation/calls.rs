use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn pin_call<I, C, A>(
    target: &A,
    insts: &mut Vec<I>,
    args: &[VirtualReg<C>],
    results: &[VirtualReg<C>],
    next: &mut u32,
    pins: &mut BTreeMap<u32, u8>,
    outgoing_slots: &mut u32,
    indirect_result: bool,
    placements: &[ArgumentPlacement],
) -> Result<CallCopies<C>, String>
where
    C: AllocClass,
    I: AllocInst<Reg = VirtualReg<C>>,
    A: AllocationTarget<C, I>,
{
    // Section 6 (revision 0.18): with the marker, the call's last argument is
    // the destination of a record result and uses its indirect-result location.
    let indirect = indirect_result.then(|| args.len().saturating_sub(1));
    let mut moved = Vec::new();
    let mut preparation = Vec::new();
    let mut stack_classes = Vec::new();
    let mut cursor = ArgumentCursor::new(target.abi().argument_banks);
    for (position, arg) in args.iter().enumerate() {
        if indirect == Some(position) {
            let outgoing = fresh(next, arg.class);
            pins.insert(outgoing.id, target.abi().require_indirect_result()?);
            preparation.push((I::copy(outgoing, *arg), false));
            moved.push(outgoing);
            continue;
        }
        // Stack slots are assigned in argument order at increasing addresses
        // from the caller's stack pointer at the call.
        let placement = placements.iter().find(|item| item.argument() == position);
        let location = if let Some(placement) = placement {
            Err(placement.place(
                &mut cursor,
                arg.class.spill_words(),
                target.abi().stack_slot_bytes,
            )?)
        } else {
            cursor.place_checked(usize::from(arg.class.bank()), arg.class.spill_words())?
        };
        if let Err(slot) = location {
            let store = if let Some(ArgumentPlacement::Memory { size, .. }) = placement {
                I::outgoing_copy_inst(*arg, slot, *size)?
            } else {
                I::outgoing_arg(*arg, slot)
            };
            preparation.push((store, true));
            stack_classes.push(arg.class);
            *outgoing_slots = (*outgoing_slots).max(cursor.stack_words());
            continue;
        }
        let outgoing = fresh(next, arg.class);
        pins.insert(outgoing.id, location.unwrap());
        preparation.push((I::copy(outgoing, *arg), false));
        moved.push(outgoing);
    }
    let pinned: BTreeSet<_> = moved.iter().map(|reg| pins[&reg.id]).collect();
    let saturated = stack_classes.iter().any(|class| {
        let candidates = target.candidates(*class, false);
        !candidates.is_empty() && candidates.iter().all(|number| pinned.contains(number))
    });
    if saturated || !placements.is_empty() {
        // A late outgoing reload needs a register before the call consumes
        // its fixed operands. Store the already-evaluated stack arguments
        // before occupying the entire pool with argument pins. Both internal
        // orders and all ABI offsets remain unchanged.
        let (stores, copies): (Vec<_>, Vec<_>) =
            preparation.into_iter().partition(|(_, stack)| *stack);
        insts.extend(stores.into_iter().chain(copies).map(|(inst, _)| inst));
    } else {
        insts.extend(preparation.into_iter().map(|(inst, _)| inst));
    }
    let mut outputs = Vec::new();
    let mut cursor = ArgumentCursor::new(target.abi().result_banks);
    for result in results {
        let incoming = fresh(next, result.class);
        pins.insert(
            incoming.id,
            target
                .abi()
                .result_register(place(&mut cursor, result.class))?,
        );
        outputs.push((incoming, *result));
    }
    Ok((moved, outputs))
}

pub(super) fn pin_entry<I, T, C, A>(
    target: &A,
    block: &MachineBlock<I, T, C>,
    insts: &mut Vec<I>,
    next: &mut u32,
    pins: &mut BTreeMap<u32, u8>,
) -> Result<(), String>
where
    C: AllocClass,
    I: AllocInst<Reg = VirtualReg<C>>,
    A: AllocationTarget<C, I>,
{
    let mut cursor = ArgumentCursor::new(target.abi().argument_banks);
    let first = block.insts.first();
    let placements = first
        .and_then(AllocInst::argument_placements)
        .unwrap_or(&[]);
    let indirect = first
        .is_some_and(AllocInst::is_indirect_result)
        .then(|| block.args.len().saturating_sub(1));
    for (position, parameter) in block.args.iter().enumerate() {
        let placement = placements.iter().find(|item| item.argument() == position);
        let location = if indirect == Some(position) {
            Ok(target.abi().require_indirect_result()?)
        } else if let Some(placement) = placement {
            Err(placement.place(
                &mut cursor,
                parameter.class.spill_words(),
                target.abi().stack_slot_bytes,
            )?)
        } else {
            cursor.place_checked(
                usize::from(parameter.class.bank()),
                parameter.class.spill_words(),
            )?
        };
        match location {
            Err(slot) => insts.push(
                if matches!(placement, Some(ArgumentPlacement::Memory { .. })) {
                    I::incoming_address_inst(*parameter, slot)?
                } else {
                    I::incoming_arg(*parameter, slot)
                },
            ),
            Ok(number) => {
                let incoming = fresh(next, parameter.class);
                pins.insert(incoming.id, number);
                insts.push(I::copy(*parameter, incoming));
            }
        }
    }
    Ok(())
}

pub fn validate_argument_placements<I, T, C>(
    function: &MachineFunction<I, T, C>,
) -> Result<(), String>
where
    C: AllocClass,
    I: AllocInst<Reg = VirtualReg<C>>,
{
    let mut has_placement = false;
    let mut has_indirect = false;
    for (block_index, block) in function.blocks.iter().enumerate() {
        for (index, inst) in block.insts.iter().enumerate() {
            if inst.incoming_address().is_some() || inst.outgoing_copy().is_some() {
                return Err("by-value stack transport exists only after allocation".into());
            }
            has_indirect |= inst.is_indirect_result();
            if let Some(items) = inst.argument_placements() {
                has_placement = true;
                let args = if block_index == 0 && index == 0 {
                    block.args.as_slice()
                } else {
                    block
                        .insts
                        .get(index + 1)
                        .and_then(AllocInst::call_operands)
                        .ok_or("argument placement must immediately precede a call")?
                        .0
                };
                ArgumentPlacement::validate_list(items, args.len())?;
                if items
                    .iter()
                    .any(|item| args[item.argument()].class.is_flags())
                {
                    return Err("argument placement cannot name flags".into());
                }
            }
        }
    }
    if has_placement && has_indirect {
        return Err("argument placement cannot combine with an indirect-result marker".into());
    }
    Ok(())
}
