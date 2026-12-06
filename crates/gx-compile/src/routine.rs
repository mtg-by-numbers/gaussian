//! `gx-compile::routine`: effects, costs, conditions to routines.
//!
//! Each IR effect lowers to a fixed op pattern (02 "Routine compile") over
//! the routine's registers: target `i` is register `ri` (the `Resolve`
//! frame loads and rechecks the targets, CR 608.2b), the source is
//! `ctx.self`, the controller `ctx.controller` and X `ctx.x` (CR 107.3).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | damage to one object or player | `DEAL_DAMAGE ctx.self, o, n` | 120.2 |
//! | a target object deals the damage | `DEAL_DAMAGE rs, o, n` (target `s`'s register) | 120.2 |
//! | destroy, tap, untap one object | `DESTROY o`, `TAP o`, `UNTAP o` | 701.8, 701.26 |
//! | move one object | `MOVE o, zone, #0`; `EXILE o` | 400.3, 701.13 |
//! | counters on one object | `ADD_COUNTERS o, #k, n` | 122.1 |
//! | draw, gain, lose, mill for one player | `DRAW p, n`, `GAIN_LIFE`, `LOSE_LIFE`, `MILL` | 121.1, 119.3, 701.17 |
//! | add mana | `ADD_MANA ctx.controller, kI` | 106.3 |
//!
//! An effect over every object of a set is a `FOR_EACH_OBJ` loop over its
//! compiled filter (zone, whose, what; "other" skips the source), over
//! every player or opponent a `FOR_EACH_SEAT` loop, each between
//! `BATCH_OPEN` and `BATCH_CLOSE` so the events happen at once (608.2c,
//! D4) except draws and mills (121.2: each draw is its own batch). A
//! counted number is `COUNT` into a free register, the controller or owner
//! of an object `GET` (02 "Filters in routines"). Filters live in the
//! constant pool after the mana words ([`Compiled::words`]).
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use gx_ir::effect::{Body, Destination, Effect, Mana, Target};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, Zone};
use gx_ir::value::Value;
use gx_prog::filter::prop;
use gx_prog::op::REGS;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::On;

use crate::filter::{self, Refusal, Site, Subtypes};

mod counter_test;
mod guards;
mod mana_choices;
mod operand;
mod seats;
mod tokens;
// The lowering families' routine shapes (`gx-front::lower::families`):
// stubs that refuse by `engine:<family>` until each family fills its own.
mod arith;
mod attach;
mod cast_permit;
mod choose_among;
mod choose_type;
mod chosen;
mod counters_on;
pub(crate) mod created;
mod damage;
mod dest;
mod discard;
mod fight;
mod flow;
mod follow;
pub use follow::{became_in, counters_lki};
mod hidden;
mod library;
pub(crate) mod linked;
pub(crate) mod m1p;
mod mana;
mod members;
use members::one_obj;
mod delayed_trigger;
pub(crate) mod m1z_10;
mod m1z_13;
mod m1z_8;
mod m1z_9;
mod modal;
pub mod pay;
pub(in crate::routine) mod players;
mod proliferate;
mod put_counter;
mod put_from_hand;
pub(crate) mod reflexive;
mod sacrifice;
mod sacrifice_any;
mod seam;
mod shield;
pub(crate) mod targets;
mod transform;
pub mod untap_next;
pub mod until;

pub(crate) use guards::{
    emit_guards, emit_skips, eval_guards, host_lki, owner_needs_live_guard, patch_guards,
    patch_skips, resolve_obj, set_filter, set_filter_owner, skip_hole,
};
pub use mana_choices::mana_choices;
pub(crate) use operand::filter_ref_regs;
use seats::each_seat;

pub mod counter;

/// A compiled routine: its ops (`RET` last), the mana it adds (one constant
/// `kI` per entry: type WUBRG C as 0 to 5, amount), the filter words after
/// them, and what the 605.1a bit reads.
#[derive(Clone, Debug, Default)]
pub struct Compiled {
    /// The ops.
    pub ops: Vec<Op>,
    /// One `ADD_MANA` constant per entry: (mana type, amount).
    pub adds: Vec<(u8, u8)>,
    /// Constant words after the mana words: the encoded filters
    /// (`gx_prog::filter::Filter::encode`) its `filter` operands name.
    pub words: Vec<u32>,
    /// A card moves to or from a library (CR 605.1a).
    pub library: bool,
    /// It reads `ctx.x`.
    pub x: bool,
    /// Target registers it reads: one past the highest `ri`.
    pub targets: u8,
    /// Scalar registers it uses: targets, then loop and value registers.
    pub regs: u8,
    /// It reads the resolving batch trigger's event group (`ObjSet::EventGroup`).
    pub reads_group: bool,
    /// It reads the triggering event's player (`PlayerRef::EventSubject`,
    /// CR 603.2, 603.7c): `ctx.event_a`.
    pub reads_event_subject: bool,
    /// It reads the counters the source had as it left the battlefield
    /// (`Expr::SubjectCountersLki`, CR 603.10a): `ctx.event_n`.
    pub reads_counters_lki: bool,
}

/// Routine text under construction: lines (one op each, so a line's index
/// is its pc) and the next free register.
pub(crate) struct Text<'s> {
    pub(crate) lines: Vec<String>,
    pub(crate) next: u8,
    /// The program's subtype ids (02 "Subtypes in faces and filters").
    pub(crate) st: &'s Subtypes,
    /// The register of each for-each-player binding in scope
    /// ([`PlayerRef::Bound`]): (binding, register), innermost last.
    bound: Vec<(u8, u8)>,
    /// The register of each bound value in scope
    /// ([`Value::Bound`]): (binding id, register), innermost last.
    bound_values: Vec<(u8, u8)>,
    /// The enclosing body's target specifications (for owner checks).
    targets: &'s [Target],
    /// The body is a triggered ability's (CR 603.1): its "that player" reads
    /// the trigger event's subject seat from `ctx.event_a` (D-M5, 603.2).
    trigger: bool,
    /// The zone `ObjRef::SourceBecame` is found in ([`became_in`]).
    became: Zone,
    /// It read `PlayerRef::EventSubject` ([`Compiled::reads_event_subject`]).
    reads_event_subject: bool,
    /// True while emitting the arms of a simultaneous union batch (CR 608.2f):
    /// inner loops omit `BATCH_OPEN`/`BATCH_CLOSE` and single-object arms are
    /// deduplicated without clobbering target registers.
    batched: bool,
    /// Single-object arms already emitted in the current simultaneous batch.
    batch_ones: Vec<ObjRef>,
    /// All single-object arms in the current simultaneous batch, excluded from
    /// zone loops so overlapping arms do not act on the same object twice.
    batch_zone_skip: Vec<ObjRef>,
    /// Single-seat arms already emitted in the current union batch.
    batch_seats: Vec<PlayerRef>,
    /// The register holding target `i`'s original reference, taken before the
    /// first effect so a read after it moves uses the stale reference the
    /// `Resolve` frame holds (CR 608.2h); [`NO_COPY`] for a target the body
    /// reads no information about or never moves.
    pub(super) copies: [u8; 8],
    /// The lines emitted before the body's first effect (the target copies):
    /// an `Intervening` is first only at this pc (CR 603.4).
    prologue: usize,
    /// The one register every `CREATE_TOKEN` of `tokens::line` writes its
    /// new token to (no compiled routine reads it), taken on first use.
    pub(super) token_dest: Option<u8>,
    /// The two scratch registers of a single-object arm in a union batch
    /// (its compare and its target copy), taken on first use.
    pub(super) arm_regs: [Option<u8>; 2],
    /// The moves a later "this way" count reads (`routine::sacrifice`).
    this_way: sacrifice::ThisWay,
    /// The effects whose amount a later `Expr::Performed` reads (`arith`).
    performed: arith::Performed,
}

/// [`Text::copies`] entry for a target whose original reference is not kept.
pub(super) const NO_COPY: u8 = 0xFF;

impl Text<'_> {
    pub(crate) fn reg(&mut self) -> Result<u8, Refusal> {
        let r = self.next;
        if u16::from(r) >= REGS {
            return Err("compile:registers".into());
        }
        self.next += 1;
        Ok(r)
    }
    fn pc(&self) -> usize {
        self.lines.len()
    }

    /// The register holding target `i`'s original reference, or `i` when the
    /// body reads no information about it (CR 608.2h).
    pub(super) fn copy(&self, i: u8) -> u8 {
        match self.copies.get(usize::from(i)) {
            Some(&k) if k != NO_COPY => k,
            _ => i,
        }
    }
}

/// A placeholder for the event-group filter in [`Compiled::words`].
pub(crate) fn event_group_filter_ref(c: &mut Compiled) -> String {
    c.reads_group = true;
    let pf = gx_prog::filter::Filter::EVENT_GROUP;
    let off = c.words.len();
    c.words.resize(off + pf.words(), 0);
    if let Some(w) = c.words.get_mut(off..) {
        pf.encode(w);
    }
    format!("#@F{off}")
}

/// A placeholder for filter words at `off` in [`Compiled::words`]; the
/// immediate is fixed once the mana words are counted.
pub(crate) fn filter_ref(c: &mut Compiled, f: &Filter, st: &Subtypes) -> Result<String, Refusal> {
    let pf = filter::compile_x(f, Site::Routine, st)?;
    Ok(place_filter(c, &pf))
}

/// [`filter_ref`] for a filter already compiled.
pub(crate) fn place_filter(c: &mut Compiled, pf: &gx_prog::filter::Filter) -> String {
    let off = c.words.len();
    c.words.resize(off + pf.words(), 0);
    if let Some(w) = c.words.get_mut(off..) {
        pf.encode(w);
    }
    format!("#@F{off}")
}

pub(super) fn player(p: &PlayerRef, t: &mut Text<'_>) -> Result<String, Refusal> {
    Ok(match p {
        PlayerRef::You => "ctx.controller".into(),
        PlayerRef::Target(i) => format!("r{i}"),
        // The bound player of a for-each-player instruction: the register
        // its loop (`routine::players`) walks the seats in.
        PlayerRef::Bound(k) => match t.bound.iter().rev().find(|b| b.0 == *k) {
            Some(&(_, r)) => format!("r{r}"),
            None => return Err("engine:players".into()),
        },
        // The player the triggering event names (D-M5, CR 603.2, 603.7c):
        // the resolving trigger's subject seat, which `control::resolve`
        // puts in `ctx.event_a`. No other ability has an event.
        PlayerRef::EventSubject if t.trigger => {
            t.reads_event_subject = true;
            "ctx.event_a".into()
        }
        PlayerRef::EventSubject => return Err("engine:event subject outside a trigger".into()),
        // The gifted seat (CR 702.174a), read from the facts word.
        PlayerRef::GiftedPlayer => {
            let r = t.reg()?;
            t.lines
                .push(format!("GET r{r}, ctx.self, #{}", prop::GIFTED));
            format!("r{r}")
        }
        PlayerRef::ActivePlayer => "ctx.active".into(),
        PlayerRef::ControllerOf(o) | PlayerRef::OwnerOf(o) => {
            let k = if matches!(p, PlayerRef::OwnerOf(_)) {
                prop::OWNER
            } else {
                prop::CONTROLLER
            };
            let (src, r) = match *o {
                ObjRef::AttachedToSource => {
                    let r = t.reg()?;
                    t.lines
                        .push(format!("GET r{r}, ctx.self, #{}", prop::ATTACHED));
                    (format!("r{r}"), r)
                }
                // CR 608.2h: the controller or owner of a target read after
                // it moves is the original reference's, so it goes through
                // the copy register when the body reads it.
                ObjRef::Target(i) => (format!("r{}", t.copy(i)), t.reg()?),
                other => (resolve_obj(other, t)?, t.reg()?),
            };
            t.lines.push(format!("GET r{r}, {src}, #{k}"));
            format!("r{r}")
        }
    })
}

pub(crate) fn amount(v: &Value, c: &mut Compiled, t: &mut Text<'_>) -> Result<String, Refusal> {
    match v {
        Value::Fixed(n) => u16::try_from(*n)
            .map(|n| format!("#{n}"))
            .map_err(|_| "compile:negative amount".into()),
        Value::X => {
            c.x = true;
            Ok("ctx.x".into())
        }
        Value::Count(s) => {
            if let ObjSet::Moved(k) = **s {
                return sacrifice::count_this_way(k, t);
            }
            let zs = set_filter_owner(s)?;
            if zs.owner.is_none() && zs.excluded.is_empty() && zs.guards.is_empty() {
                let f = if zs.event_group {
                    event_group_filter_ref(c)
                } else {
                    filter_ref(c, &zs.filter, t.st)?
                };
                let r = t.reg()?;
                t.lines.push(format!("COUNT r{r}, {f}"));
                return Ok(format!("r{r}"));
            }
            let owner_guard = zs
                .owner
                .as_ref()
                .is_some_and(|(p, _)| owner_needs_live_guard(p));
            let owner = match zs.owner {
                Some((p, want_eq)) => Some((player(&p, t)?, want_eq)),
                None => None,
            };
            let eval = eval_guards(&zs.guards, c, t)?;
            let f = filter_ref(c, &zs.filter, t.st)?;
            let (acc, o) = (t.reg()?, t.reg()?);
            t.lines.push(format!("LOAD r{acc}, #0"));
            let dead_skip = if let Some((who, _)) = owner.as_ref().filter(|_| owner_guard) {
                t.lines.push(format!("LOAD r{o}, #0"));
                t.lines.push(format!("EQ r{o}, {who}, {who}"));
                let at = t.pc();
                t.lines.push(String::new());
                Some(at)
            } else {
                None
            };
            let head = t.pc();
            t.lines.push(String::new());
            let skips = emit_guards(o, &zs.excluded, owner, &eval, t)?;
            t.lines.push(format!("ADD r{acc}, r{acc}, #1"));
            let next = t.pc();
            t.lines.push(format!("NEXT #{head}"));
            let end = t.pc();
            if let Some(l) = t.lines.get_mut(head) {
                *l = format!("FOR_EACH_OBJ r{o}, {f}, #{end}");
            }
            if let Some(at) = dead_skip
                && let Some(l) = t.lines.get_mut(at)
            {
                *l = format!("JUMP_IF_NOT r{o}, #{end}");
            }
            patch_guards(&skips, next, t);
            Ok(format!("r{acc}"))
        }
        Value::Expr(x) => arith::amount(x, c, t),
        Value::Bound(id) => match t.bound_values.iter().rev().find(|b| b.0 == *id) {
            Some(&(_, r)) => Ok(format!("r{r}")),
            None => Err("compile:unbound value".into()),
        },
        // CR 702.33d: the source's kick total (its last-known kicks once gone).
        Value::Kicks => {
            let d = t.reg()?;
            t.lines.push(format!(
                "GET r{d}, ctx.self, #{}",
                gx_prog::filter::prop::KICKS
            ));
            Ok(format!("r{d}"))
        }
        Value::Share(i) => damage::share(*i, t),
        // Only an entry's counter amount reads a conditional number
        // (`crate::enter`).
        Value::When(..) => Err("engine:conditional amount".into()),
    }
}

/// Emits `op` once for one object, or in a `FOR_EACH_OBJ` loop over every
/// member of a set. When `alone` is false, a set loop opens and closes its
/// own batch (`BATCH_OPEN`/`BATCH_CLOSE`); when `alone` is true (inside a
/// simultaneous union batch, CR 608.2f), it omits them and excludes single-
/// object arms of the same batch.
fn each_obj(
    s: &ObjSet,
    alone: bool,
    moves: bool,
    t: &mut Text<'_>,
    c: &mut Compiled,
    op: impl Fn(&str) -> String,
) -> Result<(), Refusal> {
    match s {
        ObjSet::One(ObjRef::SourceBecame) => {
            each_obj(&follow::source_became(t.became)?, alone, moves, t, c, op)?
        }
        ObjSet::One(oref) => one_obj(*oref, alone, moves, t, op)?,
        ObjSet::Created(_) => created::each(alone, t, op)?,
        set => {
            let mut zs = set_filter_owner(set)?;
            if alone {
                for &o in &t.batch_zone_skip {
                    if !zs.excluded.contains(&o) {
                        zs.excluded.push(o);
                    }
                }
            }
            let owner_guard = zs
                .owner
                .as_ref()
                .is_some_and(|(p, _)| owner_needs_live_guard(p));
            let owner = match zs.owner {
                Some((p, want_eq)) => Some((player(&p, t)?, want_eq)),
                None => None,
            };
            let eval = eval_guards(&zs.guards, c, t)?;
            let f = if zs.event_group {
                event_group_filter_ref(c)
            } else {
                filter_ref(c, &zs.filter, t.st)?
            };
            let r = t.reg()?;
            let dead_skip = if let Some((who, _)) = owner.as_ref().filter(|_| owner_guard) {
                t.lines.push(format!("LOAD r{r}, #0"));
                t.lines.push(format!("EQ r{r}, {who}, {who}"));
                let at = t.pc();
                t.lines.push(String::new());
                Some(at)
            } else {
                None
            };
            if !alone {
                t.lines.push("BATCH_OPEN".into());
            }
            let head = t.pc();
            // The exit is patched once the loop's length is known.
            t.lines.push(String::new());
            let skips = emit_guards(r, &zs.excluded, owner, &eval, t)?;
            t.lines.push(op(&format!("r{r}")));
            let next = t.pc();
            t.lines.push(format!("NEXT #{head}"));
            let end = t.pc();
            if !alone {
                t.lines.push("BATCH_CLOSE".into());
            }
            let after = t.pc();
            if let Some(l) = t.lines.get_mut(head) {
                *l = format!("FOR_EACH_OBJ r{r}, {f}, #{end}");
            }
            if let Some(at) = dead_skip
                && let Some(l) = t.lines.get_mut(at)
            {
                *l = format!("JUMP_IF_NOT r{r}, #{after}");
            }
            patch_guards(&skips, next, t);
        }
    }
    Ok(())
}

fn mana_index(m: Mana) -> u8 {
    m as u8
}

/// `ADD_MANA` of each fixed amount in `list`, the controller's (CR 106.4).
fn add_mana(list: &[(Mana, u8)], c: &mut Compiled, t: &mut Text<'_>) {
    for &(m, n) in list {
        let k = c.adds.len();
        c.adds.push((mana_index(m), n));
        t.lines.push(format!("ADD_MANA ctx.controller, k{k}"));
    }
}

fn line(e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    // CR 608.2f: a set of named objects is the union batch of those objects.
    if let Some(b) = members::as_batch(e) {
        return flow::line(&b, c, t);
    }
    let alone = t.batched;
    match e {
        Effect::Damage { .. } | Effect::DamageFrom { .. } | Effect::DamageExcess { .. } => {
            damage::line(e, c, t)?
        }
        Effect::Destroy(s) if t.this_way.read() => sacrifice::destroy_this_way(s, c, t)?,
        Effect::Destroy(s) => each_obj(s, alone, true, t, c, |o| format!("DESTROY {o}"))?,
        Effect::DestroyNoRegen(s) => each_obj(s, alone, true, t, c, sacrifice::destroy_no_regen)?,
        Effect::Tap(ObjSet::One(ObjRef::AttachedToSourceLki)) => guards::tap_host_lki(t)?,
        Effect::Tap(s) => each_obj(s, alone, false, t, c, |o| format!("TAP {o}"))?,
        Effect::Untap(ObjSet::ChosenUpTo(x)) => chosen::untap(x, c, t)?,
        Effect::Untap(s) => each_obj(s, alone, false, t, c, |o| format!("UNTAP {o}"))?,
        Effect::Regenerate(s) => each_obj(s, alone, false, t, c, sacrifice::regenerate)?,
        Effect::SacrificeN { .. } => sacrifice::line(e, c, t)?,
        Effect::Transform(s) => transform::line(s, false, alone, t, c)?,
        Effect::Convert(s) => transform::line(s, true, alone, t, c)?,
        Effect::UnlockDoor(_)
        | Effect::LockOrUnlockDoor(_)
        | Effect::Prepare(_)
        | Effect::Unprepare(_) => return Err(seam::unbuilt(e)),
        // CR 608.2h: a read after the target returns to the battlefield must
        // follow it, so the copy cannot serve; no destination does that today
        // ([`dest::returns_to_battlefield`]).
        Effect::Move(ObjSet::One(ObjRef::Target(i)), d)
            if dest::returns_to_battlefield(*d) && t.copy(*i) != *i =>
        {
            return Err("compile:target read after return".into());
        }
        Effect::Move(s, Destination::LibraryShuffled) => dest::shuffled(s, alone, t, c)?,
        Effect::Move(s, d) => dest::line(s, *d, alone, c, t)?,
        Effect::AddCounters { .. } | Effect::RemoveCounters(..) => {
            counters_on::line(e, alone, c, t)?
        }
        Effect::Draw(..) | Effect::Mill(..) | Effect::GainLife(..) | Effect::LoseLife(..) => {
            seat_line(e, alone, c, t)?
        }
        // A mana ability splits into one ability per type first
        // ([`mana_choices`]); anywhere else the type is chosen on resolution.
        Effect::AddManaChoice { .. } => flow::mana_pick(e, c, t)?,
        Effect::AddMana(list) => add_mana(list, c, t),
        Effect::CreateTokens(k) => tokens::line(k, c, t)?,
        Effect::CreateTokenAndAttach(k) => tokens::line_and_attach(k, t)?,
        Effect::Continuous(x) => crate::effects::line(x, c, t)?,
        Effect::If { .. } | Effect::May(_) | Effect::Intervening(_) | Effect::ChooseOne(_) => {
            flow::line(e, c, t)?
        }
        Effect::Library(x) => library::line(x, c, t)?,
        Effect::PutWithCounter { set, counter } => put_counter::line(set, *counter, c, t)?,
        Effect::Modal(x) => modal::line(x, c, t)?,
        Effect::ModalPick(x) => modal::line(&x.modal, c, t)?,
        Effect::Pay(x) => pay::line(x, c, t)?,
        Effect::PayMust(x) => pay::line_must(x, c, t)?,
        Effect::PayBy(x) => pay::line_by(x, c, t)?,
        Effect::PayPerCounter(x, k) => pay::line_per(x, *k, c, t)?,
        Effect::ChooseAmong(lists) => choose_among::line(lists, c, t)?,
        Effect::ForEachPlayer(x) => players::line(x, c, t)?,
        Effect::AddManaMore(x) => mana::line(x, c, t)?,
        Effect::AddManaCounted {
            mana: m,
            per,
            count,
        } => mana::counted(*m, *per, count, c, t)?,
        Effect::Discard(x) => discard::line(x, c, t)?,
        Effect::Counter(s) => each_obj(s, alone, true, t, c, |o| format!("COUNTER {o}"))?,
        Effect::BindValue(id, v) => arith::bind(*id, v, c, t)?,
        // CR 726.2: `designation::MONARCH` is 0 (`gx-state::event::designation`).
        Effect::Sacrifice { .. } => sacrifice::line(e, c, t)?,
        Effect::ChooseMove { .. } | Effect::ChooseCards(_) => sacrifice::choose_move(e, c, t)?,
        Effect::FightEach { fighters, others } => fight::line(fighters, others, c, t)?,
        Effect::PlayCards(x) => crate::effects::play_cards(x, c, t)?,
        Effect::MayCastThisTurn(_)
        | Effect::CreateShield(_)
        | Effect::PlayHidden { .. }
        | Effect::Reflexive { .. }
        | Effect::SacrificeAny { .. }
        | Effect::Proliferate(_)
        | Effect::PutFromHand { .. }
        | Effect::CreateTokensTapped(_)
        | Effect::BecomeMonarch(_)
        | Effect::ReselectAttack(_)
        | Effect::TapAnyNumber { .. }
        | Effect::ReturnAfter { .. }
        | Effect::ChooseCreatureType
        | Effect::Explore(_)
        | Effect::Amass { .. } => seam::line(e, c, t)?,
        // M1P-0b (seam M1P): each lane builds its own; refused by name until it does.
        Effect::AddCombatAfterThis | Effect::PutAttacking { .. } => m1p::combat::line(e, t)?,
        Effect::Fight { .. } | Effect::LoseGame(_) | Effect::ModesUnchosen { .. } => {
            m1p::fight::line(e, t)?
        }
        Effect::CreateEmblem(_) => m1p::loyalty::not_built()?,
        Effect::DieExileThisTurn(_) | Effect::PreventToObject(_) => m1p::created::line(e, c, t)?,
        Effect::ReturnAtNextEndStep { .. } => m1p::delayed::not_built()?,
        Effect::CreateTokenCopies(k) => m1p::copytok::line(k, c, t)?,
        Effect::SkipNextUntap(s) => untap_next::line(s, t)?,
        Effect::DelayedTrigger(_) | Effect::Attach { .. } => attach::later(e, c, t)?,
    }
    Ok(())
}

/// `DRAW`, `MILL`, `GAIN_LIFE` or `LOSE_LIFE` of `n` for each seat of `p`
/// (CR 121.1, 701.17a, 119.1); draws and mills always run batched.
fn seat_line(e: &Effect, alone: bool, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let (name, p, n, alone) = match e {
        Effect::Draw(p, n) => ("DRAW", p, n, true),
        Effect::Mill(p, n) => ("MILL", p, n, true),
        Effect::GainLife(p, n) => ("GAIN_LIFE", p, n, alone),
        Effect::LoseLife(p, n) => ("LOSE_LIFE", p, n, alone),
        _ => return Err("compile:not a seat line".into()),
    };
    if matches!(e, Effect::Draw(..) | Effect::Mill(..)) {
        c.library = true;
    }
    let n = amount(n, c, t)?;
    each_seat(p, alone, t, |s| format!("{name} {s}, {n}"))
}

/// The intervening "if" a triggered ability's body tests when its event
/// occurs (CR 603.4), for its trigger row (`layout::trigger_row`): the flow
/// family's (`routine/flow.rs` `cond`), [`gx_prog::spell::Cond::NONE`]
/// until it builds one.
pub fn trigger_cond(b: &Body, st: &Subtypes) -> Result<gx_prog::spell::Cond, Refusal> {
    flow::cond(b, None, st)
}

/// Like [`trigger_cond`], with the trigger's event `on` so conditions that
/// read live source state (`cond::KICKED`) refuse look-back leave events.
pub(crate) fn trigger_cond_on(
    b: &Body,
    on: On,
    st: &Subtypes,
) -> Result<gx_prog::spell::Cond, Refusal> {
    flow::cond(b, Some(on), st)
}

/// Whether a trigger on `on` carries an event group of objects, from a batch or
/// from a single-event trigger: mirrors `gx-core::trigger::subject_of`, which
/// returns an object only for `ZoneMove`, `Tap`, `DeclareAttacker`,
/// `DeclareBlocker`, `CastCommitted`, `SetFace` and `TurnFaceUp` rows.
/// Limitation, not a rule: a trigger that reads the group on any other event is
/// refused, `engine:event group without a batch of objects`.
pub fn carries_group(on: &On) -> bool {
    match on {
        On::Enter
        | On::Die
        | On::Leave
        | On::LeaveToExile
        | On::LeaveToHand
        | On::ToGraveyard
        | On::Attacks
        | On::Blocks
        | On::Tapped
        | On::Cast
        | On::Discard
        | On::Transforms
        | On::TurnedFaceUp
        | On::Countered
        | On::Unattached => true,
        On::Step(_)
        | On::Draw
        | On::GainLife
        | On::LoseLife
        | On::Damage
        | On::ManifestDread
        | On::RingTempts
        | On::Unblocked
        | On::BlockersDeclared
        | On::ClassLevel
        | On::Chapter => false,
    }
}

/// Assembles op text into a routine ending in `RET`.
pub fn assemble_text(text: &str) -> Result<Vec<Op>, Refusal> {
    let lines = text.lines().count() + 1;
    let mut ops = vec![Op::ZERO; lines + 1];
    let n = assemble(text, &mut ops).map_err(|e| format!("compile:assemble {e:?}"))?;
    ops.truncate(n + 1);
    Ok(ops)
}

/// Compiles a body's effects (its targets are the caller's); registers past
/// the body's targets hold loop members and computed values.
pub fn compile(b: &Body, st: &Subtypes) -> Result<Compiled, Refusal> {
    compile_at(b, st, false, Zone::Graveyard)
}

/// Compiles a triggered ability's body: "that player" names the player the
/// trigger event does, `ctx.event_a` (D-M5; CR 603.2, 603.7c), and the card
/// the source became is found in `became` ([`became_in`]).
pub fn compile_trigger(b: &Body, st: &Subtypes, became: Zone) -> Result<Compiled, Refusal> {
    compile_at(b, st, true, became)
}

/// Compiles `b` into a routine: `trigger` marks a triggered ability's body.
fn compile_at(b: &Body, st: &Subtypes, trigger: bool, became: Zone) -> Result<Compiled, Refusal> {
    let mut c = Compiled {
        targets: targets::used(b),
        ..Compiled::default()
    };
    let mut t = Text {
        lines: Vec::new(),
        next: c.targets.max(b.targets.len().min(8) as u8),
        st,
        bound: Vec::new(),
        bound_values: Vec::new(),
        targets: &b.targets,
        trigger,
        became,
        reads_event_subject: false,
        batched: false,
        batch_ones: Vec::new(),
        batch_zone_skip: Vec::new(),
        batch_seats: Vec::new(),
        copies: [NO_COPY; 8],
        prologue: 0,
        token_dest: None,
        arm_regs: [None; 2],
        this_way: sacrifice::ThisWay::new(b),
        performed: arith::Performed::new(b),
    };
    // CR 608.2h: take each read target's original reference before the first
    // effect, so a read after the target moves uses the stale reference (the
    // `Resolve` frame's target LKI) instead of the followed register. A target
    // the body never moves keeps its followed register and needs no copy, so a
    // body without a moving effect gains no register.
    follow::check_late(b)?;
    reflexive::check(&b.effects)?;
    let info = targets::info_mask(b) & targets::moved_mask(b);
    if info & targets::info_after_return_mask(b) != 0 {
        return Err("compile:target read after return".into());
    }
    for i in 0..8u8 {
        if info & (1 << i) == 0 {
            continue;
        }
        let k = t.reg()?;
        t.lines.push(format!("LOAD r{k}, r{i}"));
        t.copies[usize::from(i)] = k;
    }
    t.prologue = t.lines.len();
    for (i, e) in b.effects.iter().enumerate() {
        // CR 111.1: the tokens a later fight pairs, or the next instruction
        // reads, are collected as made.
        t.this_way.at = i;
        if fight::collects(&b.effects, i) || created::collects(&b.effects, i) {
            t.lines.push("COLLECT_NEXT s0".into());
        }
        let open = arith::performed_before(e, i, &mut c, &mut t)?;
        line(e, &mut c, &mut t)?;
        if let Some(regs) = open {
            arith::performed_after(e, i, regs, &mut c, &mut t)?;
        }
    }
    t.lines.push("RET".into());
    let base = c.adds.len();
    let mut text = String::new();
    for l in &t.lines {
        // `#@F<off>` is a filter immediate, `k@F<off>` a constant operand
        // (a raw word, `routine::mana`); both name `words[off]`.
        let l = match l.find("@F").filter(|&at| at > 0) {
            Some(at) => {
                let end = l[at + 2..]
                    .find(|ch: char| !ch.is_ascii_digit())
                    .map_or(l.len(), |k| at + 2 + k);
                let off: usize = l[at + 2..end].parse().map_err(|_| "compile:filter ref")?;
                format!("{}{}{}", &l[..at], base + off, &l[end..])
            }
            None => l.clone(),
        };
        text.push_str(&l);
        text.push('\n');
    }
    c.regs = c.regs.max(t.next).max(1) | crate::effects::sets(&t.lines);
    c.reads_event_subject = t.reads_event_subject;
    c.ops = assemble_text(text.trim_end())?;
    Ok(c)
}
