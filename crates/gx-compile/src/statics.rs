//! `gx-compile::statics`: static abilities (CR 604) to layer parts.
//!
//! [`row`] compiles one `gx-ir` static ability into one [`StaticRow`]: one
//! [`PartRow`] per change, in printed order. A pump is a layer-7c part
//! (CR 613.4c), one of a fixed amount or of a count the walk takes
//! ([`Op::ModPtCount`], CR 107.1a), a keyword grant a layer-6 part
//! (CR 613.1f) and a control change on the attached object a layer-2 part
//! (CR 613.1b). The scope becomes the five tests the layer walk's filter has
//! today (`gx-view` `ce::part::Filter`): the source only, the object it is
//! attached to (CR 301.5f, 303.4m), card types (one of), the controller
//! relation and "other". A program maps a row onto `ce::part::Part` (this
//! crate has no `gx-view` edge; `gx-bench::real::statics` does it).
//!
//! What the walk cannot test refuses the card, one kind per filter atom
//! (`engine:static filter <atom>`: subtype, colour and the rest), so the
//! census counts what each next engine step would unlock. A tapped, attacking
//! or commander scope is a program filter the walk tests each refresh; a
//! power or toughness compare is one only in a rules-layer part, whose scope
//! reads the final values (CR 611.3a, 613.11).
//! An amount of X, or a computed amount that is not one count on both sides,
//! refuses as `engine:static amount`, a control change over a set or the
//! source as `engine:static control scope`, and a ninth static on a face as
//! `engine:static count` (routine ids leave room for eight).
//!
//! Design: [06-layers.md](../../../docs/hld/06-layers.md), [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::filter::{Refusal, Site, Subtypes, type_bit};
use gx_ir::change::{Amount, Change};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::keyword::Keyword;
use gx_ir::statics::{Scope as IrScope, StaticAbility, StaticCond};
use gx_prog::op::spec::chars_field as cf;

mod gate;

/// Statics a face may have: routine ids are `base + card * 8 + i`.
pub const MAX_STATICS: usize = 8;

/// The controller relation of a scope to the effect's controller.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Rel {
    /// Anyone's.
    #[default]
    Any,
    /// The effect's controller's (CR 109.5).
    You,
    /// An opponent's.
    Opponent,
}

/// Whom a part affects: the five tests of the layer walk's filter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Scope {
    /// Only the source itself.
    pub self_only: bool,
    /// The object the source is attached to (CR 301.5f, 303.4m).
    pub attached: bool,
    /// Card type bits (02-signature order) the object must have one of; 0 any.
    pub types_any: u16,
    /// Controller relation.
    pub ctl: Rel,
    /// Excludes the source ("other").
    pub other: bool,
    /// The whole scope as a program filter, tested beside the five tests
    /// when the scope needs an atom they lack (06 "Static scopes"). The five
    /// fields then stay at "any": the filter carries the type, the
    /// controller relation and "other" too.
    pub prog: Option<gx_prog::filter::Filter>,
}

impl Scope {
    const SET: Self = Self {
        self_only: false,
        attached: false,
        types_any: 0,
        ctl: Rel::Any,
        other: false,
        prog: None,
    };
}

/// What a part does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    /// Layer 7c: power and toughness change by these (CR 613.4c).
    ModPt {
        /// Power change.
        p: i16,
        /// Toughness change.
        t: i16,
    },
    /// Layer 6: gains these signature keyword bits (CR 613.1f).
    AddKeywords(u64),
    /// Layer 2: the effect's controller controls it (CR 613.1b).
    Control,
    /// Rules effects, after the layers (CR 613.11): the rule bits
    /// ([`crate::rule`]) the object gets.
    Rule(u8),
    /// Layer 7b: base power and toughness become these (CR 613.4b).
    SetPt {
        /// Power.
        p: i16,
        /// Toughness.
        t: i16,
    },
    /// Layer 4: adds these card types, 02-signature type bits (CR 613.1d).
    AddTypes(u16),
    /// Layer 4: the card types become these (CR 613.1d).
    SetTypes(u16),
    /// Layer 5: adds these colours, WUBRG bits 0 to 4 (CR 613.1e).
    AddColors(u8),
    /// Layer 5: the colours become these; none is colourless (CR 613.1e).
    SetColors(u8),
    /// Layer 6: loses all abilities (CR 613.1f).
    RemoveAll,
    /// Layer 7b: base power becomes this (CR 613.4b).
    SetPower(i16),
    /// Layer 7b: base toughness becomes this (CR 613.4b).
    SetToughness(i16),
    /// Layer 4: adds these subtype ids, 16 bits each (CR 613.1d, 205.3m).
    AddSubtypes(u64),
    /// Layer 4: adds the creature type its source chose as it entered (CR
    /// 607.2, 613.1d, 205.3m).
    AddChosenType,
    /// Layer 4: the creature types become these ids, 16 bits each; the
    /// other subtypes stay (CR 205.3m, 613.1d).
    SetCreatureTypes(u64),
    /// Layer 7a, a characteristic-defining ability (CR 604.3, 613.4a): base
    /// power and toughness each become `n`, the count `arg` names
    /// ([`crate::count`]): low 16 bits card types (0 any), bits 16..18 the
    /// relation (0 any, 1 you, 2 opponent), bit 18 (`COUNT_HAND`) counts the
    /// cards in the controller's hand instead, bit 19 (`COUNT_YARD`) the cards
    /// in graveyards, bit 20 (`COUNT_PLUS_YARD`) both the battlefield and the
    /// graveyards, bits 32..48 a subtype id the counted objects must have
    /// (0 none).
    SetPtCount(u64),
    /// Layer 7c: power and toughness each change by `n`, the count `arg`
    /// names (read as [`Op::SetPtCount`]'s; CR 613.4c, 107.1a), or by the
    /// greatest mana value among its controller's commanders in whatever
    /// zone they are (`COUNT_CMDR_MV`; CR 202.3, 903.3, 903.3e).
    ModPtCount(u64),
    /// Layer 7a, a characteristic-defining ability of a `*/N` card (CR 604.3,
    /// 208.2a, 613.4a): base power becomes `n`, the count `arg` names (read
    /// as [`Op::SetPtCount`]'s), and base toughness keeps its printed number.
    SetPowerCount(u64),
    /// Layer 7c: power and toughness each double the value the walk holds
    /// (CR 613.4c, 613.8b).
    Double,
    /// Layer 1a: the copiable values become the `CopyVal` its `COPY_VALUE`
    /// left in registers `p` and `t` when the effect was made (CR 707.2,
    /// 613.1a, 613.2a; `crate::layout::copy`).
    Copy {
        /// The register holding the `CopyVal`'s low 16 bits.
        p: u8,
        /// The register holding its high 16 bits.
        t: u8,
    },
    /// Layer 6: gains the triggered ability in `Row::triggers` at this index
    /// (CR 113.10, 613.1f). While a face compiles the value indexes its
    /// granted list; `layout::compile` rebases it onto the trigger list.
    GrantTrigger(u8),
    /// Layer 6: gains the activated ability in `Row::abilities` at this index
    /// (CR 113.10, 113.10a, 613.1f), rebased as [`Op::GrantTrigger`] is.
    GrantActivated(u8),
    /// Layer 7b: base size becomes the last linked creature card's under this
    /// link (CR 607.2a, 613.4b).
    SetPtLinked(u8),
    /// Layer 4: adds that card's creature types (CR 607.2a, 613.1d).
    AddTypesLinked(u8),
}

/// One layer part of a static.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PartRow {
    /// What it does.
    pub op: Op,
    /// Whom.
    pub scope: Scope,
    /// A count's second flag word (`gx_prog::count`'s `EXT_*`); 0 otherwise.
    pub ext: u16,
}

impl PartRow {
    /// A part with no count `ext` word.
    pub const fn plain(op: Op, scope: Scope) -> PartRow {
        PartRow { op, scope, ext: 0 }
    }
}

/// Runtime condition codes for [`StaticRow::cond`]: 0 is unconditional, 1 is
/// monarch (CR 726.5), 2 is ten or more permanents (CR 702.131b), 4 the source
/// untapped (CR 110.5), 5 a count of one card type (CR 611.3a), 6 a commander
/// its controller owns (CR 903.3), 7 a life total (CR 119.1), 8 an "unless"
/// on its own attack and block restrictions (CR 508.1c, 509.1b), 9 life
/// over the seat's starting total (CR 611.3a, 119.1, 103.4), 10 the source
/// attacking (CR 611.3a, 506.4) and 11 the controller's own turn (CR 102.1,
/// 500.1). Code 3 is the
/// view-level city's-blessing gate and has no `gx-ir` variant. Matches
/// `gx_view::ce::part::static_cond`; `gx-bench::real::statics` asserts the two
/// tables agree.
pub mod cond {
    /// Unconditional static ability.
    pub const NONE: u8 = 0;
    /// Applies only while some player is the monarch (CR 726.5).
    pub const MONARCH: u8 = 1;
    /// Ascend on a permanent: controller has ten or more permanents (CR 702.131b).
    pub const TEN_PERMANENTS: u8 = 2;
    /// Applies only while the static's source is untapped (CR 110.5).
    pub const SOURCE_UNTAPPED: u8 = 4;
    /// Applies only while its controller controls at least `n` permanents of a
    /// card type ([`StaticRow::arg`], CR 611.3a).
    pub const CONTROLS_AT_LEAST: u8 = 5;
    /// Applies only while its controller controls a commander it owns (CR 903.3).
    pub const CONTROLS_COMMANDER: u8 = 6;
    /// Applies only while its controller has at least `n` life
    /// ([`StaticRow::arg`], CR 119.1).
    pub const LIFE_AT_LEAST: u8 = 7;
    /// "Can't attack or block unless you control another creature with power
    /// `n` or greater" ([`StaticRow::arg`], CR 508.1c, 509.1b): combat checks
    /// it at declaration, never a layer entry.
    pub const UNLESS_OTHER_POWER: u8 = 8;
    /// Applies only while its controller has at least `n` more life than their
    /// starting life total ([`StaticRow::arg`] `(0, n)`, CR 611.3a, 119.1,
    /// 103.4): the seat fact `START_LIFE` is the base.
    pub const LIFE_OVER_START: u8 = 9;
    /// Applies only while the static's source is attacking (CR 611.3a, 506.4).
    pub const SOURCE_ATTACKING: u8 = 10;
    /// Applies only while its controller is the active player (CR 102.1,
    /// 500.1, 611.3a).
    pub const DURING_YOUR_TURN: u8 = 11;
    /// Applies only while the controller of the static's host (the object its
    /// source is attached to) is the monarch (CR 726.2, 611.3a).
    pub const HOST_CONTROLLER_MONARCH: u8 = 12;
    /// Applies only while the controller of the static's host is not the
    /// monarch, or nobody is (CR 726.2, 611.3a).
    pub const HOST_CONTROLLER_NOT_MONARCH: u8 = 13;
    /// Applies only while its controller has at least `n` cards of a card-type
    /// mask (`0`: any card) in their own graveyard ([`StaticRow::arg`],
    /// CR 611.3a, 404.1).
    pub const YARD_AT_LEAST: u8 = 14;
    /// Applies only while some card exiled with the source under link `n`
    /// ([`StaticRow::arg`] `(0, n)`) is a creature card (CR 607.2a, 611.3a).
    pub const LINKED_CREATURE_CARD: u8 = 15;
    /// Applies only while its controller's this-turn tally ([`StaticRow::arg`]
    /// `(id, n)`) is at least `n` (CR 611.3a, 500.4).
    pub const TURN_HISTORY: u8 = 16;
}

/// One static ability: its parts, in printed order, and its condition code.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct StaticRow {
    /// One per change.
    pub parts: Vec<PartRow>,
    /// Condition code ([`cond`]): `0` unconditional, `1` monarch (CR 726.5),
    /// `2` ten or more permanents (CR 702.131b), `4` source untapped
    /// (CR 110.5), `5` a count of one card type (CR 611.3a), `6` a commander
    /// its controller owns (CR 903.3), `7` a life total (CR 119.1), `8` an
    /// "unless" (CR 508.1c, 509.1b), `9` life over the starting total
    /// (CR 611.3a, 119.1, 103.4), `10` the source attacking (CR 506.4) and
    /// `11` the controller's own turn (CR 102.1, 500.1), `12` the host's
    /// controller is the monarch and `13` it is not (CR 726.2), `14` a count
    /// of cards in its controller's graveyard (CR 611.3a, 404.1).
    pub cond: u8,
    /// The condition's argument: a card-type mask in `Face::types`' bit order
    /// ([`crate::filter::type_bit`]) and `n` (CR 611.3a, 119.1, 508.1c,
    /// 509.1b); `(0, 0)` for every other code.
    pub arg: (u16, u8),
    /// Whether this static is Ascend on a permanent (CR 702.131b).
    pub ascend: bool,
    /// The filter a `CONTROLS_AT_LEAST` count tests past its type mask: "as
    /// long as you control a [filter]" (CR 611.3a, 109.4; [`gate`]).
    pub cond_filter: Option<gx_prog::filter::Filter>,
    /// Whether this static works from its owner's graveyard instead of the
    /// battlefield (CR 113.6b, 604.2; [`crate::cycling::yard_static`]).
    pub yard: bool,
}

/// A face's static abilities, in printed order (`layout::Row::statics`).
pub type Rows = Vec<StaticRow>;

/// The refusal of the damage-history filter in a static's scope (CR 510.2).
const HISTORY_IN_STATIC: &str = "engine:history filter in a static";

fn atom(why: &str) -> Refusal {
    format!("engine:static filter {why}")
}

const EMPTY_ANY_OF: &str = "empty any of";
const CONTRADICTORY: &str = "contradictory controllers";

/// Folds one conjunct of a set's filter into `s`, or names the atom the
/// walk cannot test.
fn conjunct(f: &Filter, s: &mut Scope) -> Result<(), Refusal> {
    let types = |v: &[Filter]| {
        v.iter().try_fold(0u16, |m, x| match x {
            Filter::Type(t) => Some(m | 1 << type_bit(*t)),
            _ => None,
        })
    };
    match f {
        Filter::Any | Filter::Permanent | Filter::Zone(Zone::Battlefield) => {}
        Filter::AllOf(v) => v.iter().try_for_each(|x| conjunct(x, s))?,
        Filter::Type(t) if s.types_any == 0 || s.types_any == 1 << type_bit(*t) => {
            s.types_any = 1 << type_bit(*t);
        }
        Filter::Type(_) => return Err(atom("two types")),
        Filter::AnyOf(v) if v.is_empty() => return Err(atom(EMPTY_ANY_OF)),
        Filter::AnyOf(v) => match types(v) {
            Some(m) if s.types_any == 0 => s.types_any = m,
            Some(_) => return Err(atom("two types")),
            None => return Err(atom("any of")),
        },
        Filter::Controller(r @ (Relation::You | Relation::Opponent)) => {
            let want = if *r == Relation::You {
                Rel::You
            } else {
                Rel::Opponent
            };
            if s.ctl != Rel::Any && s.ctl != want {
                return Err(atom(CONTRADICTORY));
            }
            s.ctl = want;
        }
        Filter::Controller(_) => return Err("engine:target player not built".into()),
        Filter::Not(b) if **b == Filter::SameObject(ObjRef::Source) => s.other = true,
        Filter::Not(_) => return Err(atom("not")),
        Filter::Subtype(_) => return Err(atom("subtype")),
        Filter::Supertype(_) => return Err(atom("supertype")),
        Filter::Colour(_) | Filter::Colourless | Filter::Multicoloured => {
            return Err(atom("colour"));
        }
        Filter::Owner(_) => return Err(atom("owner")),
        Filter::Zone(_) => return Err(atom("zone")),
        Filter::SameObject(_) => return Err(atom("same object")),
        Filter::Compare(..) => return Err(atom("compare")),
        Filter::Tapped => return Err(atom("tapped")),
        Filter::Attacking => return Err(atom("attacking")),
        Filter::Blocking => return Err(atom("blocking")),
        Filter::Token => return Err(atom("token")),
        Filter::Card => return Err(atom("card")),
        Filter::Keyword(_) => return Err(atom("keyword")),
        Filter::Spell => return Err(atom("spell")),
        Filter::Commander => return Err(atom("commander")),
        // The program filter reads the source's choice (CR 607.2).
        Filter::ChosenType | Filter::ChosenColour => return Err(atom("chosen")),
        Filter::AttackingPlayer(_) => return Err("engine:attacking player not built".into()),
        // CR 122.1, 611.3a: a count of counters is no walk test; the program
        // scope counts them (`program_scope`, FILT-14).
        Filter::Counters { .. } => return Err(atom("counters")),
        // CR 510.2 (M1S-7): the damage record is read where an ability runs, with
        // the source's seat mask; a static's affected set is read with none.
        Filter::DealtDamageToControllerBySource => {
            return Err(HISTORY_IN_STATIC.into());
        }
        // CORE-1 (seam CORE): CORE-2 builds the linked-exile atom.
        Filter::AttackedControllerThisCombat => {
            return Err("engine:attacked controller this combat not built".into());
        }
        Filter::ExiledWith { link } => {
            crate::routine::linked::exiled_with(*link)?;
        }
        // CR 712.6: the walk tests no status atom; refused by name.
        Filter::Transformed => return Err(atom("transformed")),
    }
    Ok(())
}

/// The refusal of a change that makes no layer part here: a flash grant (a
/// seat's rule, CR 601.3e), the player prohibition of a game end (its
/// subject is a seat, `crate::replace::game_end`; CR 101.2, 104.3a, 104.2b)
/// and the layer parts seam M1-IR2 appended.
fn no_part(c: &Change) -> Refusal {
    match c {
        Change::ProhibitGameEnd { .. } => "engine:prohibit game end scope",
        Change::CopyOf(_) => "engine:copy of not built",
        _ => "engine:player rule scope",
    }
    .to_owned()
}

/// The scope of a battlefield set whose filter has an atom past the walk's
/// five tests: the whole filter as a program filter, tested on each member
/// the walk considers (CR 611.3a). An atom whose data changes without a walk
/// refuses: a power or toughness compare in a part whose own layer reads it
/// (a layer 1 to 7 dependency, CR 613.8). Tapped, attacking and blocking
/// (CR 506.4) are served: `chars` walks a slot whose status alone moved while
/// such a filter is live (`gx-view` `ce::head::special::STATUS_SCOPE`). The
/// commander marker (CR 903.3) is written at setup and kept across a zone
/// move, so it never moves without a walk either, and a member's counters
/// (CR 122.1) are a `chars` slot input.
///
/// A power or toughness compare is a refusal only outside a rules-layer part:
/// the rules layer applies after every other continuous effect (CR 613.11), so
/// its scope reads the final values and nothing it does feeds back into them.
/// `rules_only` is [`all_rules`] of the static's changes, decided by [`row`].
fn program_scope(filter: &Filter, st: &Subtypes, rules_only: bool) -> Result<Scope, Refusal> {
    // CR 122.1: `chars` counts a member's counters as it tests the filter, and
    // a counter put or removed dirties the slot's `COUNTERS`, a `chars` slot
    // input, so the walk re-tests it (FILT-14). No static sets counters, so a
    // scope that reads them is no layer dependency (CR 613.8).
    let pf = crate::filter::compile_with(filter, Site::Other, st, crate::filter::fills::SCOPE)?;
    // CR 510.2: a scope is read with no seat mask, so a history atom would never hold.
    if pf.reads_mark() {
        return Err(HISTORY_IN_STATIC.into());
    }
    if pf.chars_reads & cf::CHARS_PT != 0 && !rules_only {
        return Err(atom("compare"));
    }
    Ok(Scope {
        prog: Some(pf),
        ..Scope::SET
    })
}

/// Whether every change of the static is one rules-layer part (`Op::Rule`,
/// CR 613.11). A static with no change is no rules-layer part, and a combat
/// tax is a check read at a declaration, not a layer part (CR 508.1c). A
/// blocker rule (`BlockedBy`, `MaxBlockers`, `CantBlock`, CR 509.1b) is a check too, whose
/// own `who` reads the attacker at the declaration: its scope may compare
/// power or toughness like a rules part's.
fn all_rules(s: &StaticAbility) -> bool {
    !s.changes.is_empty()
        && s.changes.iter().all(|c| {
            matches!(
                c,
                Change::BlockedBy(_) | Change::MaxBlockers(_) | Change::CantBlock(_)
            ) || matches!(c, Change::Rule(x)
                    if !crate::player_rule::is_seat_rule(x) && !crate::combat::is_tax(x))
        })
}

/// The layer scope of the static: a static of blocker rules only makes
/// combat checks, each of which compiles its own subject (`crate::combat`),
/// so no layer part reads a scope for it.
fn layer_scope(s: &StaticAbility, st: &Subtypes) -> Result<Scope, Refusal> {
    if blocker_rules_only(s) {
        Ok(Scope::SET)
    } else {
        scope(&s.scope, st, all_rules(s))
    }
}

/// The combat check of a `BlockedBy` or `CantBlock` change `c` of static `s`
/// (CR 509.1b): a check carries no layer condition.
fn blocker_check(
    c: &Change,
    s: &StaticAbility,
    st: &Subtypes,
) -> Result<gx_prog::combat::Check, Refusal> {
    if s.cond.is_some() {
        return Err("engine:blocked by condition".to_owned());
    }
    match c {
        Change::CantBlock(f) => crate::combat::cant_block(f, &s.scope, st),
        Change::BlockedBy(f) => crate::combat::blocked_by(f, &s.scope, st),
        _ => Err("engine:blocked by scope".to_owned()),
    }
}

/// Whether every change of the static is a blocker rule (CR 509.1b), a
/// combat check that compiles its own subject.
fn blocker_rules_only(s: &StaticAbility) -> bool {
    !s.changes.is_empty()
        && s.changes.iter().all(|c| {
            matches!(
                c,
                Change::BlockedBy(_) | Change::MaxBlockers(_) | Change::CantBlock(_)
            )
        })
}

/// The scope of a static on the battlefield (CR 611.3a). `rules_only` says
/// every change is a rules-layer part, which may narrow by a power or
/// toughness compare ([`program_scope`]).
fn scope(s: &IrScope, st: &Subtypes, rules_only: bool) -> Result<Scope, Refusal> {
    Ok(match s {
        IrScope::This | IrScope::Objects(ObjSet::One(ObjRef::Source)) => Scope {
            self_only: true,
            ..Scope::SET
        },
        IrScope::Attached | IrScope::Objects(ObjSet::One(ObjRef::AttachedToSource)) => Scope {
            attached: true,
            ..Scope::SET
        },
        IrScope::Objects(ObjSet::One(_)) => return Err(atom("target")),
        IrScope::Objects(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter,
        }) => {
            let mut out = Scope::SET;
            match conjunct(filter, &mut out) {
                Ok(()) => out,
                // Another zone stays a refusal: the walk is the battlefield's.
                Err(why)
                    if why == atom("zone")
                        || why == atom("spell")
                        || why == atom(EMPTY_ANY_OF)
                        || why == atom(CONTRADICTORY) =>
                {
                    return Err(why);
                }
                Err(_) => program_scope(filter, st, rules_only)?,
            }
        }
        IrScope::Objects(ObjSet::Zone { .. }) => return Err(atom("zone")),
        // A union of zones is not a scope the single-battlefield walk reads.
        IrScope::Objects(ObjSet::Union(_)) => return Err(atom("zone")),
        IrScope::Objects(ObjSet::EventGroup) => return Err(atom("event group")),
        IrScope::Objects(ObjSet::Created(_)) => return Err(atom("created objects")),
        IrScope::Objects(ObjSet::ChosenUpTo(_)) => return Err(atom("chosen objects")),
        // CHUNK-m1thisway (seam M1-IR2): objects an effect moved are no scope.
        IrScope::Objects(ObjSet::Moved(_) | ObjSet::MovedWhere(..) | ObjSet::Found(_)) => {
            return Err(atom("moved objects"));
        }
        // A seat subject is not a layer scope: it compiles to a player rule
        // (`crate::player_rule`) or, under this path, refuses.
        IrScope::Players(_) => return Err("engine:player rule scope".to_owned()),
    })
}

/// The combat checks' flags for a static's condition. A check carries a
/// game-state condition on its own flags, read at the declaration (CR 604.3,
/// 611.3a): "while this is untapped" and "while this is attacking" are the two
/// the engine serves, and any other condition would be charged always.
fn tax_flags(s: &StaticAbility) -> Result<u8, Refusal> {
    let taxed = |c: &Change| matches!(c, Change::Rule(x) if crate::combat::is_tax(x));
    if !s.changes.iter().any(taxed) {
        return Ok(0);
    }
    Ok(match s.cond {
        None => 0,
        Some(StaticCond::SourceUntapped) => gx_prog::combat::flags::SOURCE_UNTAPPED,
        Some(StaticCond::SourceAttacking) => gx_prog::combat::flags::SOURCE_ATTACKING,
        Some(_) => return Err("engine:combat tax condition".to_owned()),
    })
}

/// The condition code and argument of a static ([`StaticRow::cond`]).
fn cond_arg(
    c: Option<&StaticCond>,
    no_parts: bool,
    tax_flags: u8,
) -> Result<(u8, (u16, u8)), Refusal> {
    Ok(match c {
        None => (cond::NONE, (0, 0)),
        Some(StaticCond::Monarch) => (cond::MONARCH, (0, 0)),
        Some(StaticCond::TenPermanents) => (cond::TEN_PERMANENTS, (0, 0)),
        // A tax reads "while this is untapped" and "while this is attacking"
        // off its checks' flags; a static with layer parts keeps the code
        // for the walk too (CR 611.3a).
        Some(StaticCond::SourceUntapped) if no_parts && tax_flags != 0 => (cond::NONE, (0, 0)),
        Some(StaticCond::SourceUntapped) => (cond::SOURCE_UNTAPPED, (0, 0)),
        Some(StaticCond::SourceAttacking) if no_parts && tax_flags != 0 => (cond::NONE, (0, 0)),
        Some(StaticCond::SourceAttacking) => (cond::SOURCE_ATTACKING, (0, 0)),
        Some(&StaticCond::ControlsAtLeast(t, n)) => {
            (cond::CONTROLS_AT_LEAST, (1 << type_bit(t), n))
        }
        Some(StaticCond::ControlsCommander) => (cond::CONTROLS_COMMANDER, (0, 0)),
        Some(&StaticCond::LifeAtLeast(n)) => (cond::LIFE_AT_LEAST, (0, n)),
        Some(&StaticCond::LifeOverStart(n)) => (cond::LIFE_OVER_START, (0, n)),
        Some(&StaticCond::NoOtherPower(n)) => (cond::UNLESS_OTHER_POWER, (0, n)),
        Some(StaticCond::DuringYourTurn) => (cond::DURING_YOUR_TURN, (0, 0)),
        // CR 726.2, 611.3a: read by the view from the host's controller.
        Some(StaticCond::HostControllerIsMonarch) => (cond::HOST_CONTROLLER_MONARCH, (0, 0)),
        Some(StaticCond::HostControllerNotMonarch) => (cond::HOST_CONTROLLER_NOT_MONARCH, (0, 0)),
        // CR 607.2a, 611.3a: the link number rides in the argument.
        Some(&StaticCond::LinkedCreatureCard(n)) => (cond::LINKED_CREATURE_CARD, (0, n)),
        // CR 611.3a, 109.4: a count over any type, its filter beside the
        // row (`gate`).
        Some(&StaticCond::ControlsWhere { n, .. }) => (cond::CONTROLS_AT_LEAST, (0, n)),
        // CR 611.3a, 404.1: cards of a type mask in the controller's graveyard.
        Some(StaticCond::YardAtLeast { filter, n }) => {
            (cond::YARD_AT_LEAST, (gate::yard_mask(filter)?, *n))
        }
        // CR 611.3a, 500.4: the controller's tally id rides in the mask.
        Some(&StaticCond::TurnHistory(h, n)) => {
            let own = PlayerSet::One(PlayerRef::You);
            let id = crate::routine::m1p::history::activation_tally(&own, h)?;
            (cond::TURN_HISTORY, (id, n))
        }
    })
}

/// Compiles one static ability. The program's subtype ids number a scope's
/// program filter (06 "Static scopes"). A combat tax appends its check to
/// `combat` (`crate::combat`) instead of a layer part. A granted ability
/// refuses here: it needs the card's list ([`row_with`]).
pub fn row(
    s: &StaticAbility,
    st: &Subtypes,
    combat: &mut Vec<gx_prog::combat::Check>,
) -> Result<StaticRow, Refusal> {
    let mut scratch = Vec::new();
    let r = row_with(s, st, combat, &mut scratch)?;
    // A grant with no card list to hold it has no routine to serve.
    if scratch.is_empty() {
        Ok(r)
    } else {
        Err("engine:granted ability kind".to_owned())
    }
}

/// CR 614.12: an entering permanent is tested against a "loses all abilities"
/// scope before it has counters, so that scope may not count them.
fn counter_site(sc: &Scope, parts: &[PartRow]) -> Result<(), Refusal> {
    if sc.prog.is_some_and(|f| f.reads_counters()) && parts.iter().any(|p| p.op == Op::RemoveAll) {
        return Err(crate::filter::COUNTER_SITE.into());
    }
    Ok(())
}

/// [`row`] with the card's granted triggers: a static that grants a
/// triggered ability (CR 113.10) compiles it onto `granted`.
pub fn row_with(
    s: &StaticAbility,
    st: &Subtypes,
    combat: &mut Vec<gx_prog::combat::Check>,
    granted: &mut Vec<crate::layout::granted::Granted>,
) -> Result<StaticRow, Refusal> {
    let sc = layer_scope(s, st)?;
    let tax_flags = tax_flags(s)?;
    let mut parts = Vec::new();
    for c in &s.changes {
        let op = match c.clone() {
            Change::Pump {
                power: Amount::Fixed(p),
                toughness: Amount::Fixed(t),
            } => Op::ModPt { p, t },
            Change::GrantKeyword(k) => {
                match k {
                    Keyword::Devoid => return Err("engine:granted devoid".to_owned()),
                    Keyword::Toxic(_) => return Err("engine:granted toxic".to_owned()),
                    // A layer-6 part carries a colours mask, not a filter: a
                    // granted non-colour protection quality has no home yet.
                    Keyword::ProtectionFrom(_) => {
                        return Err("engine:granted protection quality".to_owned());
                    }
                    _ => {}
                }
                let m = crate::layout::granted_bits(k);
                if m == 0 {
                    return Err("engine:keyword bit".to_owned());
                }
                Op::AddKeywords(m)
            }
            Change::Control if sc.attached => Op::Control,
            Change::Control => {
                return Err("engine:static control scope".to_owned());
            }
            Change::PumpExpr {
                ref power,
                ref toughness,
            } => {
                parts.push(crate::count::pump_part(power, toughness, st, sc)?);
                continue;
            }
            Change::Pump { .. } => return Err("engine:static amount".to_owned()),
            Change::Double => Op::Double,
            Change::GrantAbility(ref a) => {
                let ops = crate::layout::granted::grant_all(a, st, granted)?;
                parts.extend(ops.into_iter().map(|op| PartRow::plain(op, sc)));
                continue;
            }
            // A characteristic-defining or rule change: its family's part.
            Change::Cda(ref x) => {
                parts.push(crate::cda::part(x, &sc, st)?);
                continue;
            }
            // A rule of a seat is not a layer part (`crate::player_rule`); its
            // subject must be the player, which this path is not.
            Change::Rule(ref x) if crate::player_rule::is_seat_rule(x) => {
                return Err("engine:player rule scope".to_owned());
            }
            // A flash grant's subject is a seat too (CR 601.3e); seam M1-IR2's
            // two changes (M1S-4, M1L-22) are built by their lanes. A layer-1a
            // copy (CR 707.2, 613.1a) keeps refusing as a static: a walk part
            // has no `COPY_VALUE` to read; `crate::layout::copy` builds the
            // copy a resolving effect makes.
            Change::FlashFor(_) | Change::ProhibitGameEnd { .. } | Change::CopyOf(_) => {
                return Err(no_part(c));
            }
            // CR 607.2a, 613.4b, 613.1d: the source's own size and types, from
            // the last card exiled with it; no other scope reads a link.
            Change::SetPtFromLinked(_) | Change::AddTypesFromLinked(_) if !sc.self_only => {
                return Err("engine:linked part scope".to_owned());
            }
            Change::SetPtFromLinked(n) => Op::SetPtLinked(n),
            Change::AddTypesFromLinked(n) => Op::AddTypesLinked(n),
            // A tax on declaring attackers or blockers: a combat check.
            Change::Rule(ref x) if crate::combat::is_tax(x) => {
                combat.push(crate::combat::check(x, &sc, tax_flags)?);
                continue;
            }
            // "The objects can't be blocked by objects that pass the filter"
            // (CR 509.1b): a combat check, never a layer part, since every
            // `chars` bit this would need is taken.
            // "Can't block ..." is the same check read from the attacker's
            // side (`crate::combat::cant_block`).
            Change::BlockedBy(_) | Change::CantBlock(_) => {
                combat.push(blocker_check(c, s, st)?);
                continue;
            }
            // "Can't be blocked by more than `n` creatures" (CR 509.1b): the
            // same kind of combat check, with the limit in its pips.
            Change::MaxBlockers(n) => {
                if s.cond.is_some() {
                    return Err("engine:blocked by condition".to_owned());
                }
                combat.push(crate::combat::max_blockers(n, &s.scope, st)?);
                continue;
            }
            // M1P-0b (seam M1P): the permit, mana and small lanes build these.
            Change::PlayFromTop { .. }
            | Change::PlayFromTopGrant { .. }
            | Change::CastFromHandFree(_)
            | Change::PlayFromGraveyardPerType
            | Change::RetainMana(_)
            | Change::NoLifeGain => crate::routine::m1p::change(c)?,
            Change::Rule(ref x) => {
                parts.push(crate::rule::part(x, &sc)?);
                continue;
            }
        };
        parts.push(PartRow::plain(op, sc));
    }
    // CR 614.12: an entering permanent is tested against a "loses all
    // abilities" scope before it has counters (`gx-core`
    // `act::entering::remove_all`), so that scope may not count them.
    counter_site(&sc, &parts)?;
    let (cond, arg) = cond_arg(s.cond.as_ref(), parts.is_empty(), tax_flags)?;
    let cond_filter = match &s.cond {
        Some(StaticCond::ControlsWhere { filter, .. }) => Some(gate::filter(filter, &parts, st)?),
        _ => None,
    };
    Ok(StaticRow {
        ascend: cond == cond::TEN_PERMANENTS && parts.is_empty(),
        parts,
        cond,
        arg,
        cond_filter,
        yard: false,
    })
}
