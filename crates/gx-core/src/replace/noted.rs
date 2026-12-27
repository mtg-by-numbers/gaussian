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
//! No row is staged unless some card of the game has such an ability ([`listen`]), and
//! what is staged goes again when none of them waits at the end ([`settled`]). So any
//! other game has the rows and the saved states it always had.
//!
//! Cost: one test of a program fact for damage that an effect or protection may change; the
//! trigger index is read only where damage was prevented in a game with such a card.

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

/// Notes in `rows` whether some card may hear a prevention (CR 615.13), when an effect may
/// change damage.
#[inline(always)]
pub(super) fn listen(rows: &mut Rows<'_>, idx: &ReplIndex<'_>, prog: &dyn Program) {
    if idx.kinds() & K::DamageDealt.mask() != 0 {
        rows.hears = prog.has_prevented_trigger();
    }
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

/// The damage before entry `e` applies to row `at`, when it prevents (`prevented`), is no
/// shield, whose use is counted at the end, and may be heard.
#[inline(always)]
pub(super) fn before(rows: &Rows<'_>, at: usize, prevented: bool, e: &ReplEntry) -> Option<Before> {
    (prevented && rows.hears && e.shield == repl_index::NIL).then(|| damage(rows, at))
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
    let n = if then_from::is_from(e.routine) || super::body::is_body(e.routine) {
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
pub(super) fn protection(
    rows: &mut Rows<'_>,
    at: usize,
    prog: &dyn Program,
) -> Result<(), ReplError> {
    let ev = *rows.ev.get(at).ok_or(ReplError::Staging)?;
    rows.remove(at);
    if !prog.has_prevented_trigger() {
        return Ok(());
    }
    let what = (amount(&ev), source(&ev).unwrap_or(0), ev.batch);
    stage(rows, what, prevented::protection(ev.b as u16))
}

/// The rows are final: stages what the shields prevented ([`shields`]), or takes back what is
/// staged when no ability waits for it.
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
        heard(g, d, pcx, rows, every)?;
    }
    Ok(())
}

#[cold]
#[inline(never)]
fn heard<G: EmitStore + Source + ?Sized>(
    g: &G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows<'_>,
    every: bool,
) -> Result<(), ReplError>
where
    G::Derived: Buffer,
{
    if !pcx.prog.has_prevented_trigger() {
        return Ok(());
    }
    let idx = trig_index::pull(g, d, &pcx.prog, &mut pcx.work)?;
    if idx.kinds() & K::Act.mask() != 0 && hears(&idx, pcx.prog) {
        return shields(g, pcx.prog, rows, every);
    }
    for i in (0..rows.n).rev() {
        let noted = |r: &Event| r.kind == K::Act as u8 && r.cause == DAMAGE_PREVENTED;
        if rows.ev.get(i).is_some_and(noted) {
            rows.remove(i);
        }
    }
    Ok(())
}

/// Stages what each shield prevented, from its final uses. Not the use
/// of one that regenerates (CR 701.19a) or gives the damage a new recipient (CR 614.9). The
/// batch is not written yet, so a shield it uses up is still there.
fn shields<G: EmitStore + Source + ?Sized>(
    g: &G,
    prog: &dyn Program,
    rows: &mut Rows<'_>,
    every: bool,
) -> Result<(), ReplError> {
    let used = |r: &Event| r.event_kind() == Some(K::ShieldUse);
    for i in 0..rows.n {
        let Some(r) = rows.ev.get(i).copied().filter(used) else {
            continue;
        };
        let sh = g.facts().shields.get(r.c() as usize);
        if every || sh.is_some_and(|sh| repl_index::shield_prevents(prog, sh)) {
            stage(rows, (r.b, r.a, r.batch), prevented::shield(r.c() as u16))?;
            // Engine point (CR 615.13, wrong): what the shield prevents after its first use is lost.
            if gx_state::mutant::on("prevented-reads-first-shield-use") {
                break;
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
