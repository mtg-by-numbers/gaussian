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
//! | that player adds mana | `ADD_MANA <player>, kI`, and that player picks the type | 106.4 |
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

use crate::filter::{Refusal, Subtypes};
pub use flow::once::compile_trigger_once;
use gx_ir::effect::{Body, Effect, Mana, Target};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, Zone};
use gx_ir::value::Value;
use gx_prog::filter::prop;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::On;

mod drawn_lines;
use drawn_lines::{drawn_line, reveal_line};
pub(crate) mod acts;
pub(crate) mod affected;
pub(crate) mod arith;
pub mod asof;
mod attach;
mod attackers;
mod carries;
pub(crate) mod cast_permit;
mod choose_act;
mod choose_among;
pub(crate) mod choose_type;
mod chosen;
pub(crate) mod copy_spell;
mod counter_test;
mod counters_each;
mod counters_on;
pub(crate) mod created;
mod damage;
mod dest;
mod dice;
mod discard;
mod discard_this_way;
mod divided;
mod draw_up_to;
pub(crate) mod each_obj;
mod each_object;
mod emblem;
mod entering;
pub(crate) mod evmember;
mod excess;
pub(crate) mod exchange;
mod fight;
pub mod fit;
pub(crate) mod flow;
pub(crate) mod follow;
mod guards;
mod mana_choices;
mod meld;
mod operand;
pub(crate) mod resolved;
pub(crate) mod results;
mod sacrifice_special;
mod seats;
mod secret;
mod tokens;
pub(crate) use tokens::{NEXT_ATTACK_OFF, next_attack};
mod turn_rule;
pub(crate) use follow::event_destination;
pub use follow::{became_in, cast_x, counters_lki, group_pick};
mod clash;
mod hidden;
pub mod keyword_act;
mod library;
pub(crate) mod linked;
mod look_back;
pub(crate) mod m1p;
mod made;
pub(crate) mod mana;
pub(crate) mod members;
pub(crate) mod mill_this_way;
mod play_shown;
mod reveal_set;
use members::{one_obj, one_obj_ops};
mod bound_count;
pub(crate) mod delayed_trigger;
pub(crate) mod m1z_10;
mod m1z_13;
mod m1z_8;
mod m1z_9;
mod modal;
pub mod pay;
pub(crate) use pay::part_leg as pay_leg;
mod pay_any;
mod pay_chosen;
mod pay_object;
mod pick;
mod pick_player;
mod pick_together;
mod pile;
pub(in crate::routine) mod players;
mod populate;
pub mod prepared;
mod proliferate;
pub mod put_counter;
mod put_from_hand;
pub(crate) mod reflexive;
mod reflexive_counter;
mod regs;
pub mod renowned;
mod repeat;
pub(crate) mod sacrifice;
mod sacrifice_any;
mod seam;
mod shield;
pub(crate) mod sticker;
mod target_sum;
pub(crate) mod targets;
pub use carries::carries_group;
pub(crate) use targets::{reads_event_group, reads_event_object};
mod door;
mod transform;
pub mod untap_next;
pub mod until;
pub mod validate;
pub(crate) mod value;
mod word;
pub use word::{ability_run_index, run_index};
mod word_library;

use each_obj::{each_obj, each_obj_ops};
pub(crate) use guards::{
    arm_hole, emit_guards, emit_skips, eval_guards, event_other, giver, host_lki, host_of,
    owner_needs_live_guard, patch_arm, patch_guards, patch_skips, resolve_obj, ring_bearer,
    set_filter, set_filter_owner, set_filter_seats, skip_hole, source_of,
};
pub use mana_choices::mana_choices;
pub(crate) use operand::{emit_choose_hand_word, emit_choose_objs_word, filter_ref};
pub(crate) use regs::if_there;
use seats::each_seat;
pub(crate) use value::amount;
pub(super) use value::player;

pub mod counter;

/// The routine code of a token creation's rider row (CR 614.1a, 111.1):
/// `REPEAT` with the mode bits [`gx_prog::repl::routine::TOKEN_PLUS`] or
/// [`gx_prog::repl::routine::TOKEN_SWAP`] and the next rider index.
pub(crate) fn token_rider_code(instead: bool, that_many: bool, rider: u16) -> u16 {
    use gx_prog::repl::routine::{REPEAT, TOKEN_PLUS, TOKEN_SWAP, TOKEN_THAT_MANY, code};
    // Wrong compile (scenario mutant, CR 614.1a): the rider is left out of
    // the compiled routine, so the creation repeats once and adds no token.
    if crate::toggle::on("instead-token-rider-omitted") {
        return code(REPEAT, 0);
    }
    let mode = if instead {
        TOKEN_SWAP
    } else if that_many {
        TOKEN_PLUS | TOKEN_THAT_MANY
    } else {
        TOKEN_PLUS
    };
    code(REPEAT, mode | rider)
}

/// A compiled routine: its ops (`RET` last), the mana it adds (one constant
/// `kI` per entry: type WUBRG C as 0 to 5, amount), the filter words after
/// them, and what the 605.1a bit reads.
#[derive(Clone, Debug, Default)]
pub struct Compiled {
    pub(super) closed: Vec<core::ops::Range<usize>>, // payments of closed `If` arms (`pay::close`)
    /// The ops.
    pub ops: Vec<Op>,
    /// The ops that ask the intervening "if" as it resolves, `start..end` (CR 603.4).
    pub asks: Option<(u16, u16)>,
    /// One `ADD_MANA` constant per entry: (mana type, amount).
    pub adds: Vec<(u8, u8)>,
    /// False for an activated ability that is no mana ability (CR 605.1a), whatever it adds; true for
    /// every other body, whose `adds` alone decide. The guards ask [`Compiled::in_mana_ability`].
    pub mana_ability: bool,
    /// Constant words after the mana words: the encoded filters
    /// (`gx_prog::filter::Filter::encode`) its `filter` operands name.
    pub words: Vec<u32>,
    /// A card moves to or from a library (CR 605.1a).
    pub library: bool,
    /// It reads `ctx.x`.
    pub x: bool,
    /// A pick is made among the event's group (`pick`, CR 400.7, 608.2c).
    pub picks_group: bool,
    /// Target registers it reads: one past the highest `ri`.
    pub targets: u8,
    /// Scalar registers it uses: targets, then loop and value registers.
    pub regs: u8,
    /// Shuffled piles it exiles that nothing has yet put in a random order (CR 701.24a): 0 in a routine that compiles.
    pub(super) unordered: u8,
    /// It reads the resolving batch trigger's event group (`ObjSet::EventGroup`).
    pub reads_group: bool,
    /// It reads the triggering event's player (`PlayerRef::EventSubject`,
    /// CR 603.2, 603.7c): `ctx.event_a`.
    pub reads_event_subject: bool,
    /// It reads the counters the source had as it left the battlefield
    /// (`Expr::SubjectCountersLki`, CR 603.10a): `ctx.event_n`.
    pub reads_counters_lki: bool,
    /// It reads the X of the spell a cast trigger is about (`Expr::CastSpellX`): `ctx.event_n`
    /// of a row marked `this::SPELL_X`.
    pub reads_cast_x: bool,
    /// It reads instant and sorcery spells cast before the triggering spell this turn
    /// (`Expr::CastInstantsBefore`): `Some(true)` for all players, `Some(false)` for controller.
    pub reads_cast_before: Option<bool>,
    /// It reads the event's own amount (`Expr::EventAmount`): `ctx.event_n`.
    pub reads_event_amount: bool,
    /// The tallies its conditions compare with a constant, and the largest
    /// constant of each ([`gx_prog::spell::tally::Clamp`]; the loop
    /// fingerprint's cap, CR 104.4b, 733.4).
    pub tally: gx_prog::spell::tally::Clamp,
    /// Definitions of the body shields this routine's `SHIELD` ops stage
    /// (D-M1S-3; CR 614.1, 615.1), indexed by each op's third operand.
    pub created: Vec<crate::replace::ReplDef>,
    /// The filter rows `created` names (`gx_prog::repl::program::PROGRAM` codes).
    pub created_filters: Vec<gx_prog::filter::Filter>,
    /// The body rows `created` names (`gx_prog::repl::body`).
    pub created_bodies: Vec<gx_prog::repl::body::Body>,
    /// The permissions to play cards its `PERMIT` ops give (side table `PERMIT`), by index.
    pub permits: Vec<gx_prog::side::Permit>,
    /// Copy-exception templates this routine's `CREATE_TOKEN_COPY_EXCEPT` ops
    /// reference (CR 707.9b), 1-based by template id.
    pub copy_excepts: Vec<gx_prog::copy::CopyExcept>,
    /// The name each template gives its copy (CR 707.9b), `""` for none, by
    /// template index; the program's link turns it into a name id.
    pub copy_names: Vec<String>,
    /// The watched filters it reads ([`gx_prog::spell::tally::watch_local`]).
    pub watches: Vec<gx_prog::spell::tally::Watch>,
    /// An ability's read target count: its word's first target, the ops that
    /// compute it (the routine's first) and the register they leave it in.
    pub count_read: Option<gx_prog::spell::CountRead>,
    /// The ops behind the routine's end that count each number a spell's cost asks for (CR 601.2f).
    pub numbers: Vec<gx_prog::spell::CountRead>,
}

impl Compiled {
    /// Whether the body adds mana in a mana ability (CR 605.1a), as far as it is compiled.
    pub const fn in_mana_ability(&self) -> bool {
        self.mana_ability && !self.adds.is_empty()
    }

    /// Appends one created body-shield definition and returns the `0..=0x7F`
    /// form index the `SHIELD` op writes into `source_filter` (07-shield.toml).
    pub(crate) fn push_shield(&mut self, def: crate::replace::ReplDef) -> Result<u8, Refusal> {
        let Ok(i) = u8::try_from(self.created.len()) else {
            return Err("engine:created replacements in one spell".into());
        };
        if i >= 0x80 {
            return Err("engine:created replacements in one spell".into());
        }
        self.created.push(def);
        Ok(i)
    }
}

impl Compiled {
    /// The builder of the filter rows [`created`](Self::created) names.
    pub(crate) fn made_filters<'a>(
        &'a mut self,
        st: &'a crate::filter::Subtypes,
    ) -> crate::replace::ProgFilters<'a> {
        crate::replace::ProgFilters::made(st, &mut self.created_filters, &mut self.created_bodies)
    }
}

/// Routine text under construction: lines (one op each, so a line's index
/// is its pc) and the next free register.
pub(crate) struct Text<'s> {
    pub(crate) lines: Vec<String>,
    pub(crate) next: u8,
    /// Peak scalar register count ever allocated in this routine.
    pub(super) peak: u8,
    /// How many registers it may use: the engine's, or more for [`fit`].
    pub(super) limit: u8,
    /// [`Kind::anew`].
    pub(super) anew: bool,
    /// The program's subtype ids (02 "Subtypes in faces and filters").
    pub(crate) st: &'s Subtypes,
    /// The (binding, register) of each for-each-player loop in scope, innermost last.
    bound: Vec<(u8, u8)>,
    /// The same of each player an instruction chose; the registers of those who are your opponents.
    picks: Vec<(u8, u8)>,
    rivals: Vec<u8>,
    /// The object of each for-each-object loop in scope ([`ObjRef::Bound`]), innermost last.
    bound_objects: Vec<each_object::At>,
    /// The register of each bound value in scope
    /// ([`Value::Bound`]): (binding id, register), innermost last.
    bound_values: Vec<(u8, u8)>,
    /// The register of the kept players, one bit a seat, from the loop that fills it on
    /// ([`players::kept`]).
    kept_players: Option<u8>,
    /// The enclosing body's target specifications (for owner checks).
    targets: &'s [Target],
    /// Who chooses the enclosing body's targets, when not its controller.
    target_chooser: Option<gx_ir::effect::TargetChooser>,
    /// The enclosing body's effects (a payment reads what follows it).
    effects: &'s [Effect],
    /// The body is a triggered ability's (CR 603.1): its "that player" reads
    /// the trigger event's subject seat from `ctx.event_a` (D-M5, 603.2).
    trigger: bool,
    /// The zone `ObjRef::SourceBecame` is found in ([`became_in`]).
    became: Zone,
    /// The register that says whether the source was still there to be exiled, for a body that
    /// then casts the card it became ([`follow::moves_source`]).
    was_there: Option<u8>,
    /// It read `PlayerRef::EventSubject` ([`Compiled::reads_event_subject`]).
    reads_event_subject: bool,
    /// The second property the body reads of the paid object: the engine
    /// wrote it into choice word 0, read as `ctx.event_a` (CR 400.7j, 602.2b).
    paid_second: Option<gx_ir::filter::Prop>,
    /// The paid object itself rode in `ctx.event_a`, still live in this zone:
    /// its property is read as the routine runs (CR 608.2h, 400.7j).
    paid_object: Option<Zone>,
    /// The body is a spell's own, so its source is the spell that resolves (CR 608.2).
    spell: bool,
    /// An activated ability's own body: it may ask how often it was activated ([`resolved::activated`]).
    activated: bool,
    /// A `Cond::Is(ObjRef::Paid(_), _)` test recorded its pre-move `0`/`1`
    /// result into `ctx.x` (`spell_legs::MATCHES`, CR 400.7j, 608.2h): the
    /// filters tested, the first the lowest bit.
    paid_cond: Vec<gx_ir::filter::Filter>,
    /// Who gets the mana that is added and makes its choices, when that is not the controller (CR 106.4).
    pub(super) mana_to: Option<String>,
    /// The copies made so far whose exception gives them abilities: each has an entry of the effect
    /// table ([`crate::effects::next_part`]; CR 707.9a).
    pub(crate) copies_given: usize,
    /// This is the copy for a permanent that left as two cards ([`follow::for_both`]).
    pub(super) both: bool,
    /// True while compiling a `KeywordAct::Manifest` whose manifested permanents are collected into `s0`.
    pub(super) collect_manifest: bool,
    /// True while a `BATCH_OPEN` is open (inner loops omit nested `BATCH_OPEN`/`BATCH_CLOSE`).
    batched: bool,
    /// True only inside a CR 608.2f union batch (`flow::batch_if`), where each
    /// seat is acted on at most once via `batch_seats`.
    dedup_seats: bool,
    /// Whether the arm of the open batch is the only one of its act, so that no sibling names its objects too
    /// (CR 608.2f).
    lone: bool,
    /// Single-object arms already emitted in the current simultaneous batch.
    batch_ones: Vec<ObjRef>,
    /// All single-object arms in the current simultaneous batch, excluded from
    /// zone loops so overlapping arms do not act on the same object twice.
    batch_zone_skip: Vec<ObjRef>,
    /// Single-seat arms already emitted in the current union batch.
    batch_seats: Vec<PlayerRef>,
    /// Deferred `SHUFFLE` seat operands collected during a simultaneous batch
    /// (`batched == true`), emitted right after the enclosing `BATCH_CLOSE` (CR 701.24a, 701.24c).
    pub(super) after_batch: Vec<String>,
    /// The register holding target `i`'s original reference, taken before the
    /// first effect so a read after it moves uses the stale reference the
    /// `Resolve` frame holds (CR 608.2h); [`NO_COPY`] for a target the body
    /// reads no information about or never moves.
    /// Slots `8..16` hold the controller of target `i - 8` read at the start (CR 608.2c), slots
    /// `16..24` the source of the ability that is target `i - 16` (CR 113.7a).
    pub(super) copies: [u8; 24],
    /// When each object reference of the body is read (`asof`, #6643).
    pub(super) asof: asof::Plan,
    /// Where a pass of a body done again begins, and how ([`repeat::open`]).
    again: Option<repeat::Pass>,
    /// The lines emitted before the body's first effect (the target copies):
    /// an `Intervening` is first only at this pc (CR 603.4).
    prologue: usize,
    /// The registers the prologue counted a moved lone target's counters
    /// into, `(kind, target, register)` (`routine::counters_on`).
    pub(super) pre_counts: counters_on::PreReads,
    /// The one register every `CREATE_TOKEN` of `tokens::line` writes its
    /// new token to (no compiled routine reads it), taken on first use.
    pub(super) token_dest: Option<u8>,
    /// The two scratch registers of a single-object arm in a union batch
    /// (its compare and its target copy), taken on first use.
    pub(super) arm_regs: [Option<u8>; 2],
    /// The moves a later "this way" count reads (`routine::results`).
    this_way: results::ThisWay,
    /// The groups earlier effects acted on that a later one reads ([`affected`]).
    affected: affected::Kept,
    /// The part and creature guard of each effect the put compiled next puts on what it makes ([`entering`]).
    entering: Vec<entering::Enters>,
    /// The effects whose amount a later `Expr::Performed` reads (`arith`).
    performed: arith::Performed,
    /// The excess damage a later instruction reads ([`excess`]).
    excess: excess::Excess,
    /// The register that says whether the instruction just compiled was
    /// performed, left for the reflexive trigger that follows it
    /// (`reflexive::step`, `reflexive::line`).
    pub(super) done: Option<u8>,
    /// That instruction made one token, and `s0` holds what came of it: the trigger is put for each.
    for_each: bool,
    /// The registers of the any-amount payment just compiled: the one that
    /// says it was paid, and the amount (`pay_any`).
    pub(super) pay_any: Option<(u8, u8)>,
    /// The amount register the reflexive trigger being compiled carries (`reflexive::line`).
    pub(super) carry: Option<u8>,
    /// True while a `Library::Search`'s found set in `s0` is not yet consumed by a put (CR 701.23a).
    pub(super) found_live: bool,
    /// The cards of a link gathered in front of a batch that reads them, and their set register
    /// ([`each_obj::ahead`]).
    pub(super) linked_ahead: Option<(ObjSet, u8)>,
    /// `(max_found, searcher)` of the live search in `s0`, cleared with `found_live` (CR 401.4).
    pub(super) last_search: Option<(u8, PlayerRef)>,
    /// Whether the cards of the live search were revealed as they were found (CR 701.20a).
    pub(super) found_shown: bool,
    /// Whose top card you have just looked at, and the line after the look (`m1p::look::looked_to_bottom`).
    pub(super) top_seen: Option<(PlayerRef, usize)>,
    /// Set by a search: the register that says whether the library was searched, `None` in it when
    /// it always was (`Cond::LibrarySearched`, CR 701.24a).
    pub(super) library_asked: Option<Option<u8>>,
    /// True once a library-set op (`s1`, `SEARCH`, `SCRY`, `SURVEIL`) has been
    /// emitted on the current path (`library::look::guard`); saved/restored
    /// across mutually exclusive `ChooseAmong` arms.
    pub(super) look_used: bool,
    /// The lines of the arm that does not run when this one does, in a body that is one such
    /// choice: a set register only they name is free ([`sacrifice::free_set`]).
    pub(super) other_arm: core::ops::Range<usize>,
    /// The library sets of the lines before this one are all put away: `library::split_found`
    /// moved every card of them, so a later search, look or scry is not beside one (CR 608.2c).
    pub(super) library_done: usize,
    /// Payments made by a pick among a mill's cards (`pay_chosen`): (payment number, register).
    pub(super) chosen_pays: Vec<(usize, u8)>,
    /// Result registers in body order: manifests, single-card top exiles, returns, picks.
    pub(super) made: Vec<u8>,
    pub(super) exiled: Vec<u8>,
    pub(super) returned: Vec<u8>,
    /// Set registers holding both returned cards in the `both` copy, by `Returned(k)` index.
    pub(super) returned_sets: Vec<(usize, u8)>,
    pub(super) picked: Vec<u8>,
    /// The operand the step being written has asked about already ([`if_there`]).
    pub(super) there: Option<String>,
    /// True when compiling the body of a delayed trigger with a held set
    /// (`DelayedTrigger.hold`, CR 603.7c): `ObjSet::Held` reads `EVENT_GROUP`.
    pub(super) held: bool,
    /// The face index of the ability's once-each-turn action ([`flow::once`]).
    pub(super) once: Option<u8>,
    /// The register holding `Expr::TimesResolved`, taken by the first line ([`resolved`]).
    resolved: Option<u8>,
    /// The register holding the zone the body's own object was cast from, taken by the first
    /// lines ([`flow::cast_prologue`]).
    cast_from: Option<u8>,
    /// The target words gathered into set registers, when the body was
    /// compiled with them ([`word`]).
    word: Option<word::Plan>,
}

impl Text<'_> {
    /// The player who gets the mana added here and makes its choices (CR 106.4).
    pub(super) fn mana_seat(&self) -> &str {
        self.mana_to.as_deref().unwrap_or("ctx.controller")
    }

    /// Clears the live search state after its found set is consumed. Whether every player saw the
    /// cards (`found_shown`) stays: a second put may move the rest of them, or the same ones when a
    /// branch did not. The next search or look sets it again.
    pub(super) fn clear_found(&mut self) {
        self.found_live = false;
        self.last_search = None;
    }
}

/// [`Text::copies`] entry for a target whose original reference is not kept.
pub(super) const NO_COPY: u8 = 0xFF;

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

/// A placeholder for the words of filter `pf` in [`Compiled::words`]; the
/// immediate is fixed once the mana words are counted.
pub(crate) fn place_filter(c: &mut Compiled, pf: &gx_prog::filter::Filter) -> String {
    // CR 603.2, 608.2h: "other than the event's object" reads the event group, so
    // the trigger keeps it for the body.
    c.reads_group |= pf.reads_event_object();
    let off = c.words.len();
    c.words.resize(off + pf.words(), 0);
    if let Some(w) = c.words.get_mut(off..) {
        pf.encode(w);
    }
    format!("#@F{off}")
}

fn mana_index(m: Mana) -> u8 {
    m as u8
}

/// `ADD_MANA` of each fixed amount in `list`, the controller's (CR 106.4).
fn add_mana(list: &[(Mana, u8)], c: &mut Compiled, t: &mut Text<'_>) {
    for &(m, n) in list {
        let k = c.adds.len();
        c.adds.push((mana_index(m), n));
        t.lines.push(format!("ADD_MANA {}, k{k}", t.mana_seat()));
    }
}

fn line(e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if let Some(e) = players::picked(e, t) {
        return line(&e, c, t);
    }
    follow::moves_source(e, c, t)?;
    if let Some(r) = word::line(e, c, t).or_else(|| word_library::effect(e, c, t)) {
        return r;
    }
    if t.batched && !t.after_batch.is_empty() && dest::reads_or_moves_library(e) {
        return Err("engine:library read after a batched shuffle".into());
    }
    // CR 608.2f: union batch of named objects (read Move/Destroy uses its set).
    let own = mill_this_way::uses_set(e, t);
    if let Some(b) = members::as_batch(e).filter(|_| !own) {
        return flow::line(&b, c, t);
    }
    let alone = t.batched;
    match e {
        Effect::Damage { .. }
        | Effect::DamageFrom { .. }
        | Effect::DamageExcess { .. }
        | Effect::Unpreventable(_) => damage::step(e, c, t)?,
        Effect::Destroy(ObjSet::ChosenUpTo(x)) => chosen::destroy(x, false, c, t)?,
        Effect::Destroy(s) if t.this_way.read() => mill_this_way::destroy_this_way(s, false, c, t)?,
        Effect::Destroy(s) => each_obj(s, alone, true, t, c, |o| format!("DESTROY {o}"))?,
        Effect::DestroyNoRegen(ObjSet::ChosenUpTo(x)) => chosen::destroy(x, true, c, t)?,
        Effect::DestroyNoRegen(s) => mill_this_way::no_regen(s, alone, c, t)?,
        Effect::Tap(s) => each_obj::tap(s, alone, c, t)?,
        Effect::Untap(ObjSet::ChosenUpTo(x)) => chosen::untap(x, c, t)?,
        Effect::Untap(s) => each_obj(s, alone, false, t, c, |o| format!("UNTAP {o}"))?,
        Effect::Regenerate(s) => each_obj(s, alone, false, t, c, sacrifice::regenerate)?,
        Effect::RemoveDamage(s) => each_obj(s, alone, false, t, c, sacrifice::heal)?,
        Effect::CantBeRegenerated(s) => {
            each_obj(s, alone, false, t, c, sacrifice::cant_regenerate)?;
        }
        Effect::Transform(s) => transform::line(s, transform::TRANSFORM, alone, t, c)?,
        Effect::Convert(s) => transform::line(s, transform::CONVERT, alone, t, c)?,
        Effect::Flip(s) => transform::line(s, transform::FLIP, alone, t, c)?,
        Effect::UnlockDoor(s) => door::line(s, false, alone, t, c)?,
        Effect::LockOrUnlockDoor(s) => door::line(s, true, alone, t, c)?,
        Effect::Unprepare(s) => prepared::line(s, false, alone, c, t)?,
        Effect::Prepare(s) => prepared::line(s, true, alone, c, t)?,
        Effect::Move(s, d) => dest::line(s, *d, alone, c, t)?,
        e if counters_on::takes(e) => counters_on::step(e, alone, c, t)?,
        e if seats::is_seat_line(e) => seat_line(e, alone, c, t)?,
        Effect::DrawUpTo { player, n } => draw_up_to::line(player, n, c, t)?,
        // A mana ability splits per type first ([`mana_choices`]); else chosen on resolution.
        e if mana::is_line(e) => mana::line_of(e, c, t)?,
        Effect::CreateTokens(k) => tokens::line(k, c, t)?,
        Effect::CreateTokenAndAttach(k) => tokens::line_and_attach(k, c, t)?,
        Effect::Continuous(x) => crate::effects::line(x, c, t)?,
        Effect::If { .. }
        | Effect::May(_)
        | Effect::MayBy(..)
        | Effect::Intervening(_)
        | Effect::ChooseOne(_)
        | Effect::MayElse(_)
        | Effect::MayByElse(..) => flow::line(e, c, t)?,
        Effect::Library(x) => library::line(x, c, t)?,
        Effect::PutWithCounter { .. } | Effect::PutOntoBattlefieldWithCounters { .. } => {
            put_counter::effect(e, c, t)?
        }
        Effect::Modal(x) => modal::line(x, &[], c, t)?,
        Effect::ModalPick(x) => modal::line(&x.modal, &[], c, t)?,
        Effect::Pay(_) | Effect::PayMust(_) | Effect::PayBy(_) | Effect::PayPerCounter(..) => {
            pay::dispatch(e, c, t)?
        }
        Effect::ChooseAmong(_) | Effect::ChooseSubset(_) | Effect::ChooseAmongBy(..) => {
            choose_among::effect(e, c, t)?
        }
        Effect::ForEachPlayer(_) | Effect::ForEachObject(_) => each_object::either(e, c, t)?,
        Effect::Reveal(s) => reveal_line(s, c, t)?,
        Effect::Counter(..) | Effect::CounterWhen { .. } => dest::counter_any(e, alone, c, t)?,
        e if dice::takes(e) => dice::line(e, c, t)?,
        Effect::BindValue(id, v) => arith::bind(*id, v, c, t)?,
        Effect::Sacrifice { .. } | Effect::SacrificeN { .. } => sacrifice::line(e, c, t)?,
        e if pick::takes(e) => pick::line(e, c, t)?,
        Effect::Kept(id, e) => results::kept(*id, e, c, t)?,
        Effect::ChooseMove { .. } | Effect::ChooseCards(_) => sacrifice::choose_move(e, c, t)?,
        e if choose_act::takes(e) => choose_act::line(e, c, t)?,
        // The seam's, M1P's and later effects: delegated to `m1p_line`.
        other => m1p_line(other, c, t)?,
    }
    Ok(())
}

/// The seam's, M1P's and later effects dispatched out of [`line`].
fn m1p_line(e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    match e {
        Effect::FightEach { fighters, others } => fight::line(fighters, others, c, t)?,
        Effect::PlayCards(x) => play_shown::play(x, c, t)?,
        Effect::Discard(x) => discard::line(x, c, t)?,
        Effect::PutSticker(x) => sticker::put(x, c, t)?,
        Effect::TurnRule(_)
        | Effect::CreateShield(_)
        | Effect::PreventNext { .. }
        | Effect::PreventNextFromChosenSource { .. }
        | Effect::RedirectNext { .. }
        | Effect::PlayHidden { .. }
        | Effect::Reflexive { .. }
        | Effect::SacrificeAny { .. }
        | Effect::Proliferate(_)
        | Effect::Populate(_)
        | Effect::PutFromHand { .. }
        | Effect::CreateTokensSized(..)
        | Effect::BecomeMonarch(_)
        | Effect::TakeInitiative(_)
        | Effect::KeepPlayer(_)
        | Effect::Venture(_)
        | Effect::ReselectAttack(..)
        | Effect::TapAnyNumber { .. }
        | Effect::ReturnAfter { .. }
        | Effect::ChooseCreatureType(_)
        | Effect::ChooseCardName(..)
        | Effect::Secret(_)
        | Effect::Explore(_)
        | Effect::KeywordAct(_)
        | Effect::OwnersGainControl(_)
        | Effect::Amass { .. } => seam::line(e, c, t)?,
        Effect::Meld { objects, .. } => meld::line(objects, c, t)?,
        Effect::MayPlayThisTurn(set, only) => cast_permit::play(set, *only, c, t)?,
        Effect::ExiledGains(set, gain) => cast_permit::gains(set, *gain, c, t)?,
        Effect::PlayGrant(x) => cast_permit::grant(x, c, t)?,
        Effect::ModalWeighted(x) => modal::line(&x.pick.modal, &x.same, c, t)?,
        Effect::AddCombat { .. }
        | Effect::AddPart { .. }
        | Effect::PutAttacking { .. }
        | Effect::PutSelfAttacking { .. }
        | Effect::BecomeBlocked(_)
        | Effect::RemoveFromCombat(_) => m1p::combat::line(e, c, t)?,
        Effect::ExchangeControl(a, b) => exchange::line((*a, *b), t)?,
        Effect::ExchangeLife(p, with) => exchange::life(p, with, c, t)?,
        _ if m1p::fight::owns(e) => m1p::fight::line(e, c, t)?,
        Effect::AddCountersEach { on, counter, count } => {
            counters_each::line(on, *counter, *count, false, c, t)?
        }
        _ if emblem::owns(e) => emblem::line(e, c, t)?,
        Effect::CopySpell(_)
        | Effect::CopySpellTo(_)
        | Effect::ChangeTargets(_)
        | Effect::MustChangeTarget(_) => copy_spell::effect(e, c, t)?,
        Effect::ReturnAtNextEndStep { .. } => m1p::delayed::returned(e, t)?,
        Effect::CreateTokenCopies(k) => m1p::copytok::line(k, c, t)?,
        Effect::SkipNextUntap(s) => untap_next::line(s, false, c, t)?,
        Effect::SkipNextUntapLive(s) => untap_next::types(None, s, c, t)?,
        Effect::SkipSeatsNextUntap(p, s) => untap_next::types(Some(p), s, c, t)?,
        Effect::SkipSeatsNextUntapSnapshot(p, s) => untap_next::snapshot_for(p, s, c, t)?,
        Effect::SkipYourNextUntap(s) => untap_next::line(s, true, c, t)?,
        Effect::TurnRuleUntilYourNextTurn(r) => turn_rule::line(r, true, t)?,
        Effect::SeatAbility(x) => made::seat_ability(x, c, t)?,
        Effect::NextTimeFrom(x) => shield::next_time(x, c, t)?,
        Effect::MakeReplacement(x) => made::line(x, c, t)?,
        Effect::MakePrinted(x) => made::printed(x, c, t)?,
        Effect::ExileIfLeaves(s) => made::exile_if_leaves(s, c, t)?,
        Effect::BecomeRenowned(s) => renowned::line(s, t)?,
        Effect::DelayedTrigger(_) | Effect::Attach { .. } | Effect::LookAtRandomInHand { .. } => {
            attach::later(e, c, t)?
        }
        Effect::TokensEnter(x) => tokens::entering(x, c, t)?,
        Effect::Repeat(n, v) => repeat::line(n, v, c, t)?,
        Effect::Again(_) => repeat::again(t)?,
        Effect::PutAttached { .. }
        | Effect::AttachToChosen { .. }
        | Effect::AttachToPlayer(..)
        | Effect::ChoosePermanent(..) => attach::later(e, c, t)?,
        // The created shields (`DieExile*`, `PreventTo*`) are `created::line`'s own.
        _ => m1p::created::line(e, c, t)?,
    }
    Ok(())
}

/// `DRAW`, `MILL`, `GAIN_LIFE`, `LOSE_LIFE` or `SET_LIFE` of `n` for each seat
/// of `p` (CR 121.1, 701.17a, 119.1, 119.5). A draw takes what the
/// one before it left, so several players' draws are a batch each; "each player mills" is one event
/// (CR 101.4, 701.17a), a trigger on "one or more cards milled" hears it once.
fn seat_line(e: &Effect, alone: bool, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if let Effect::ReduceSpeed {
        player,
        amount,
        floor,
    } = e
    {
        return seats::reduce_speed(player, amount, floor, c, t);
    }
    let (name, p, n, alone) = match e {
        Effect::Draw(p, n) => ("DRAW", p, n, true),
        Effect::Mill(p, n) => ("MILL", p, n, alone),
        Effect::GainLife(p, n) => ("GAIN_LIFE", p, n, alone),
        Effect::LoseLife(p, n) => ("LOSE_LIFE", p, n, alone),
        Effect::SetLife(p, n) => ("SET_LIFE", p, n, alone),
        _ => return Err("compile:not a seat line".into()),
    };
    if let Effect::Draw(p, n) = e
        && t.this_way.read()
    {
        return drawn_line(p, n, c, t);
    }
    if let Effect::Mill(p, n) = e
        && t.this_way.read()
    {
        return mill_this_way::line(p, n, c, t);
    }
    if matches!(e, Effect::Draw(..) | Effect::Mill(..)) {
        c.library = true;
    }
    let n = amount(n, c, t)?;
    if matches!(e, Effect::Mill(..)) && !alone && !matches!(p, gx_ir::filter::PlayerSet::One(_)) {
        return mill_this_way::at_once(&n, c, t, |split, t| {
            each_seat(p, split, t, |s| format!("{name} {s}, {n}"))
        });
    }
    each_seat(p, alone, t, |s| format!("{name} {s}, {n}"))
}

/// The intervening "if" a triggered ability's body tests when its event
/// occurs (CR 603.4), for its trigger row (`layout::trigger_row`): the flow
/// family's (`routine/flow.rs` `cond`), [`gx_prog::spell::Cond::NONE`] until it builds one.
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

/// The two members of the compound intervening "if" `cond` of body `b`
/// (`cond::ANY_OF`, `cond::ALL_OF`; CR 603.4), for its trigger row: both
/// [`gx_prog::spell::Cond::NONE`] for any other row condition.
pub(crate) fn trigger_members(
    b: &Body,
    on: On,
    cond: gx_prog::spell::Cond,
    st: &Subtypes,
) -> Result<[gx_prog::spell::Cond; 2], Refusal> {
    use gx_prog::spell::cond::{ALL_OF, ANY_OF};
    if cond.kind != ANY_OF && cond.kind != ALL_OF {
        return Ok([gx_prog::spell::Cond::NONE; 2]);
    }
    flow::members(b, Some(on), st)
}

/// Assembles op text into a routine ending in `RET`.
pub fn assemble_text(text: &str) -> Result<Vec<Op>, Refusal> {
    let lines = text.lines().count() + 1;
    let mut ops = vec![Op::ZERO; lines + 1];
    let n = assemble(text, &mut ops).map_err(|e| format!("compile:assemble {e:?}"))?;
    ops.truncate(n + 1);
    Ok(ops)
}

/// What a body is, beside a triggered ability's or not ([`new_text`]).
#[derive(Clone, Copy, Default)]
pub(crate) struct Kind<'a> {
    /// A delayed trigger's that holds an object set (`ObjSet::Held`, CR 603.7c).
    held: bool,
    /// The face index of its ability's once-each-turn action ([`flow::once`]).
    once: Option<u8>,
    /// The paid object of the cost is in `ctx.event_a`, still live in this zone
    /// ([`compile_paid_object`], [`compile_spell`]).
    paid_object: Option<Zone>,
    /// A spell's own ([`compile_spell`]).
    spell: bool,
    /// An activated ability's own, whose uses its cost can count ([`compile_activated`]).
    activated: bool,
    /// The ability is a mana ability (CR 605.1a).
    mana: bool,
    /// Compiled with a register of its own for each result ([`compile_tried`]).
    apart: bool,
    /// Lowered again with more registers than the engine has ([`fit`]).
    wide: bool,
    /// [`Self::wide`], and each mode reads the mode word anew ([`modal`]).
    anew: bool,
    /// The copy of a routine for a permanent that left as two cards ([`follow::for_both`]).
    both: bool,
    /// The numbers the cost of the spell or ability asks for ([`value::numbers`]).
    numbers: &'a [gx_ir::value::Value],
}

/// [`compile`] for the body of a spell: its source is the spell that resolves (CR 608.2). `numbers`
/// are what its cost asks for (CR 601.2f).
pub(crate) fn compile_spell(
    b: &Body,
    numbers: &[gx_ir::value::Value],
    paid_object: Option<Zone>,
    st: &Subtypes,
) -> Result<Compiled, Refusal> {
    let kind = Kind {
        spell: true,
        paid_object,
        numbers,
        ..Kind::default()
    };
    compile_tried(b, st, false, Zone::Graveyard, kind)
}

/// Compiles a body's effects (its targets are the caller's); registers past
/// the body's targets hold loop members and computed values.
pub fn compile(b: &Body, st: &Subtypes) -> Result<Compiled, Refusal> {
    compile_tried(b, st, false, Zone::Graveyard, Kind::default())
}

/// [`compile`] for an activated ability with the cost `cost`: a source that the cost exiles is found in
/// exile (CR 400.7j).
pub fn compile_activated(
    b: &Body,
    cost: &gx_ir::cost::Cost,
    st: &Subtypes,
) -> Result<Compiled, Refusal> {
    let numbers = changes(cost)?;
    let kind = Kind {
        activated: true,
        mana: mana::is_mana_ability(b, cost),
        numbers: &numbers,
        ..Kind::default()
    };
    compile_tried(b, st, false, follow::paid_into(cost), kind)
}

/// The numbers by which the mana part of an ability's cost changes, one for each part that says so (CR
/// 601.2f, 118.7). One may ask about the ability's first target ([`asks_the_target`]) while it takes generic
/// mana off. One that asks about another target, or about what the cost takes, refuses: the listing asks
/// for the total before those are chosen.
fn changes(cost: &gx_ir::cost::Cost) -> Result<Vec<gx_ir::value::Value>, Refusal> {
    use gx_ir::cost::CostPart;
    let mut out = Vec::new();
    for p in &cost.parts {
        let CostPart::ManaChange { more, colour, by } = p else {
            continue;
        };
        let plain = !more && colour.is_none() && targets::names_the_first(by);
        if targets::names_a_choice(by) && !plain {
            return Err("engine:activation cost number".into());
        }
        out.push(by.clone());
    }
    Ok(out)
}

/// Whether the number `by` of a cost change asks about the target of its ability (CR 601.2c, 601.2f).
pub(crate) fn asks_the_target(by: &gx_ir::value::Value) -> bool {
    targets::names_the_first(by)
}

/// [`compile`] for an activated ability whose cost leg wrote the tapped
/// object into choice word 0: the paid object's power is read from it as the
/// routine runs (CR 400.7j, 608.2h).
pub fn compile_paid_object(
    b: &Body,
    cost: &gx_ir::cost::Cost,
    st: &Subtypes,
) -> Result<Compiled, Refusal> {
    let numbers = changes(cost)?;
    compile_tried(
        b,
        st,
        false,
        Zone::Graveyard,
        Kind {
            paid_object: Some(Zone::Battlefield),
            activated: true,
            mana: mana::is_mana_ability(b, cost),
            numbers: &numbers,
            ..Kind::default()
        },
    )
}

/// Compiles a triggered ability's body: "that player" names the player the
/// trigger event does, `ctx.event_a` (D-M5; CR 603.2, 603.7c), and the card
/// the source became is found in `became` ([`became_in`]).
pub fn compile_trigger(b: &Body, st: &Subtypes, became: Zone) -> Result<Compiled, Refusal> {
    compile_tried(b, st, true, became, Kind::default())
}

/// [`compile_trigger`] for a delayed trigger holding an object set (`ObjSet::Held`).
pub fn compile_trigger_held(b: &Body, st: &Subtypes, became: Zone) -> Result<Compiled, Refusal> {
    compile_tried(
        b,
        st,
        true,
        became,
        Kind {
            held: true,
            ..Kind::default()
        },
    )
}

/// Compiles `b` into a routine: `trigger` marks a triggered ability's body.
/// A body that runs out of registers is tried again with the target words it
/// reads as a whole gathered into set registers ([`word`]).
fn compile_tried(
    b: &Body,
    st: &Subtypes,
    trigger: bool,
    became: Zone,
    kind: Kind<'_>,
) -> Result<Compiled, Refusal> {
    // #6522: a fixed word's `WordPlace` compiles as `SameObject(Target(_))` (CR 115.3).
    let unmarked = crate::filter::unmarked_body(b);
    let b = unmarked.as_ref().unwrap_or(b);
    attach::picked::past_eight(b)?;
    let run = |kind: Kind<'_>| {
        let first = compile_at(b, st, (trigger, became, kind), None);
        match word::retry(first, b, st, (trigger, became, kind)) {
            // CR 608.2c: a result that a later instruction wrote over, or that a put did not leave.
            Err(e) if e == results::THIS_WAY => {
                let kind = Kind {
                    apart: true,
                    ..kind
                };
                let apart = compile_at(b, st, (trigger, became, kind), None);
                word::retry(apart, b, st, (trigger, became, kind)).or(Err(e))
            }
            Err(e) if e == regs::FULL => {
                let kind = Kind { wide: true, ..kind };
                let wide = compile_at(b, st, (trigger, became, kind), None);
                let wide = match wide {
                    Err(w) if w == regs::FULL && modal::among(&b.effects) => {
                        let kind = Kind { anew: true, ..kind };
                        compile_at(b, st, (trigger, became, kind), None)
                    }
                    wide => wide,
                };
                wide.map_err(|w| {
                    if w == fit::LOST || w == word::CUT {
                        w
                    } else {
                        e
                    }
                })
            }
            done => done,
        }
    };
    let one = run(kind)?;
    Ok(follow::for_both(one, || run(Kind { both: true, ..kind })))
}

fn new_text<'s>(
    b: &'s Body,
    st: &'s Subtypes,
    base: u8,
    (trigger, became, kind): (bool, Zone, Kind<'_>),
    plan: Option<&word::Plan>,
) -> Text<'s> {
    Text {
        lines: Vec::new(),
        next: base,
        peak: base,
        limit: if kind.wide {
            fit::WIDE
        } else {
            gx_prog::op::REGS as u8
        },
        anew: kind.anew,
        st,
        bound: Vec::new(),
        picks: Vec::new(),
        rivals: Vec::new(),
        bound_objects: Vec::new(),
        bound_values: Vec::new(),
        kept_players: None,
        targets: &b.targets,
        target_chooser: b.chooser,
        effects: &b.effects,
        trigger,
        became,
        was_there: None,
        reads_event_subject: false,
        paid_second: targets::paid_second(b),
        paid_object: kind.paid_object,
        spell: kind.spell,
        activated: kind.activated,
        paid_cond: targets::paid_cond(b).map_or_else(Vec::new, |(_, fs)| fs),
        mana_to: None,
        copies_given: 0,
        both: kind.both,
        collect_manifest: false,
        batched: false,
        dedup_seats: false,
        lone: false,
        batch_ones: Vec::new(),
        batch_zone_skip: Vec::new(),
        batch_seats: Vec::new(),
        after_batch: Vec::new(),
        copies: [NO_COPY; 24],
        asof: asof::Plan::of(b),
        again: None,
        prologue: 0,
        pre_counts: Default::default(),
        token_dest: None,
        arm_regs: [None; 2],
        this_way: results::ThisWay::new(b, &b.targets, kind.apart),
        affected: Vec::new(),
        entering: Vec::new(),
        performed: arith::Performed::new(b),
        excess: excess::Excess::new(b),
        done: None,
        for_each: false,
        pay_any: None,
        carry: None,
        found_live: false,
        linked_ahead: None,
        last_search: None,
        found_shown: false,
        top_seen: None,
        library_asked: None,
        look_used: false,
        other_arm: 0..0,
        library_done: 0,
        chosen_pays: Vec::new(),
        made: Vec::new(),
        exiled: Vec::new(),
        returned: Vec::new(),
        returned_sets: Vec::new(),
        picked: Vec::new(),
        there: None,
        held: kind.held,
        once: kind.once,
        resolved: None,
        cast_from: None,
        word: plan.cloned(),
    }
}

fn compile_at(
    b: &Body,
    st: &Subtypes,
    (trigger, became, kind): (bool, Zone, Kind<'_>),
    plan: Option<&word::Plan>,
) -> Result<Compiled, Refusal> {
    let first = compile_pass(b, st, (trigger, became, kind), (plan, 0))?;
    if !repeat::repeats(b)? {
        return Ok(first);
    }
    // CR 608.2c: a pass begins with what the first began with, so the registers the first compile
    // found are emptied there.
    compile_pass(b, st, (trigger, became, kind), (plan, first.regs))
}

/// Line `l` with its filter named by its place among the words, which start at `base`: `#@F<off>` is a
/// filter immediate, `k@F<off>` a constant operand (a raw word, `routine::mana`); both name
/// `words[off]`.
fn filter_at_base(l: String, base: usize) -> Result<String, Refusal> {
    let Some(at) = l.find("@F").filter(|&at| at > 0) else {
        return Ok(l);
    };
    let end = l[at + 2..]
        .find(|ch: char| !ch.is_ascii_digit())
        .map_or(l.len(), |k| at + 2 + k);
    let off: usize = l[at + 2..end].parse().map_err(|_| "compile:filter ref")?;
    Ok(format!("{}{}{}", &l[..at], base + off, &l[end..]))
}

/// A fresh routine for `b`: the target count it uses, and who answers the 605.1a
/// mana question.
fn fresh(b: &Body, kind: Kind<'_>) -> Compiled {
    Compiled {
        targets: targets::used(b),
        mana_ability: !kind.activated || kind.mana,
        ..Compiled::default()
    }
}

/// One compile of the body; `regs`: the registers a body done again empties as a pass begins, as
/// [`Compiled::regs`] has them.
fn compile_pass(
    b: &Body,
    st: &Subtypes,
    (trigger, became, kind): (bool, Zone, Kind<'_>),
    (plan, regs): (Option<&word::Plan>, u8),
) -> Result<Compiled, Refusal> {
    let mut c = fresh(b, kind);
    let base = plan.map_or(c.targets.max(b.targets.len().min(8) as u8), |p| p.base);
    let mut t = new_text(b, st, base, (trigger, became, kind), plan);
    // CR 608.2h: a target read after it moves keeps its original reference (its LKI).
    follow::check_late(&t.asof)?;
    reflexive::check(&b.effects)?;
    word::gather(&mut t);
    t.snapshot_targets()?;
    resolved::prologue(b, &mut t)?;
    flow::cast_prologue(b, &mut t)?;
    value::prologue(b, &mut c, &mut t)?;
    t.prologue = t.lines.len();
    let kept_word = players::kept::word(&b.effects, &mut t)?;
    let done = kept_word + repeat::tested(b, &mut c, &mut t)?;
    let limited = repeat::open(b, regs, &mut c, &mut t)?;
    let mark = t.next;
    let kept = affected::plan(&b.effects)?;
    let list = kept.as_ref().map_or(&b.effects, |p| &p.list);
    for (i, e) in list.iter().enumerate().skip(done) {
        // CR 111.1: the tokens a later fight pairs, or the next instruction
        // reads, are collected as made.
        t.this_way.begin(i, t.lines.len());
        let manifest_collect = created::open_top(&b.effects, i, e, &mut t);
        affected::gather(kept.as_ref(), i, &mut c, &mut t)?;
        excess::before(i, &mut t)?;
        let open = arith::performed_before(e, i, &mut c, &mut t)?;
        created::with_manifest(&mut t, manifest_collect, |t| {
            reflexive::step(list, i, &mut c, t)
        })?;
        if let Some(regs) = open {
            arith::performed_after(e, i, regs, &mut c, &mut t)?;
        }
        created::link(list, i, &mut t)?;
        excess::after(i, &mut t)?;
        t.step_done(list.get(i + 1..), mark, &mut c);
        look_back::keep(&b.effects, i, &mut c, &mut t)?;
        results::set_apart(&mut t)?;
    }
    repeat::close(limited, &mut t);
    secret::close(&mut t);
    t.lines.push("RET".into());
    keyword_act::end_is_last(&t.lines)?;
    divided::check(&t.lines)?;
    created::all_linked(&t.lines)?;
    players::check(&t.lines)?;
    word::place(&mut t.lines)?;
    word_library::place(&mut t.lines);
    value::numbers(kind.numbers, &mut c, &mut t)?;
    let eg = t
        .lines
        .iter()
        .any(|l| l.contains("#@EG"))
        .then(|| event_group_filter_ref(&mut c));
    let base = c.adds.len();
    let mut lines = Vec::with_capacity(t.lines.len());
    for l in &t.lines {
        let l = match &eg {
            Some(r) if l.contains("#@EG") => l.replace("#@EG", r),
            _ => l.clone(),
        };
        lines.push(filter_at_base(l, base)?);
    }
    c.regs = c.regs.max(t.peak).max(t.next).max(1);
    if c.regs > gx_prog::op::REGS as u8 {
        if c.asks.is_some() || c.count_read.is_some() || !c.numbers.is_empty() {
            return Err(regs::FULL.into());
        }
        // The engine loads every announced target, read or not.
        let targets = c.targets.max(b.targets.len().min(8) as u8);
        // CR 601.2c: a word of any number that fills every place may be cut short.
        if targets >= gx_prog::op::REGS as u8 {
            return Err(word::CUT.into());
        }
        if t.lines.iter().any(|l| fit::by_rule(l)) {
            return Err(regs::FULL.into());
        }
        fit::fit(&mut lines, &mut c.words, base, targets)?;
        c.regs = gx_prog::op::REGS as u8;
    }
    c.regs |= crate::effects::sets(&t.lines);
    c.reads_event_subject = t.reads_event_subject;
    validate::finish(c, &lines.join("\n"))
}

/// The gate of a keyword action of `n` that the permanent `o` is about to do (CR 614.1a, 614.6), which borrows the free
/// register `r`: the line that skips the action where something else is done in its place ([`land_gate`]).
fn about_to(o: &str, (what, n): (u8, &str), r: u8, t: &mut Text<'_>) -> usize {
    match n.strip_prefix('#').and_then(|n| n.parse::<u32>().ok()) {
        Some(n) => t
            .lines
            .push(format!("LOAD r{r}, #{}", u32::from(what) | n << 8)),
        None => {
            t.lines.push(format!("MUL r{r}, {n}, #256"));
            t.lines.push(format!("ADD r{r}, r{r}, #{what}"));
        }
    }
    let id = gx_prog::enter::DESIGNATE_ABOUT_TO;
    t.lines.push(format!("DESIGNATE {o}, #{id}, r{r}"));
    t.lines.push(format!("JUMP_IF_NOT r{r}, "));
    t.lines.len() - 1
}

/// Lands the gate of [`about_to`] behind the action.
fn land_gate(at: usize, t: &mut Text<'_>) {
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(at) {
        l.push_str(&format!("#{end}"));
    }
}
