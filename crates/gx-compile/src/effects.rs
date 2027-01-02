//! `gx-compile::effects`: continuous effects a spell or an ability makes
//! (CR 611.2) to layer parts and an `ADD_EFFECT`.
//!
//! An effect's changes become one [`EffectPart`] each, in printed order
//! (within layer 4, card-type parts precede subtype parts so CR 205.3d tests
//! against the types the same effect grants): a
//! pump a layer-7c part (CR 613.4c), a keyword grant a layer-6 part (CR
//! 613.1f), a control change a layer-2 part (CR 613.1b). Effect `k` of a
//! routine owns part indices `k * 8 ..` of that routine's [`Table`], so a
//! record expands to its own parts and stops at the next effect's gap
//! (06 "Records": up to a non-layer part). [`rows`] builds the tables of a
//! card in the order `layout::compile` meets its routines.
//!
//! [`line`] emits the routine's ops (02 "Op catalogue", `ADD_EFFECT`):
//!
//! | Whom | Ops |
//! |---|---|
//! | a target `i`, or the source | `ADD_EFFECT #part, ri, #dur` (`ctx.self` for the source) |
//! | the objects of a set | `SET_OP s0, s0, #0`, a `FOR_EACH_OBJ` loop of `SET_ADD s0, r, #0`, then `ADD_EFFECT #part \| 1 << 8, ctx.self, #dur` |
//!
//! The set is filled before the effect is made and copied into one locked
//! set (CR 611.2c): one record, not one per object. An amount of X loads
//! `ctx.x` into a register and the part reads it from the registers when
//! the effect is made (CR 611.2d); its fixed partner is loaded beside it. A
//! copy change reads its object's copiable values the same way, with
//! `COPY_VALUE` into the two registers its layer-1a part reads
//! (`crate::layout::copy`, CR 707.2).
//!
//! Refusals: `engine:effect parts` (more than 7 changes),
//! `engine:effect count` (more than 32 effects in one routine),
//! `engine:effect two X pumps` (two pumps reading different numbers),
//! `engine:cast by another player` (control of a spell, `spell_control`).
//!
//! Design: [06-layers.md](../../../docs/hld/06-layers.md), [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

mod block;
mod chosen;
pub(crate) use chosen::reads as sets_chosen_type;
mod dynamic;
mod grant;
mod merge;
pub(crate) mod of_set;
pub(crate) mod play;
pub(crate) mod seat;
pub(crate) mod spell_control;
mod suspect;
pub(crate) use grant::self_aura;
use grant::{grant_part, granted_keyword, with_more};
pub(crate) use play::{
    NO_CAP, asked_flags, cast_among, cast_by, cast_kept_card, copy_cards, exiles_some, play_cards,
};
mod live;
use dynamic::{DynPump, has_double, load_size, operand, x_pump};

use crate::filter::{Refusal, Subtypes};
use crate::layout::granted::Granted;
use crate::routine::{
    Compiled, Text, emit_guards, emit_skips, eval_guards, event_group_filter_ref, filter_ref, m1p,
    patch_skips, set_filter_seats,
};
use crate::rule::Ring;
use crate::statics::{Op, Scope};
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::change::{Amount, Change};
use gx_ir::continuous::Continuous;
use gx_ir::continuous::Duration;
use gx_ir::effect::{Body, Effect, KeywordAct, Recipient};
use gx_ir::filter::{ObjRef, ObjSet, PlayerRef};
use gx_prog::op::REGS;

/// Part indices each effect owns in its routine's table.
pub const SLOT: usize = 8;
/// Effects one routine may make (`SLOT` parts each in a u8 part index).
pub const MAX_EFFECTS: usize = 256 / SLOT;
/// `ADD_EFFECT`'s duration code for "until end of turn" (gx-state
/// `ce::dur::END_OF_TURN`, CR 611.2a, 514.2).
pub const END_OF_TURN: u16 = 1;

/// `ADD_EFFECT`'s duration for no stated end (`ce::dur::INDEFINITE`, CR 611.2a, 611.2b, 400.7).
pub const INDEFINITE: u16 = 0;
/// The `ADD_EFFECT` duration operand for "until your next turn"
/// (`ce::dur::UNTIL_YOUR_NEXT_TURN`, CR 611.2a, 500.1).
pub const UNTIL_YOUR_NEXT_TURN: u16 = 5;
/// `ADD_EFFECT`'s duration for "while the source stays" (`ce::dur::WHILE_ON_BATTLEFIELD`, CR 611.2b).
pub const WHILE_ON_BATTLEFIELD: u16 = 3;
/// `ADD_EFFECT`'s duration for "while you control the source" (`ce::dur::WHILE_CONTROLLED`, CR 611.2b).
pub const WHILE_CONTROLLED: u16 = 4;
/// `ADD_EFFECT`'s duration for "while the source remains tapped" (`ce::dur::WHILE_TAPPED`, CR 611.2b).
pub const WHILE_TAPPED: u16 = 8;
/// `ADD_EFFECT`'s duration for "while it has a counter" (`ce::dur::WHILE_COUNTER`, CR 611.2b); the counter id rides in the high byte.
pub const WHILE_COUNTER: u16 = 9;
/// `ADD_EFFECT`'s duration for "while the source stays, phased in" (`ce::dur::WHILE_PHASED_IN`, CR 611.2b, 702.26f).
pub const WHILE_PHASED_IN: u16 = 10;
/// `ADD_EFFECT`'s duration for "until this card is cast from exile" (`ce::dur::UNTIL_CAST`, CR 611.2a).
pub const UNTIL_CAST: u16 = 11;
/// `ADD_EFFECT`'s duration for "while this card stays in exile" (`ce::dur::WHILE_IN_EXILE`, CR 702.99c).
pub const WHILE_IN_EXILE: u16 = 12;
/// `ADD_EFFECT`'s duration for "until the end of your next turn" (`ce::dur::END_OF_YOUR_NEXT_TURN`, CR 611.2a).
pub const END_OF_YOUR_NEXT_TURN: u16 = 13;
/// `ADD_EFFECT`'s duration for "while you control the source and it remains tapped"
/// (`ce::dur::WHILE_CONTROLLED_AND_TAPPED`, CR 611.2b).
pub const WHILE_CONTROLLED_AND_TAPPED: u16 = 14;
/// `ADD_EFFECT`'s duration for "until its controller's next combat phase ends" (`ce::dur::END_OF_COMBAT_OF`,
/// CR 611.2a, 511.3), on one object.
pub const END_OF_ITS_NEXT_COMBAT: u16 = 15;
/// `ADD_EFFECT`'s duration for "until you pay for its end" (`ce::dur::UNTIL_PAID`, CR 116.2c, 611.2a).
pub const UNTIL_PAID: u16 = 19;
/// `ADD_EFFECT`'s duration for "during the next turn of" a player (`ce::dur::DURING_NEXT_TURN_OF`, CR 611.2a);
/// the register that holds the player rides in the high byte, or [`OF_ITS_CONTROLLER`].
pub const DURING_NEXT_TURN_OF: u16 = 20;
/// The high byte of [`DURING_NEXT_TURN_OF`] for whoever controls the effect's one object as a turn begins
/// (`ce::dur::OF_ITS_CONTROLLER`, CR 109.4).
pub const OF_ITS_CONTROLLER: u16 = 0xFF;
/// `ADD_EFFECT`'s duration for "during that combat phase", the one added just before
/// (`ce::dur::DURING_ADDED_COMBAT`, CR 500.8, 611.2a).
pub const DURING_ADDED_COMBAT: u16 = 21;
/// `ADD_EFFECT`'s duration for "while it remains tapped" (`ce::dur::WHILE_AFFECTED_TAPPED`, CR 611.2b).
pub const WHILE_AFFECTED_TAPPED: u16 = 22;
/// `ADD_EFFECT`'s duration for "during that extra turn" (`ce::dur::DURING_EXTRA_TURN`, CR 500.7, 611.2a).
pub const DURING_EXTRA_TURN: u16 = 23;
/// `ADD_EFFECT`'s duration for "until the next" step (`ce::dur::UNTIL_STEP`, CR 611.2a); the step's code
/// rides in the high byte.
pub const UNTIL_STEP: u16 = 2;
/// The end step's code (`gx_core::control::step::id::END`, CR 513.1).
pub const END_STEP: u16 = 10;
/// `ADD_EFFECT`'s duration for "until end of combat" (`ce::dur::END_OF_COMBAT`, CR 511.2).
pub const END_OF_COMBAT: u16 = 6;
/// `ADD_EFFECT`'s `a` bit: the scope is set register `(a >> 8) - 1`.
pub const SET_SCOPE: u16 = 1 << 8;
/// `ADD_EFFECT`'s `a` bit: no locked scope; the part's filter is read at each
/// walk (`gx_core::exec::effect`, CR 611.2c).
pub const LIVE_SCOPE: u16 = 1 << 12;
/// `CAST`'s `b` bit: cast without paying its mana cost
/// (`gx_core::exec::cast_flag::FREE`, CR 118.9).
pub const CAST_FREE: u16 = 1;
/// `CAST`'s `b` bit: "you may cast" (`gx_core::exec::cast_flag::MAY`, CR
/// 608.2g): `begin_cast::check_may` poses `YES`/`NO` only when at least one
/// face is legally and affordably castable.
pub const CAST_MAY: u16 = 2;
/// `CAST`'s `b` bit: `c` is the seat that casts and is asked, with a cap or none above its low byte
/// (`gx_core::exec::cast_flag::BY`, CR 608.2d, 608.2g).
pub const CAST_BY: u16 = 4;
/// `CAST`'s `b` bit: mana of any type may be spent to cast the spell
/// (`gx_core::exec::cast_flag::ANY_TYPE`, CR 609.4b).
pub const CAST_ANY_TYPE: u16 = 16;
/// `CAST`'s `b` bit: "you may play", so a land counts (`gx_core::exec::cast_flag::PLAY`; CR 305.2, 305.3).
pub const CAST_PLAY: u16 = 512;
/// `CAST`'s `b` bit: cast at most one of the set's candidates, its caster's
/// choice when there are two or more (`gx_core::exec::cast_flag::ONE`; CR 608.2g, 608.2d).
pub const CAST_ONE: u16 = 64;
/// `CAST` flag: for the cost of permission `c` of the routine (`cast_flag::MADNESS`; CR 118.9).
pub const CAST_FOR_COST: u16 = 128;
/// `CAST`'s `b` bit: any number, one pick list per cast (`gx_core::exec::cast_flag::ANY`; CR 107.1c).
pub const CAST_ANY: u16 = 8;
/// `CAST`'s `b` bit: a face that is an instant (`gx_core::exec::cast_flag::INSTANT_FACE`; CR 601.3e).
pub const CAST_INSTANT_FACE: u16 = 1024;
/// `CAST`'s `b` bit: a face that is a sorcery (`gx_core::exec::cast_flag::SORCERY_FACE`; CR 601.3e).
pub const CAST_SORCERY_FACE: u16 = 4096;
/// `CAST`'s `b` bit: `c` is a filter of the face (`gx_core::exec::cast_flag::FACE_FILTER`; CR 601.3e).
pub const CAST_FACE_FILTER: u16 = 8192;
/// `CAST`'s `b` bit: no face that is an instant or sorcery (`gx_core::exec::cast_flag::PERMANENT_FACE`; CR 601.3e).
pub const CAST_PERMANENT_FACE: u16 = 2048;

/// `CAST`'s `b` bit: the spell is exiled instead of being put into a graveyard
/// (`gx_core::exec::cast_flag::INTO_EXILE`; CR 614.1a).
pub const CAST_INTO_EXILE: u16 = 16384;
/// `CAST`'s `b` bit beside that one and [`CAST_FACE_FILTER`]: only a spell that passes a filter of its own is
/// exiled, whose words are behind those of the face's (`gx_core::exec::cast_flag::EXILE_FILTER`; CR 614.1a).
pub const CAST_EXILE_FILTER: u16 = 32768;

/// The registers an X pump's two numbers are loaded into just before its
/// `ADD_EFFECT`, which copies them into the record (CR 611.2d): the last
/// two, so a target register (`r0` to `r5`) is never overwritten.
pub const X_REGS: (u8, u8) = (REGS as u8 - 2, REGS as u8 - 1);

/// One layer part of an effect.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EffectPart {
    /// What it does. For a part read from the registers, `ModPt`'s `p` and
    /// `t` are the registers holding the two numbers when the effect is made.
    pub op: Op,
    /// Its numbers are read from the registers (CR 611.2d).
    pub from_regs: bool,
    /// The part's scope when its effect is read live, as the layer walk
    /// tests it each refresh (CR 611.2c, [`live`]); `None`: the record's
    /// locked scope.
    pub live: Option<Scope>,
    /// A "can't be blocked by" part: the blocker filter of its combat check
    /// (CR 509.1b), served by `Program::effect_block` for the record's one
    /// object. Boxed: a check is large and almost no part has one.
    pub block: Option<Box<gx_prog::combat::Check>>,
    /// Of the first part of an effect that lasts until it is paid for: that cost (CR 116.2c, 611.2a),
    /// served by `Program::end_cost`.
    pub end_cost: Option<gx_prog::spell::Pips>,
    /// A made trigger rule (CR 603.2d, 611.2b): the part has no rule bit and is a marker rules part
    /// (`Part.p` = `gx_core::control::combat::require::TRIGGERS_AGAIN`), read by `gx-core::trigger::again`.
    pub trigger_again: bool,
}

/// One routine's effects: effect `k`'s parts are part indices `k * 8 + i`.
pub type Table = Vec<Vec<EffectPart>>;

/// A card's effect tables, one per routine (`layout::Row::effects`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rows {
    /// The spell's routine.
    pub spell: Table,
    /// Each activated ability's, in order.
    pub abilities: Vec<Table>,
    /// Each triggered ability's, in order.
    pub triggers: Vec<Table>,
}

impl EffectPart {
    /// A part of a locked effect.
    pub const fn new(op: Op, from_regs: bool) -> Self {
        Self {
            op,
            from_regs,
            live: None,
            block: None,
            end_cost: None,
            trigger_again: false,
        }
    }
}

impl Rows {
    /// Part `part` of the table `t`.
    pub fn part(t: &Table, part: u8) -> Option<EffectPart> {
        let p = usize::from(part);
        t.get(p / SLOT)?.get(p % SLOT).cloned()
    }
}

/// The operand of an object a change names, for an op that reads it: the
/// source, a target register, or the object its source is attached to
/// (CR 115.1, 301.5f).
pub(crate) fn object_operand(o: &ObjRef, t: &mut Text<'_>) -> Result<String, Refusal> {
    Ok(match o {
        ObjRef::Source => "ctx.self".to_owned(),
        ObjRef::Target(i) => format!("r{i}"),
        ObjRef::AttachedToSource => {
            let r = t.reg()?;
            t.lines.push(format!(
                "GET r{r}, ctx.self, #{}",
                gx_prog::filter::prop::ATTACHED
            ));
            format!("r{r}")
        }
        // The source's card is a filter atom, never an effect's object.
        ObjRef::SourceCard => return Err("engine:effect source card".into()),
        // CR 400.7j: a paid object is read only as the power its leg wrote
        // to X, never as a change's object.
        ObjRef::Paid(_) => return Err("compile:paid object as an object (effect)".into()),
        // CR 608.2h, 303.4: the host now, or the one the source last had.
        ObjRef::AttachedToSourceLki => crate::routine::host_lki(t)?,
        ObjRef::SourceOf(i) => crate::routine::source_of(*i, t)?,
        ObjRef::GrantingObject | ObjRef::EventOther | ObjRef::RingBearer => named(*o, t)?,
        // CR 400.7, 400.7j, 611.2c: the register the move of target `i` left
        // holds the object it made (`exec::moved`).
        ObjRef::TargetBecame(_) if crate::toggle::on("target-became-effect-uses-source") => {
            "ctx.self".to_owned()
        }
        ObjRef::TargetBecame(i) => format!("r{i}"),
        ObjRef::SourceBecame => {
            return Err("engine:object after a move not built: effect object".into());
        }
        ObjRef::EventDestination => crate::routine::event_destination(t)?,
        // SK-E1 (seam 12-04): built by that lane.
        ObjRef::EventSubject => return Err("engine:event subject".into()),
        // #5518: read only as a set's excluded object (`routine::guards`).
        ObjRef::EventSpellSoleTarget => return Err("engine:event spell sole target".into()),
        // CR 701.40a, 406.1, 400.7, 608.2c: the register a manifest, top exile or return wrote.
        ObjRef::Manifested(k) => t.made_operand(*k)?,
        ObjRef::Exiled(k) => t.exiled_operand(*k)?,
        ObjRef::Returned(k) => t.returned_operand(*k)?,
        ObjRef::Picked(k) => t.picked_operand(*k)?,
        ObjRef::Moved(k) => t.moved_operand(*k)?,
        ObjRef::Bound(k) => t.bound_object(*k)?,
        // CR 301.5, 303.4, 608.2h: the host of a target or of the source's host.
        ObjRef::HostOfTarget(_) | ObjRef::HostOfSourceHost | ObjRef::HostOfBound(_) => {
            crate::routine::host_of(*o, t).unwrap_or_else(|| Err("compile:host".into()))?
        }
    })
}

/// The register of an object that the ability names and no operand holds yet: the one that gave the
/// ability, the other one of its event, or the controller's Ring-bearer.
fn named(o: ObjRef, t: &mut Text<'_>) -> Result<String, Refusal> {
    match o {
        ObjRef::GrantingObject => crate::routine::giver(t),
        ObjRef::EventOther => crate::routine::event_other(t),
        _ => crate::routine::ring_bearer(t),
    }
}

/// The first part of the routine's next table entry: one entry per
/// `ADD_EFFECT`, per `DELAY` (a delayed trigger's row, `routine::delayed_trigger`)
/// and per `REFLEX` (a reflexive trigger's row, `routine::reflexive`) emitted
/// so far, and one per copy whose exception gives it abilities, in [`crate::walk::all`] order.
pub(crate) fn next_part(t: &Text<'_>) -> Result<usize, Refusal> {
    let k = t
        .lines
        .iter()
        .filter(|l| match l.split_once(' ') {
            // One over an engine routine ("return it at the next end step") names no part.
            Some(("DELAY", over)) => over
                .split(", #")
                .nth(1)
                .and_then(|f| f.parse().ok())
                .is_some_and(gx_prog::delayed::is_program),
            Some((op, _)) => op == "ADD_EFFECT" || op == "REFLEX",
            None => false,
        })
        .count();
    let k = k + t.copies_given;
    if k >= MAX_EFFECTS {
        return Err("engine:effect count".into());
    }
    Ok(k * SLOT)
}

/// The refusal of a change that only a static ability makes.
fn not_built(what: &str) -> Refusal {
    format!("engine:{what} not built")
}

/// The parts of one effect; `regs` are the registers its X pump reads.
fn parts(
    x: &Continuous,
    regs: Option<(u8, u8)>,
    st: &Subtypes,
    granted: &mut Vec<Granted>,
) -> Result<Vec<EffectPart>, Refusal> {
    // CR 707.2, 613.2a: one `COPY_VALUE` fills the registers one copy part
    // reads, so two copy changes in one effect have no registers to share.
    let copies = crate::layout::copy::one(x)?.is_some();
    if copies && regs.is_some() {
        return Err("engine:effect copy registers".into());
    }
    if block::reg_count(x) > 1 || (block::needs_reg(x) && (regs.is_some() || copies)) {
        return Err("engine:effect X registers".into());
    }
    // A granted mana ability with a choice of types is one part per type
    // (`granted::grant_all`, CR 605.1a): its later parts follow the rest.
    let mut more = Vec::new();
    let out: Vec<EffectPart> = x
        .changes
        .iter()
        .filter(|c| !grant::is_self_enchant(x, c))
        .map(|c| {
            Ok(match c.clone() {
                Change::Pump {
                    power: Amount::Fixed(p),
                    toughness: Amount::Fixed(t),
                } => EffectPart::new(Op::ModPt { p, t }, false),
                // Layer 7c. Of `Times` each affected object gets +X/+Y, X and Y its power
                // and toughness, or twice them, as the effect begins (CR 701.10b,
                // 701.11b, 611.2c), read into the registers by `line` for each object.
                Change::Pump { .. } | Change::PumpExpr { .. } | Change::Times { .. } => {
                    let (p, t) = regs.ok_or("engine:effect two X pumps")?;
                    let (p, t) = (i16::from(p), i16::from(t));
                    EffectPart::new(Op::ModPt { p, t }, true)
                }
                // Layer 7b: the base size is the two registers (CR 611.2c, 613.4b).
                Change::SetBasePtExpr { power, toughness } => {
                    dynamic::set_base_part(regs, (power.is_some(), toughness.is_some()))?
                }
                Change::GrantKeyword(gx_ir::keyword::Keyword::Annihilator(n)) => {
                    let ab = Ability::Keyword(gx_ir::keyword::Keyword::Annihilator(n));
                    grant_part((&ab, x.duration), st, granted, &mut more)?
                }
                Change::GrantKeyword(k) => granted_keyword(k, st)?,
                Change::LoseKeyword(k) => EffectPart::new(
                    Op::RemoveKeywords(crate::statics::lost_keyword_bits(k)?),
                    false,
                ),
                Change::Control => EffectPart::new(Op::Control, false),
                Change::MonarchControls => return Err(not_built("control by the monarch")),
                Change::Rule(ref r) => block::rule_part(x, r, st, granted)?,
                // A seat's rules (CR 601.3e, 101.2, 104.2b, 104.3a, 121.3): an effect's
                // recipient is an object, so they have no home here.
                Change::FlashFor(_) | Change::ProhibitGameEnd { .. } | Change::NoDraws(_) => {
                    return Err("engine:player rule effect".to_owned());
                }
                Change::GrantAbility(a) => grant_part((&a, x.duration), st, granted, &mut more)?,
                // Layers 4, 6 and 7b from other cards: an effect reads them once, as it is
                // made (CR 611.2c), which the walk does not do.
                Change::SetPtFromLinked(_)
                | Change::AddTypesFromLinked(_)
                | Change::GainActivatedOf(_)
                | Change::GainLoyaltyOf(_)
                | Change::GainKeywordsOf(_) => return Err(not_built("abilities of a set")),
                // Layer 1a (CR 707.2, 613.1a): CORE-4 builds the copy part.
                Change::CopyOf(..) => EffectPart::new(crate::layout::copy::copy_of()?, true),
                // CR 611.2a: what an effect permits is a permission of its own (`cast_permit`).
                Change::PlayFromTop { .. }
                | Change::PlayFromTopGrant { .. }
                | Change::CastFromHandFree(_)
                | Change::PlayFromGraveyardPerType
                | Change::PlayLandsFromGraveyard(_)
                | Change::PlayLimited { .. }
                | Change::PlayFromExile { .. }
                | Change::PlayFromYards { .. }
                | Change::CostInstead { .. } => return m1p::permit::not_built(),
                Change::RetainMana(_) => return m1p::mana::not_built(),
                // A boast reduction is a static's, never a resolved effect's.
                Change::BoastCostLess { .. } => return Err("engine:boast reduction effect".into()),
                Change::PlayRevealed { .. } => return Err(not_built("revealed cards")),
                Change::NoLifeGain
                | Change::NoLifeLoss
                | Change::LookFaceDown
                | Change::LookExiled(_)
                | Change::CastCost { .. }
                | Change::CastEnters { .. } => return m1p::small::not_built(),
                Change::CantHaveKeyword(_) => return Err("engine:can't have for a duration".into()),
                Change::Cda(ref x) => chosen::cda_part(x, regs, st)?,
            })
        })
        .collect::<Result<_, Refusal>>()?;
    let mut out = with_more(merge::keywords(out), more)?;
    if copies_and_bars(&out) {
        return Err("engine:copy that gains a keyword".to_owned());
    }
    crate::cda::order_layer4(&mut out, |p| p.op);
    if let Duration::UntilPaid(m) = x.duration {
        grant::ends_when_paid(x, &m, &mut out)?;
    }
    Ok(out)
}

/// Whether one effect both copies and says what can't be had: what the record leaves out is in a register
/// of its copied value (CR 113.11).
fn copies_and_bars(parts: &[EffectPart]) -> bool {
    let bars =
        |p: &EffectPart| matches!(p.op, Op::AddKeywords(m) if gx_prog::cant_have::code(m) != 0);
    parts.iter().any(|p| matches!(p.op, Op::Copy { .. })) && parts.iter().any(bars)
}

/// One body's table, in the order [`line`] numbers its effects, nested
/// ones included ([`crate::walk::all`]).
pub(crate) fn table(b: &Body, st: &Subtypes) -> Result<Table, Refusal> {
    let mut scratch = Vec::new();
    let t = table_with(b, st, &mut scratch)?;
    // A grant names an index into the card's list: a scratch list has none.
    if scratch.is_empty() {
        Ok(t)
    } else {
        Err("engine:granted trigger nested".into())
    }
}

/// The part at which the effect `x`, what a permanent makes of others as they enter (CR 614.1c, 614.12),
/// starts in `spell`, the face's own table, to which it is added. It only adds to what they are (CR 205.1b)
/// or sets their size: the engine asks for such effects in any order, and reads no other of an object that
/// is still to enter.
pub(crate) fn others_enter(
    x: &Continuous,
    st: &Subtypes,
    spell: &mut Table,
) -> Result<u8, Refusal> {
    let b = Body {
        effects: vec![Effect::Continuous(x.clone())],
        ..Body::default()
    };
    let t = table(&b, st)?;
    let adds = |p: &EffectPart| {
        let plain = p.live.is_none() && p.block.is_none() && !p.from_regs;
        plain
            && matches!(
                p.op,
                Op::AddTypes(_) | Op::AddSubtypes(_) | Op::SetPt { .. }
            )
    };
    if spell.len() + t.len() > MAX_EFFECTS || t.len() != 1 || !t.iter().flatten().all(adds) {
        return Err("engine:others enter changed".into());
    }
    let part = u8::try_from(spell.len() * SLOT).map_err(|_| "engine:effect count")?;
    spell.extend(t);
    Ok(part)
}

/// The part at which `change`, the ability that the face's permanent enters with (CR 614.1c), starts in `spell`, the
/// face's own table, to which it is added; its rows go to `granted`.
pub(crate) fn enters_with(
    change: Change,
    st: &Subtypes,
    spell: &mut Table,
    granted: &mut Vec<Granted>,
) -> Result<u8, Refusal> {
    let x = Continuous {
        on: Recipient::Objects(ObjSet::One(ObjRef::Source)),
        changes: vec![change],
        duration: Duration::Indefinite,
    };
    let b = Body {
        effects: vec![Effect::Continuous(x)],
        ..Body::default()
    };
    let t = table_with(&b, st, granted)?;
    let plain = |p: &EffectPart| p.live.is_none() && p.block.is_none() && !p.from_regs;
    if spell.len() + t.len() > MAX_EFFECTS || t.len() != 1 || !t.iter().flatten().all(plain) {
        return Err("engine:enter ability".into());
    }
    let part = u8::try_from(spell.len() * SLOT).map_err(|_| "engine:effect count")?;
    spell.extend(t);
    Ok(part)
}

/// The part of the delayed trigger `d`: its row, among the card's granted ones (CR 603.7a).
fn delayed(
    d: &gx_ir::ability::DelayedTrigger,
    chooses: bool,
    st: &Subtypes,
    granted: &mut Vec<Granted>,
) -> Result<EffectPart, Refusal> {
    let a = Ability::Triggered {
        event: d.event.clone(),
        body: d.body.clone(),
    };
    let k = if d.hold.is_some() {
        crate::layout::granted::compile_held(&a, st, granted)?
    } else {
        crate::layout::granted::compile(&a, st, granted)?
    };
    if let Some(w) = crate::routine::delayed_trigger::waits(d) {
        crate::layout::granted::in_its_turn(granted, k, w)?;
    }
    // The choice of this resolution is gone with its object (CR 608.2c, 603.7c): a card name is the
    // number the trigger keeps (`routine::delayed_trigger`), and nothing else is handed on.
    if chooses
        && crate::layout::granted::trigger_filter(granted, k).is_some_and(|f| f.reads_chosen())
        && !crate::routine::delayed_trigger::keeps_name(d)
    {
        return Err(crate::filter::CHOSEN_SITE.into());
    }
    Ok(EffectPart::new(Op::GrantTrigger(k), false))
}

/// The exceptions of a copy that `e` makes (CR 707.9).
fn copy_except(e: &Effect) -> Option<&gx_ir::tokens::CopyExcept> {
    match e {
        Effect::CreateTokenCopies(k) => Some(&k.except),
        Effect::CreateTokenCopiesEach(k) => Some(&k.except),
        Effect::CopySpell(k) => Some(&k.except),
        Effect::Continuous(x) => crate::layout::copy::one(x).ok()?.map(|(_, e)| e),
        _ => None,
    }
}

/// The abilities that the exception of a copy `e` makes gives the copy (CR 707.9a).
fn copy_given(e: &Effect) -> &[Ability] {
    copy_except(e).map_or(&[], |x| &x.add_abilities)
}

/// The ops that name the abilities a copy exception gives, their rows among the card's granted ones;
/// a template holds [`gx_prog::copy::GIVEN`].
pub(crate) fn copy_ops(
    abilities: &[Ability],
    st: &Subtypes,
    granted: &mut Vec<Granted>,
) -> Result<Vec<Op>, Refusal> {
    let mut ops = Vec::new();
    for a in abilities {
        let mut more = Vec::new();
        ops.push(grant_part((a, Duration::Indefinite), st, granted, &mut more)?.op);
        ops.extend(more.into_iter().map(|p| p.op));
    }
    // Any other op is no ability a copiable value names.
    let named = |o: &Op| match o {
        Op::GrantTrigger(_) | Op::GrantActivated(_) => true,
        Op::GrantStatic(k) => crate::layout::granted::only_costs(granted, *k),
        _ => false,
    };
    if ops.len() > gx_prog::copy::GIVEN || !ops.iter().all(named) {
        return Err("engine:copy exception ability".into());
    }
    Ok(ops)
}

/// The replacement that `e` makes with a routine of its own in place of an event to come (CR 614.6, 614.11).
fn in_place_of_an_event(e: &Effect) -> Option<&gx_ir::ability::Repl> {
    match e {
        Effect::MakePrinted(x) => Some(&x.repl).filter(|r| crate::replace::drawn::run(r).is_some()),
        _ => None,
    }
}

/// The mark of the mana `e` adds, and the trigger it makes (CR 603.7a); `None` for any other.
fn when_spent(e: &Effect) -> Option<(&gx_ir::mana::Mark, &Body)> {
    use gx_ir::mana::Gives;
    let Effect::AddManaMarked(_, mark) = e else {
        return None;
    };
    match &mark.gives {
        Gives::Trigger(body) => Some((mark, body)),
        _ => None,
    }
}

/// Whether `e` takes a place of the effect table by itself.
fn has_part(e: &Effect) -> bool {
    !copy_given(e).is_empty()
        || matches!(
            e,
            Effect::Continuous(_)
                | Effect::DelayedTrigger(_)
                | Effect::Reflexive { .. }
                | Effect::Amass { .. }
                | Effect::KeywordAct(_)
                | Effect::GainControlThen(..)
        )
        || when_spent(e).is_some()
        || in_place_of_an_event(e).is_some()
        || matches!(e, Effect::MakeReplacement(x) if x.then.is_some())
        || seat::given(e).is_some()
        || crate::routine::exchange::part(e).is_some()
}

/// The effects of `e` with one part each: those of an ability it gives a player, or [`lone_part`].
fn lone_parts(
    e: &Effect,
    chooses: bool,
    st: &Subtypes,
    granted: &mut Vec<Granted>,
) -> Option<Result<Table, Refusal>> {
    let one = |p: EffectPart| vec![p];
    if let Some(x) = seat::given(e) {
        let ps = seat::parts(&x, chooses, st, granted);
        return Some(ps.map(|ps| ps.into_iter().map(one).collect()));
    }
    lone_part(e, st, granted).map(|p| p.map(|p| vec![one(p)]))
}

/// The part of an effect that makes one and no other, `None` for every other effect.
fn lone_part(
    e: &Effect,
    st: &Subtypes,
    granted: &mut Vec<Granted>,
) -> Option<Result<EffectPart, Refusal>> {
    // CR 614.11: a row no event triggers, which the replacement's body row names.
    if let Some(k) =
        in_place_of_an_event(e).and_then(|r| crate::replace::drawn::routine_row(r, st, granted))
    {
        return Some(k.map(|k| EffectPart::new(Op::GrantTrigger(k), false)));
    }
    if let Effect::MakeReplacement(x) = e
        && let Some(then) = &x.then
    {
        use crate::routine::reflexive::{in_place, row};
        let k = in_place(|| row(&then.text, None, st, granted));
        return Some(k.map(|k| EffectPart::new(Op::GrantTrigger(k), false)));
    }
    crate::routine::exchange::part(e)
}

/// The part that sets the power or the toughness (`sides`) of its object to what the X registers hold (CR 613.4b).
pub(crate) fn set_size(sides: (bool, bool)) -> Result<EffectPart, Refusal> {
    dynamic::set_base_part(Some(X_REGS), sides)
}

/// [`table`] with the card's granted list, which a grant part appends to.
pub(crate) fn table_with(
    b: &Body,
    st: &Subtypes,
    granted: &mut Vec<Granted>,
) -> Result<Table, Refusal> {
    spell_control::targets(b)?;
    let mut t = Table::new();
    let mut before: Option<&Effect> = None;
    let all = crate::walk::all(&b.effects);
    let chooses = (all.iter()).any(|e| {
        matches!(
            e,
            Effect::ChooseCreatureType(_) | Effect::ChooseCardName(..)
        )
    });
    for e in all {
        let prev = before.replace(e);
        if t.len() >= MAX_EFFECTS && has_part(e) {
            return Err("engine:effect count".into());
        }
        if let Effect::Continuous(x) = e {
            t.extend(continuous(x, st, granted)?);
        }
        if let Some(parts) = ring_parts(e).or_else(|| suspect::parts(e)) {
            t.push(parts);
        }
        // CR 707.9a: named by the copy's template alone, never applied as an effect.
        if !copy_given(e).is_empty() {
            t.push(copy_parts(e, st, granted)?);
        }
        if let Some(p) = lone_parts(e, chooses, st, granted) {
            t.extend(p?);
        }
        // CR 701.47a, 613.1d: the Army amass chooses becomes the subtype
        // (`routine::seam::amass`'s `ADD_EFFECT`).
        if let Effect::Amass { subtype, .. } = e {
            t.push(parts(&amass_type(subtype), None, st, granted)?);
        }
        // CR 610.3: the row of the event until which `e` exiles, named as a delayed trigger's is.
        let at = b.effects.iter().position(|x| std::ptr::eq(x, e));
        if let Some(ev) = at.and_then(|k| crate::routine::until::heard(b, k)) {
            let row = crate::layout::granted::returning(&ev, st, granted)?;
            t.push(
                row.into_iter()
                    .map(|op| EffectPart::new(op, false))
                    .collect(),
            );
        }
        // CR 603.7a: a delayed trigger's row, compiled onto the card's list of
        // unprinted rows; the part names it for `DELAY` (never applied).
        if let Effect::DelayedTrigger(d) = e {
            t.push(vec![delayed(d, chooses, st, granted)?]);
        }
        // CR 603.7a: the trigger of mana spent on a spell, a granted row; noted for `layout::riders`.
        if let Some((mark, body)) = when_spent(e) {
            let k = crate::routine::reflexive::row(body, None, st, granted)?;
            st.rider_note(crate::filter::RiderKey::Mark(mark.clone()), Some(k));
            t.push(vec![EffectPart::new(Op::GrantTrigger(k), false)]);
        }
        // CR 603.12: a reflexive trigger's row, put by `REFLEX` alone. The
        // instruction it follows is the one walked just before it
        // (`reflexive::check`); when that moved the source, "another" is the
        // card the source became (CR 400.7).
        if let Effect::Reflexive { body, .. } = e {
            let moved = prev.and_then(crate::routine::reflexive::source_moved_to);
            let k = crate::routine::reflexive::row(body, moved, st, granted)?;
            t.push(vec![EffectPart::new(Op::GrantTrigger(k), false)]);
        }
    }
    // The effects of one instruction can be two ([`of_set::tables`]).
    if t.len() > MAX_EFFECTS {
        return Err("engine:effect count".into());
    }
    Ok(t)
}

/// The parts of each effect that `x` makes.
fn continuous(
    x: &Continuous,
    st: &Subtypes,
    granted: &mut Vec<Granted>,
) -> Result<Vec<Vec<EffectPart>>, Refusal> {
    if let Some(of) = of_set::of(x) {
        of_set::note(of, st);
        return of_set::tables(x, of);
    }
    let doubles = has_double(x);
    if doubles && x_pump(x)?.is_some() {
        return Err("engine:effect two X pumps".into());
    }
    let regs = chosen::needs_regs(x, doubles)?.then_some(X_REGS);
    Ok(vec![live::scope(x, st, parts(x, regs, st, granted)?)?])
}

/// The abilities that the exception of the copy `e` makes gives (CR 707.9a), one place left for "this ability".
fn copy_parts(
    e: &Effect,
    st: &Subtypes,
    granted: &mut Vec<Granted>,
) -> Result<Vec<EffectPart>, Refusal> {
    let ops = copy_ops(copy_given(e), st, granted)?;
    let this = copy_except(e).is_some_and(|x| x.this_ability);
    if ops.len() + usize::from(this) > gx_prog::copy::GIVEN {
        return Err("engine:copy exception ability".into());
    }
    let parts = ops.into_iter().map(|op| EffectPart::new(op, false));
    Ok(parts.collect())
}

/// The Ring-bearer's two parts of a tempt (CR 701.54a, 701.54c): the marked
/// legendary part first (`replace_ring_bearer` reads the first), then the
/// rules mark; the owners' control part; `None` for any other effect.
fn ring_parts(e: &Effect) -> Option<Vec<EffectPart>> {
    // CR 613.1b: `routine::seam::owners` and `gain_control` parts read their seat from `r0`.
    if matches!(
        e,
        Effect::OwnersGainControl(_) | Effect::GainControlThen(..)
    ) {
        return Some(vec![EffectPart::new(Op::Control, true)]);
    }
    let Effect::KeywordAct(a) = e else {
        return None;
    };
    if !matches!(**a, KeywordAct::RingTempts(_)) {
        return None;
    }
    let first = if crate::toggle::on("ring-tempt-real-keeps-old-bearer") {
        Ring::Unmarked
    } else {
        Ring::Legendary
    };
    Some(vec![
        EffectPart::new(Op::RingBearer(first), false),
        EffectPart::new(Op::RingBearer(Ring::Rule), false),
    ])
}

/// The indefinite layer-4 effect amass gives the Army it chooses: it
/// becomes a `subtype` in addition to its other types (CR 701.47a, 613.1d).
fn amass_type(subtype: &str) -> Continuous {
    use gx_ir::cda::{Cda, CdaChange, Mode, Types};
    let change = CdaChange::CreatureTypes {
        mode: Mode::Add,
        set: Types::Listed(vec![subtype.to_owned()]),
    };
    Continuous {
        duration: gx_ir::continuous::Duration::Indefinite,
        changes: vec![Change::Cda(Box::new(Cda { change, cda: false }))],
        on: Recipient::Objects(ObjSet::One(ObjRef::Source)),
    }
}

/// A card's effect tables (`layout::compile` order: the spell, each
/// activated ability, each triggered ability).
pub fn rows(c: &Card, st: &Subtypes) -> Result<Rows, Refusal> {
    // A grant part here names its index in the card's granted list, before
    // `layout::compile` rebases it past the printed triggers: read these
    // tables for their shape; the compiled row's are the ones served.
    rows_with(c, st, &mut Vec::new())
}

/// [`rows`] with the card's granted list, which an effect's grant appends to
/// (numbered before the card's static grants, CR 113.10).
pub(crate) fn rows_with(
    c: &Card,
    st: &Subtypes,
    granted: &mut Vec<Granted>,
) -> Result<Rows, Refusal> {
    let mut r = Rows::default();
    // CR 607.2a, 603.11: the texts these effects have write the link the face or the paragraph reads.
    let _link = crate::routine::linked::face(c, st)?;
    for (i, a) in c.abilities.iter().enumerate() {
        let _paragraph = crate::routine::linked::paragraph(c, i, st);
        match a {
            Ability::Spell(b) => r.spell = table_with(b, st, granted)?,
            Ability::Activated { body, .. } => r.abilities.push(table_with(body, st, granted)?),
            Ability::Triggered { body, .. } => r.triggers.push(table_with(body, st, granted)?),
            // CR 607.2m: an ability after a word is a trigger row like any other.
            Ability::Anchored { ability, .. } => {
                if let Ability::Triggered { body, .. } = &**ability {
                    r.triggers.push(table_with(body, st, granted)?);
                }
            }
            _ => {}
        }
    }
    Ok(r)
}

/// The set registers a routine's text names, as its `regs` byte's high
/// nibble: one past the highest `sN` (02 "Set registers").
pub fn sets(lines: &[String]) -> u8 {
    // One past the highest set register an op names (`s0` to `s5`).
    let k = lines
        .iter()
        .flat_map(|l| l.split(|ch: char| !ch.is_ascii_alphanumeric()))
        .filter_map(|w| w.strip_prefix('s')?.parse::<u8>().ok())
        .filter(|&i| i < 6)
        .map(|i| i + 1)
        .max()
        .unwrap_or(0);
    // `MANIFEST ..., #2` (manifest dread, CR 701.62a) delivers its pick into `s0`.
    let dread = lines
        .iter()
        .any(|l| l.starts_with("MANIFEST ") && l.ends_with(", #2"));
    k.max(u8::from(dread)) << 4
}

/// Whether the effect `x` reads registers a line before its `ADD_EFFECT` loads: a size, a choice or a
/// copied value.
pub(crate) fn loads(x: &Continuous) -> Result<bool, Refusal> {
    Ok(chosen::reads(x)
        || of_set::of(x).is_some()
        || has_double(x)
        || x_pump(x)?.is_some()
        || crate::layout::copy::one(x)?.is_some()
        || block::needs_reg(x))
}

/// The duration code of `x`, an effect on what the put after it makes, and the line that loads the seat its
/// rule names (CR 508.1d, 611.2e). It reads nothing else as it is added.
pub(crate) fn entering(
    x: &Continuous,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(u16, Option<String>), Refusal> {
    // The put after it takes registers of its own below the seat's.
    const PUT: u8 = 3;
    let seat = block::needs_reg(x);
    let lone = matches!(&x.changes[..], [Change::Rule(_)]);
    if x.duration == Duration::Indefinite && !loads(x)? {
        return Ok((INDEFINITE, None));
    }
    if !(matches!(x.duration, Duration::Indefinite | Duration::EndOfTurn))
        || (loads(x)? && !(seat && lone))
        || seat && t.next + PUT > crate::rule::ATTACK_PLAYER_REG as u8
    {
        return Err("engine:entering effect registers".into());
    }
    let had = t.lines.len();
    if block::emit_reg(x, c, t)? {
        return Err("engine:entering effect registers".into());
    }
    let line = (t.lines.len() > had).then(|| t.lines.pop()).flatten();
    Ok((live::dur_code(x.duration, t.st)?, line))
}

/// The X pump's registers, loaded before its `ADD_EFFECT` reads them (CR
/// 107.3a, 611.2d), when the effect has one.
fn emit_pump(x: &Continuous, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if chosen::reads(x) {
        // The pump's registers are the same two.
        if has_double(x) || x_pump(x)?.is_some() {
            return Err("engine:effect X registers".into());
        }
        return chosen::load(c, t);
    }
    if let Some(dp) = x_pump(x)? {
        let (rp, rt) = X_REGS;
        // A target register past `rp` (a word's own were gathered, CR 608.2b) is read later.
        if t.held(c) > rp {
            return Err("engine:effect X registers".into());
        }
        let (p_op, t_op) = match dp {
            DynPump::X(p, ta) => {
                c.x |= p == Amount::X || ta == Amount::X;
                (operand(p), operand(ta))
            }
            DynPump::Expr(p, ta) => dynamic::operands(p, ta, c, t)?,
            // A set base size keeps a negative number (CR 107.1b).
            DynPump::Set(p, ta) => dynamic::set_operands(p, ta, c, t)?,
        };
        if t.next > rp {
            return Err("engine:effect X registers".into());
        }
        t.lines.push(format!("LOAD r{rp}, {p_op}"));
        t.lines.push(format!("LOAD r{rt}, {t_op}"));
        c.regs = c.regs.max(rt + 1);
    }
    Ok(())
}

/// A doubling over a set (CR 701.10b, 611.2c): one effect per object of the
/// set, each fixed at that object's size as the doubling begins; the records
/// are staged together, so none reads another's bonus. `set` is the loop
/// register, the set's filter operand and the excluded objects.
fn double_each(
    x: &Continuous,
    c: &mut Compiled,
    t: &mut Text<'_>,
    set: (u8, &str, &[ObjRef]),
    (part, dur): (usize, u16),
) -> Result<(), Refusal> {
    let (r, f, excluded) = set;
    if crate::layout::copy::one(x)?.is_some() {
        return Err("engine:effect copy registers".into());
    }
    let head = t.lines.len();
    t.lines.push(String::new());
    let skip_mark = t.next;
    let skips = emit_skips(t, r, excluded)?;
    t.release(skip_mark, c);
    load_size(x, &format!("r{r}"), c, t)?;
    t.lines.push(format!("ADD_EFFECT #{part}, r{r}, #{dur}"));
    let nx = t.lines.len();
    t.lines.push(format!("NEXT #{head}"));
    let end = t.lines.len();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_OBJ r{r}, {f}, #{end}");
    }
    patch_skips(&mut t.lines, &skips, nx);
    Ok(())
}

/// CR 608.2c: the set fill of an effect over a set reuses `s0`, where an
/// earlier move left what the pump counts, so such a pump is emitted before
/// the fill. Whether it was.
fn early_pump(x: &Continuous, c: &mut Compiled, t: &mut Text<'_>) -> Result<bool, Refusal> {
    let early = t.has_this_way_moves()
        && crate::layout::copy::one(x)?.is_none()
        && match x_pump(x)? {
            Some(DynPump::Expr(a, b)) => {
                [a, b].into_iter().any(crate::routine::targets::reads_moved)
            }
            Some(DynPump::Set(a, b)) => a
                .into_iter()
                .chain(b)
                .any(crate::routine::targets::reads_moved),
            _ => false,
        };
    if early {
        emit_pump(x, c, t)?;
    }
    Ok(early)
}

/// The fill's registers must not reach the pump registers an early pump loaded.
fn keep_pump_regs(early: bool, t: &Text<'_>) -> Result<(), Refusal> {
    if early && t.next > X_REGS.0 {
        return Err("engine:effect X registers".into());
    }
    Ok(())
}

/// The pump after the fill, unless [`early_pump`] already emitted it.
fn late_pump(
    x: &Continuous,
    early: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if early {
        return Ok(());
    }
    emit_pump(x, c, t)
}

fn emit_add(
    x: &Continuous,
    o: &str,
    (part, dur): (usize, u16),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    crate::routine::if_there(o, t, |t| {
        if block::emit_reg(x, c, t)? {
            block::emit_event_subject_add(o, (part, dur), c, t)
        } else {
            t.lines.push(format!("ADD_EFFECT #{part}, {o}, #{dur}"));
            Ok(())
        }
    })
}

/// Emits `x` on one resolved object operand `o`.
fn one_object(
    x: &Continuous,
    o: &str,
    (part, dur, doubles): (usize, u16, bool),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    // The affected object's register must survive the COPY_VALUE: it
    // is read again by ADD_EFFECT (CR 611.2d).
    if t.next > crate::layout::copy::COPY_REGS.0 && crate::layout::copy::one(x)?.is_some() {
        return Err("engine:effect copy registers".into());
    }
    crate::layout::copy::line(x, c, t)?;
    emit_pump(x, c, t)?;
    if doubles {
        load_size(x, o, c, t)?;
    }
    emit_add(x, o, (part, dur), c, t)
}

/// The effect that lasts on each of the objects an earlier instruction kept for as long as that one says: a
/// record for each of them (CR 608.2c, 611.2b, 611.2c). Refused: any other set, and a change of more than the rules.
fn each_of_picked(
    x: &Continuous,
    (part, dur): (usize, u16),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let Recipient::Objects(ObjSet::Moved(k)) = x.on else {
        return Err("engine:counter duration on a set".to_owned());
    };
    let rules = x.changes.iter().all(|c| matches!(c, Change::Rule(_)));
    if !rules || block::needs_reg(x) {
        return Err("engine:counter duration on a set".to_owned());
    }
    // Wrong compile (scenario mutant `CounterOfEachUnasked`, CR 611.2b): the end is never asked.
    let dur = match crate::toggle::on("counter-of-each-unasked") {
        true => INDEFINITE,
        false => dur,
    };
    crate::routine::mill_this_way::each_moved(k, &gx_ir::filter::Filter::Any, false, c, t, |o| {
        format!("ADD_EFFECT #{part}, {o}, #{dur}")
    })
}

/// The effect on what an earlier instruction moved or acted on, the set `s` read as `r` (CR 608.2c,
/// 611.2c): with a test, on those that pass it as the effect begins.
fn moved_recipient(
    x: &Continuous,
    (s, r): (&ObjSet, crate::routine::results::Read<'_>),
    at @ (part, dur, doubles): (usize, u16, bool),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    match r.card(t) {
        _ if r.filter.is_some() && !doubles => {
            let reg = crate::routine::sacrifice::free_set_past_library(t, "moved")?;
            t.lines.push(format!("SET_OP s{reg}, s{reg}, #0"));
            let mark = t.next;
            crate::routine::mill_this_way::collect_into(s, reg, c, t)?;
            t.release(mark, c);
            live::set_register(x, reg, (part, dur), c, t)
        }
        Some(reg) if r.filter.is_none() => one_object(x, &format!("r{reg}"), at, c, t),
        None if !doubles => live::set_register(x, r.set(t)?, (part, dur), c, t),
        _ => Err(crate::routine::results::THIS_WAY.into()),
    }
}

/// Emits one effect's ops: the set fill (if a set), the dynamic pump
/// registers (if any), and `ADD_EFFECT`. `k` is the effect's index in its
/// routine (count of earlier ones).
pub(crate) fn line(x: &Continuous, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let part = next_part(t)?;
    // CR 611.2a: what waits is a change of the rules; a value would be found now and hold later.
    if matches!(
        x.duration,
        Duration::DuringNextTurnOf(_) | Duration::DuringAddedCombat
    ) && !x.changes.iter().all(|c| matches!(c, Change::Rule(_)))
    {
        return Err("engine:next turn effect changes".to_owned());
    }
    // CR 611.2a, 109.4: "that creature ... during its controller's next turn", an effect on it alone.
    if let Duration::DuringNextTurnOf(PlayerRef::ControllerOf(o)) = x.duration
        && let Some(one) = live::on_that(x, o)
    {
        return line(&one, c, t);
    }
    if x.duration == Duration::DuringAddedCombat && !after_added_combat(t) {
        return Err("engine:effect of an added combat phase".to_owned());
    }
    let dur = live::duration(x.duration, live::one_of(&x.on), c, t)?;
    crate::routine::follow::check_until_cast(x.duration, t)?;
    // CR 611.2b: the counter is read on the one object of a record.
    if matches!(x.duration, Duration::WhileAffectedHasCounter(_))
        && !matches!(
            &x.on,
            Recipient::Target(_) | Recipient::Objects(ObjSet::One(_))
        )
    {
        return each_of_picked(x, (part, dur), c, t);
    }
    let dur = chosen::duration(dur, x);
    if let Some(of) = of_set::of(x) {
        return of_set::line(x, of, (part, dur), c, t);
    }
    let doubles = has_double(x);
    if let Recipient::Objects(s) = &x.on
        && let Some(r) = crate::routine::results::read(s)
    {
        return moved_recipient(x, (s, r), (part, dur, doubles), c, t);
    }
    match &x.on {
        Recipient::Target(i) => {
            crate::layout::copy::line(x, c, t)?;
            emit_pump(x, c, t)?;
            if doubles {
                load_size(x, &format!("r{i}"), c, t)?;
            }
            emit_add(x, &format!("r{i}"), (part, dur), c, t)?;
        }
        // CR 400.7a: a record of its own on the event's spell, which goes with it to the permanent
        // it becomes; the set of `objects_set` stays behind.
        Recipient::Objects(ObjSet::One(ObjRef::EventSubject)) => {
            crate::routine::evmember::each(c, t, |c, t, member| {
                one_object(x, member, (part, dur, doubles), c, t)
            })?;
        }
        Recipient::Objects(ObjSet::One(o)) => {
            one_object(x, &object_operand(o, t)?, (part, dur, doubles), c, t)?;
        }
        // CR 608.2c, 611.2c: or the group an earlier instruction acted on.
        Recipient::Objects(ObjSet::Affected(k)) if !doubles => {
            let reg = crate::routine::affected::reg(*k, c, t)?;
            live::set_register(x, reg, (part, dur), c, t)?;
        }
        // CR 611.2c, 111.1: the objects the last creation made, already in `s0`.
        Recipient::Objects(ObjSet::Created(_)) => {
            if crate::routine::created::gate(doubles, t)? {
                live::set_register(x, 0, (part, dur), c, t)?;
            }
        }
        Recipient::Objects(ObjSet::CreatedWhere(_, f)) if !doubles => {
            let reg = crate::routine::created::passing(f, c, t)?;
            live::set_register(x, reg, (part, dur), c, t)?;
        }
        // CR 508.1c: one record of all the targets, for it is about what is none of them.
        Recipient::Objects(ObjSet::Union(v)) if only_these(x) => {
            gather(v, t)?;
            live::set_register(x, 0, (part, dur), c, t)?;
        }
        Recipient::Objects(s) => objects_set(x, s, (part, dur, doubles), c, t)?,
        Recipient::Live(s) => live::line(x, s, part, dur, c, t)?,
        Recipient::Players(_) => return Err("EffectSubjects::Players".into()),
        Recipient::AttackedBy(_) => crate::routine::m1z_10::attacked_by()?,
        Recipient::PlayerOrPlaneswalker(_) => {
            return Err("engine:continuous effect on chosen recipient".into());
        }
    }
    Ok(())
}

/// Whether effect `x` says that its objects alone can attack (CR 508.1c): one record holds them all.
pub(crate) fn only_these(x: &Continuous) -> bool {
    use gx_ir::rule::Rule;
    let one = |c: &Change| matches!(c, Change::Rule(r) if **r == Rule::OnlyTheseAttack);
    matches!(x.changes.as_slice(), [c] if one(c))
}

/// The targets `v` in `s0`.
fn gather(v: &[ObjSet], t: &mut Text<'_>) -> Result<(), Refusal> {
    t.lines.push("SET_OP s0, s0, #0".into());
    for s in v {
        let ObjSet::One(o) = s else {
            return Err("engine:only these attack set".to_owned());
        };
        let o = object_operand(o, t)?;
        t.lines.push(format!("SET_ADD s0, {o}, #0"));
    }
    Ok(())
}

/// Whether the instruction before this one added a combat phase alone (CR 500.8), which the effect is of.
fn after_added_combat(t: &Text<'_>) -> bool {
    let id = crate::routine::m1p::combat::COMBAT_PHASE;
    let add = format!("ADD_COMBAT #{id},");
    t.lines.last().is_some_and(|l| l.starts_with(&add))
}

/// Emits an effect over an [`ObjSet`] (snapshot or event group): `NoCombatDamage`
/// on `EventGroup` attaches one per-object record so `assigns_none` matches `rec.scope`.
/// What a delayed trigger holds (CR 603.7c) is its event group.
fn objects_set(
    x: &Continuous,
    s: &ObjSet,
    (part, dur, doubles): (usize, u16, bool),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let s = match s {
        // Wrong compile (scenario mutant, CR 603.7c): nothing is held, so the effect is on nothing.
        ObjSet::Held if t.held && crate::toggle::on("held-effect-on-nothing") => return Ok(()),
        ObjSet::Held if t.held => &ObjSet::EventGroup,
        s => s,
    };
    if matches!(s, ObjSet::EventGroup)
        && x.changes.iter().any(
            |ch| matches!(ch, Change::Rule(r) if matches!(**r, gx_ir::rule::Rule::NoCombatDamage)),
        )
    {
        return crate::routine::evmember::each(c, t, |c, t, member| {
            one_object(x, member, (part, dur, doubles), c, t)
        });
    }
    let mark = t.next;
    let (f, excluded, seats) = if matches!(s, ObjSet::EventGroup) {
        (event_group_filter_ref(c), Vec::new(), Vec::new())
    } else {
        // CR 115.1, 109.5: "controlled by target player" is a guard
        // the loop tests per object against the target's seat.
        let (fl, ex, seats) = set_filter_seats(s)?;
        (filter_ref(c, &fl, t)?, ex, seats)
    };
    let seats = eval_guards(&seats, c, t)?;
    let r = t.reg()?;
    if doubles && !seats.is_empty() {
        return Err("engine:effect double target player".into());
    }
    if doubles {
        return double_each(x, c, t, (r, &f, &excluded), (part, dur));
    }
    let early_pump = early_pump(x, c, t)?;
    t.lines.push("SET_OP s0, s0, #0".into());
    let head = t.lines.len();
    t.lines.push(String::new());
    let mut skips = emit_skips(t, r, &excluded)?;
    skips.extend(emit_guards(r, &[], None, &seats, t)?);
    keep_pump_regs(early_pump, t)?;
    t.lines.push(format!("SET_ADD s0, r{r}, #0"));
    let nx = t.lines.len();
    t.lines.push(format!("NEXT #{head}"));
    let end = t.lines.len();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_OBJ r{r}, {f}, #{end}");
    }
    patch_skips(&mut t.lines, &skips, nx);
    t.release(mark, c);
    crate::layout::copy::line(x, c, t)?;
    late_pump(x, early_pump, c, t)?;
    let a = part as u16 | SET_SCOPE;
    t.lines.push(format!("ADD_EFFECT #{a}, ctx.self, #{dur}"));
    Ok(())
}
