//! Pre-batch event-group LKI snapshots for live members of pending triggers and
//! stack triggered abilities that leave their zone before resolution
//! (CR 608.2h, 400.7, 400.7e; #1398 item 18).
//!
//! Cost: [`group_watching`] is called only when a batch has a `ZoneMove` and
//! either the stack is non-empty or a pending trigger exists, and returns
//! `false` immediately unless some pending row has `group_at != 0` or some
//! stack triggered ability holds a group handle in `choices`.

use gx_state::event::emit::{
    Regions, TRIG_LKI_WORDS, ability_group, bytes_to_words, group_lki_cause, lki_to_bytes,
};
use gx_state::event::{EmitStore, Event, EventKind as K, emit, stack_word};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::{Lki, Slot};
use gx_state::zone;

use super::pending::{LkiWords, used_pending};
use super::target::Packed;
use super::{canon_chars, is_object_move, slot_kicks};
use crate::act::ActError;
use crate::replace::ReplError;

/// Maximum event-group member snapshots captured in one batch; past this is a
/// capacity stall ([`ReplError::Staging`]), never a silent drop.
pub(super) const MAX_GROUP_SNAPS: usize = 64;

/// Holder of an event-group `targets` run awaiting a `GroupLki` capture.
#[derive(Clone, Copy, PartialEq, Eq)]
enum GroupHolder {
    Pending(u16),
    Stack(u32),
}

/// One departing live event-group member paired with its holder and staged
/// `Lki` image words (CR 608.2h; the words carry its facts word with it,
/// D-ARCH1).
#[derive(Clone, Copy)]
pub(in crate::act) struct GroupSnap {
    holder: GroupHolder,
    old: u32,
    lki_words: LkiWords,
    /// Whether the words carry the member's facts word (D-ARCH1).
    facts: bool,
    /// Whether the member is a spell that an ability of the program copies:
    /// its row keeps the spell's image too (CR 608.2h, 707.10).
    spell: bool,
}

impl GroupSnap {
    pub(super) const ZERO: Self = Self {
        holder: GroupHolder::Pending(0),
        old: 0,
        lki_words: [0; TRIG_LKI_WORDS + gx_state::facts::WORDS],
        facts: false,
        spell: false,
    };
}

/// Whether `group_at`'s `targets` run contains live `ObjRef` `obj`.
#[inline]
fn group_has_live(targets: &[ObjRef], group_at: u16, obj: ObjRef) -> bool {
    if obj.incarnation == 0 {
        return false;
    }
    let Some((first, count)) = stack_word::run(group_at) else {
        return false;
    };
    targets
        .get(first..first + count)
        .is_some_and(|run| run.contains(&obj))
}

/// Reports `(pending_has_group, stack_has_group)` for the current store state.
fn group_holders<B: ?Sized>(r: &Regions<'_, B>, stack: &[u16], pending_any: bool) -> (bool, bool) {
    let pend = pending_any
        && used_pending(r.pending_free, r.pending.len())
            .any(|row| r.pending.get(row).is_some_and(|p| p.group_at != 0));
    let stk = !stack.is_empty()
        && stack.iter().any(|&slot| {
            let si = usize::from(slot);
            r.slots
                .get(si)
                .is_some_and(|s| s.stack_source != 0 && s.choice_at != 0)
                && ability_group(r.slots, r.choices, si).is_some()
        });
    (pend, stk)
}

/// Whether any pending trigger or stack triggered ability holds an event group.
pub(super) fn has_any_group<B: ?Sized>(
    r: &Regions<'_, B>,
    stack: &[u16],
    pending_any: bool,
) -> bool {
    let (pend, stk) = group_holders(r, stack, pending_any);
    pend || stk
}

/// Whether `ev` counters an ability (CR 701.6a, 113.9). No other way off the stack is read
/// afterwards: one that resolves is on top, so nothing that waits is about it, and one that
/// ceases to exist left with its controller or with the whole stack (CR 800.4a, 725.1b).
#[inline]
pub(super) fn counters_ability(ev: &Event) -> bool {
    ev.event_kind() == Some(K::PopStack)
        && ev.a != 0
        && ev.cause == zone::Cause::Counter as u8
        // Engine point (CR 608.2h, 118.12a; wrong): nothing is known of it afterwards.
        && !gx_state::mutant::on("gone-ability-unknown")
}

/// Whether any `ZoneMove` or [countered ability](counters_ability) in `rows` is a live member
/// (`incarnation != 0`) of a pending trigger's or stack triggered ability's event group.
#[cold]
#[inline(never)]
pub(super) fn group_watching<B: ?Sized>(
    r: &Regions<'_, B>,
    stack: &[u16],
    pending_any: bool,
    rows: &[Event],
) -> bool {
    let (pend, stk) = group_holders(r, stack, pending_any);
    if !pend && !stk {
        return false;
    }
    rows.iter().any(|ev| {
        if !is_object_move(ev) && !counters_ability(ev) {
            return false;
        }
        let obj = ObjRef::from_u32(ev.a);
        (pend
            && used_pending(r.pending_free, r.pending.len()).any(|row| {
                r.pending
                    .get(row)
                    .is_some_and(|p| p.group_at != 0 && group_has_live(r.targets, p.group_at, obj))
            }))
            || (stk
                && stack.iter().any(|&slot| {
                    ability_group(r.slots, r.choices, usize::from(slot))
                        .is_some_and(|(group_at, _)| group_has_live(r.targets, group_at, obj))
                }))
    })
}

/// Builds the staged `Lki` image words of departing event-group member
/// `src_slot` before `ZoneMove` `ev` runs, with canonical `chars` bytes and
/// `new_ref = 0` so a forward trigger never tracks the member into its new
/// public zone (CR 400.7e, 608.2h, 702.33d), and its facts word when it has one
/// (D-ARCH1).
pub(super) fn pack_group_lki(
    ev: &Event,
    src_slot: &Slot,
    raw: &[u8],
    host: u32,
    controller: u8,
    facts: u64,
) -> (LkiWords, bool) {
    let mut rec = Lki::ZERO;
    rec.old = ev.a;
    rec.from = src_slot.zone;
    rec.to = if is_object_move(ev) {
        zone::unpack_dest(ev.c()).0
    } else {
        zone::NONE
    };
    // CR 400.7e: forward-trigger group members departing after the trigger
    // event must NOT track into their new public zone.
    rec.new_ref = ObjRef::NONE.to_u32();
    rec.bits_owner = src_slot.bits_owner;
    rec.attached = host;
    rec.chars_copy.copy_from_slice(raw);
    canon_chars(&mut rec.chars_copy, slot_kicks(src_slot));
    rec.set_controller(controller);
    let mut words = [0u16; TRIG_LKI_WORDS + gx_state::facts::WORDS];
    bytes_to_words(&lki_to_bytes(&rec), &mut words);
    words[TRIG_LKI_WORDS..].copy_from_slice(&gx_state::facts::to_words(facts));
    (words, facts != 0)
}

fn push_snap(
    out: &mut [GroupSnap; MAX_GROUP_SNAPS],
    n: &mut usize,
    holder: GroupHolder,
    old: u32,
    lki_words: LkiWords,
    facts: bool,
    spell: bool,
) -> Result<(), ReplError> {
    if out
        .get(..*n)
        .is_some_and(|s| s.iter().any(|x| x.holder == holder && x.old == old))
    {
        return Ok(());
    }
    let dst = out.get_mut(*n).ok_or(ReplError::Staging)?;
    *dst = GroupSnap {
        holder,
        old,
        lki_words,
        facts,
        spell,
    };
    *n += 1;
    Ok(())
}

/// Appends `GroupSnap` entries for every pending trigger and stack triggered
/// ability whose event group contains live moving object `ev.a`. Past
/// `MAX_GROUP_SNAPS` returns `Err(ReplError::Staging)`.
pub(super) fn record_group<B: ?Sized>(
    r: &Regions<'_, B>,
    stack: &[u16],
    (pending_any, copies_spells): (bool, bool),
    ev: &Event,
    p: &Packed<'_>,
    out: &mut [GroupSnap; MAX_GROUP_SNAPS],
    n: &mut usize,
) -> Result<(), ReplError> {
    let obj = ObjRef::from_u32(ev.a);
    // A spell on the stack, in a program that copies one: one test, no walk.
    let spell = copies_spells && p.slot.stack_source == 0 && p.slot.zone == zone::stack(r.n);
    let mut packed: Option<(LkiWords, bool)> = None;
    let mut get_words =
        || *packed.get_or_insert_with(|| pack_group_lki(ev, p.slot, p.raw, p.host, p.ctl, p.facts));

    if pending_any {
        for row in used_pending(r.pending_free, r.pending.len()) {
            if r.pending
                .get(row)
                .is_some_and(|p| p.group_at != 0 && group_has_live(r.targets, p.group_at, obj))
            {
                let (words, facts) = get_words();
                push_snap(
                    out,
                    n,
                    GroupHolder::Pending(row as u16),
                    ev.a,
                    words,
                    facts,
                    spell,
                )?;
            }
        }
    }
    for &ab_slot in stack {
        let si = usize::from(ab_slot);
        let Some((group_at, _)) = ability_group(r.slots, r.choices, si) else {
            continue;
        };
        if !group_has_live(r.targets, group_at, obj) {
            continue;
        }
        let Some(ab) = r.slots.get(si) else {
            continue;
        };
        let stack_obj = ObjRef {
            slot: ab_slot,
            incarnation: ab.incarnation,
        }
        .to_u32();
        let (words, facts) = get_words();
        push_snap(
            out,
            n,
            GroupHolder::Stack(stack_obj),
            ev.a,
            words,
            facts,
            spell,
        )?;
    }
    Ok(())
}

/// Emits `GroupLki` for every captured event-group snapshot inside the batch's
/// undo guard, after `snaps.stack` (a stack ability's source row and its group
/// word are separate storage, so the order only keeps the two event runs alike)
/// and before the batch's `ZoneMove` rows run.
pub(super) fn emit_group_snaps<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    groups: &[GroupSnap],
    batch: u16,
) -> Result<(), ActError> {
    for gs in groups {
        let cause = match gs.holder {
            GroupHolder::Pending(_) => group_lki_cause::PENDING,
            GroupHolder::Stack(_) => group_lki_cause::STACK,
        } | if gs.facts { group_lki_cause::FACTS } else { 0 }
            | if gs.spell { group_lki_cause::SPELL } else { 0 };
        let ev = match gs.holder {
            GroupHolder::Pending(row) => Event::new(K::GroupLki, batch)
                .with_cause(cause)
                .with_c(u32::from(row)),
            GroupHolder::Stack(stack_obj) => Event::new(K::GroupLki, batch)
                .with_cause(cause)
                .with_b(stack_obj),
        };
        let n = TRIG_LKI_WORDS + if gs.facts { gx_state::facts::WORDS } else { 0 };
        let words = gs.lki_words.get(..n).unwrap_or(&gs.lki_words);
        emit::<J, L, G>(g, d, log, &ev, words).map_err(|err| ActError::Emit { row: 0, err })?;
    }
    Ok(())
}
