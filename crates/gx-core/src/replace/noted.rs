//! `gx-core::replace::noted`: what of a batch's damage was prevented, for "damage
//! is prevented" abilities (CR 615.13, 702.16e).
//!
//! Each prevention stages an `Act` of action `DAMAGE_PREVENTED` as the batch's last
//! row: its source, the amount, and which prevention it was
//! (`act_kind::prevented`). It is a row of the batch, so it outlives a player's
//! choice (CR 616.1). A static ability's and protection's is staged as it is applied.
//! A shield's use is a `ShieldUse` row, which can still grow while the batch is worked
//! out, so what shields prevented is staged from those rows once all is final
//! ([`shields`]).
//!
//! Cost: nothing is staged unless an ability hears it ([`listen`]), so any other game
//! has the rows and the saved states it always had. Phase 1 writes nothing to the
//! store, so the answer holds for the whole batch.

use super::{Event, K, PullCx, ReplEntry, ReplError, Rows, amount, result, source, then_from};
use gx_prog::spell::On;
use gx_state::event::emit::act_kind::{DAMAGE_PREVENTED, prevented};
use gx_state::event::{EmitStore, bucket};
use gx_state::zone::ZoneClass;
use gx_view::ce::part::Program;
use gx_view::derive::{Buffer, Source};
use gx_view::repl_index::{self, ReplIndex};
use gx_view::trig_index::{self, ABILITY_RECORD, TrigIndex, filter};

/// The damage of the batch before a prevention: its sum, and the row's source
/// and batch.
pub(super) type Before = (u32, u32, u16);

/// Whether an effect may change the damage of the batch and it is not known yet
/// whether an ability hears a prevention.
#[inline(always)]
pub(super) fn unknown(rows: &Rows<'_>, idx: &ReplIndex<'_>) -> bool {
    rows.heard.is_none() && idx.kinds() & K::DamageDealt.mask() != 0
}

/// Notes in `rows` whether an ability hears a prevention (CR 615.13).
#[cold]
#[inline(never)]
pub(super) fn listen<G: EmitStore + Source + ?Sized>(
    g: &G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows<'_>,
) -> Result<(), ReplError>
where
    G::Derived: Buffer,
{
    let idx = trig_index::pull(g, d, &pcx.prog, &mut pcx.work)?;
    rows.heard = Some(idx.kinds() & K::Act.mask() != 0 && hears(&idx, pcx.prog));
    Ok(())
}

/// Whether one of the abilities that wait for an `Act` waits for this one.
fn hears(idx: &TrigIndex<'_>, prog: &dyn Program) -> bool {
    // Engine point (CR 615.13): wrong, a prevention is written for any of them.
    if gx_state::mutant::on("prevention-written-for-any-act-listener") {
        return true;
    }
    let all = idx.bucket(bucket::id(K::Act, ZoneClass::Enter));
    crate::trigger::bits(&all).any(|i| {
        let e = idx.entry(i);
        e.subject_filter & filter::PROGRAM != 0
            && prog
                .trigger_by_routine(e.ability & !ABILITY_RECORD)
                .is_some_and(|t| t.on == On::DamagePrevented)
    })
}

/// [`listen`] when row `at` is damage and it is not known yet.
pub(super) fn listen_at<G: EmitStore + Source + ?Sized>(
    g: &G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    (rows, at): (&mut Rows<'_>, usize),
) -> Result<(), ReplError>
where
    G::Derived: Buffer,
{
    let damage = (rows.ev.get(at)).is_some_and(|r| r.kind == K::DamageDealt as u8);
    if damage && rows.heard.is_none() {
        listen(g, d, pcx, rows)?;
    }
    Ok(())
}

/// The damage before entry `e` applies to row `at`, when it prevents
/// (`prevented`), is no shield, whose use is counted at the end, and is heard.
#[inline(always)]
pub(super) fn before(rows: &Rows<'_>, at: usize, prevented: bool, e: &ReplEntry) -> Option<Before> {
    if !prevented || rows.heard != Some(true) {
        return None;
    }
    (e.shield == repl_index::NIL).then(|| damage(rows, at))
}

/// The damage staged now, with the source of row `at`.
#[cold]
#[inline(never)]
fn damage(rows: &Rows<'_>, at: usize) -> Before {
    let (src, batch) = (rows.rows().get(at)).map_or((0, 0), |r| (source(r).unwrap_or(0), r.batch));
    (sum(rows), src, batch)
}

fn sum(rows: &Rows<'_>) -> u32 {
    let dealt = |r: &&Event| r.event_kind() == Some(K::DamageDealt);
    let rows = rows.rows().iter().filter(dealt);
    rows.fold(0, |n, r| n.saturating_add(amount(r)))
}

/// Stages what entry `i` took from the damage `before` it was applied to row `at`, if any.
#[inline(always)]
pub(super) fn note(
    idx: &ReplIndex<'_>,
    rows: &mut Rows<'_>,
    before: Option<Before>,
    (at, i): (usize, usize),
) -> Result<(), ReplError> {
    before.map_or(Ok(()), |b| taken(idx, rows, b, (at, i)))
}

#[cold]
#[inline(never)]
fn taken(
    idx: &ReplIndex<'_>,
    rows: &mut Rows<'_>,
    (total, src, batch): Before,
    (at, i): (usize, usize),
) -> Result<(), ReplError> {
    let e = idx.entry(i);
    let n = if then_from::is_from(e.routine) {
        // The row stays until its rider reads it ([`super::rider::after`]).
        rows.rows().get(at).map_or(0, amount)
    } else {
        total.saturating_sub(sum(rows))
    };
    // Its place among the entries of its source, which stand together: the entries are numbered
    // anew when a player leaves while the batch waits.
    let own = |&j: &usize| idx.entry(j).source == e.source;
    // Engine point (CR 615.13, wrong): the entry's number of now is taken.
    let nth = if gx_state::mutant::on("prevented-by-entry-number") {
        i
    } else {
        (0..i).rev().take_while(own).count()
    };
    let id = prevented::effect(e.source as u16, nth as u32);
    stage(rows, (n, src, batch), id)
}

/// Damage row `at` is prevented by protection (CR 702.16e): it goes, and a
/// "damage is prevented" ability hears it.
#[cold]
#[inline(never)]
pub(super) fn protection(rows: &mut Rows<'_>, at: usize) -> Result<(), ReplError> {
    let ev = *rows.ev.get(at).ok_or(ReplError::Staging)?;
    rows.remove(at);
    if rows.heard != Some(true) {
        return Ok(());
    }
    let what = (amount(&ev), source(&ev).unwrap_or(0), ev.batch);
    stage(rows, what, prevented::protection(ev.b as u16))
}

/// The rows are final: stages what the shields prevented ([`shields`]).
#[inline(always)]
pub(super) fn settled<G: EmitStore + Source + ?Sized>(
    g: &G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows<'_>,
) -> Result<(), ReplError>
where
    G::Derived: Buffer,
{
    // Engine point (CR 615.13; wrong): every shield's use is heard as a prevention.
    let every = gx_state::mutant::on("prevented-hears-every-shield");
    if every || rows.result & result::PREVENTED != 0 {
        shields(g, d, pcx, rows, every)?;
    }
    Ok(())
}

/// Stages what each shield prevented, from its final uses, when an ability hears it. Not the use
/// of one that regenerates (CR 701.19a) or gives the damage a new recipient (CR 614.9). The
/// batch is not written yet, so a shield it uses up is still there.
#[cold]
#[inline(never)]
fn shields<G: EmitStore + Source + ?Sized>(
    g: &G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows<'_>,
    every: bool,
) -> Result<(), ReplError>
where
    G::Derived: Buffer,
{
    let used = |r: &Event| r.event_kind() == Some(K::ShieldUse);
    if rows.heard == Some(false) || !rows.rows().iter().any(used) {
        return Ok(());
    }
    // A batch read back after a choice.
    if rows.heard.is_none() {
        listen(g, d, pcx, rows)?;
    }
    if rows.heard == Some(true) {
        for i in 0..rows.n {
            let Some(r) = rows.ev.get(i).copied().filter(used) else {
                continue;
            };
            let sh = g.facts().shields.get(r.c() as usize);
            if every || sh.is_some_and(|sh| repl_index::shield_prevents(pcx.prog, sh)) {
                stage(rows, (r.b, r.a, r.batch), prevented::shield(r.c() as u16))?;
                // Engine point (CR 615.13, wrong): what the shield prevents after its first use is lost.
                if gx_state::mutant::on("prevented-reads-first-shield-use") {
                    break;
                }
            }
        }
    }
    Ok(())
}

/// Stages the row of `n` damage of `src` that prevention `id` prevented.
fn stage(rows: &mut Rows<'_>, (n, src, batch): Before, id: u32) -> Result<(), ReplError> {
    // Engine point (CR 615.13, wrong): only what a shield prevents is heard.
    let deaf = !prevented::is_shield(id) && gx_state::mutant::on("static-prevention-unheard");
    if n == 0 || deaf {
        return Ok(());
    }
    let row = Event::new(K::Act, batch).with_cause(DAMAGE_PREVENTED);
    rows.push(row.with_a(src).with_b(n).with_c(id))
}
