//! `gx-compile::statics`: static abilities (CR 604) to layer parts.
//!
//! [`row`] compiles one `gx-ir` static ability into one [`StaticRow`]: one
//! [`PartRow`] per change, in printed order (within layer 4, card-type parts
//! precede subtype parts so CR 205.3d tests against the types the same
//! ability grants). A pump is a layer-7c part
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
//! An amount of X, or a computed amount that is no count on a side,
//! refuses as `engine:static amount`, a control change over a set or the
//! source as `engine:static control scope`, and a ninth static on a face as
//! `engine:static count` (routine ids leave room for eight).
//!
//! Design: [06-layers.md](../../../docs/hld/06-layers.md), [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::filter::{Refusal, Site, Subtypes, type_bit};
use crate::rule::Kind as RuleKind;
use gx_ir::change::{Amount, Change};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::keyword::Keyword;
use gx_ir::rule::Rule;
use gx_ir::statics::{Scope as IrScope, StaticAbility, StaticCond};
use gx_prog::op::spec::chars_field as cf;
use gx_prog::spell::tally::watch_local;

mod conjunct;
mod gate;
mod zone;

use conjunct::{CONTRADICTORY, EMPTY_ANY_OF, HISTORY_IN_STATIC, atom, conjunct};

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
    /// Layer 6: loses these signature keyword bits (CR 613.1f).
    RemoveKeywords(u64),
    /// Layer 2: the effect's controller controls it (CR 613.1b).
    Control,
    /// Layer 2: the monarch controls it (CR 613.1b, 726.5).
    MonarchControls,
    /// Rules effects, after the layers (CR 613.11): the rule bits
    /// ([`crate::rule`]) the object gets.
    Rule(u16),
    /// Layer 7b: base power and toughness become these (CR 613.4b).
    SetPt {
        /// Power.
        p: i16,
        /// Toughness.
        t: i16,
    },
    /// Layer 4: adds these card types (bits 0 to 15) and supertypes (16 to 23) (CR 613.1d, 205.4).
    AddTypes(u32),
    /// Layer 4: the card types become these (CR 613.1d).
    SetTypes(u16),
    /// Layer 4: removes these card types (bits 0 to 15) and supertypes (16 to 23) (CR 613.1d, 205.1a).
    RemoveTypes(u32),
    /// Layer 4: removes these subtype ids, 16 bits each (CR 613.1d, 205.1a).
    RemoveSubtypes(u64),
    /// Layer 7d: power and toughness are switched (CR 613.4d).
    Switch,
    /// Layer 3: its one name becomes the one with this id (CR 612.8, 613.1c).
    SetName(u16),
    /// Layer 5: adds these colours, WUBRG bits 0 to 4, or [`crate::cda::CHOSEN_COLOUR`] (CR 613.1e).
    AddColors(u8),
    /// Layer 5: sets colours; none is colourless, [`crate::cda::CHOSEN_COLOUR`] reads the mark (CR 613.1e).
    SetColors(u8),
    /// Layer 6: loses all abilities (CR 613.1f).
    RemoveAll,
    /// Layer 7b: base power becomes this (CR 613.4b).
    SetPower(i16),
    /// Layer 7b: base toughness becomes this (CR 613.4b).
    SetToughness(i16),
    /// Layer 4: adds these subtype ids, 16 bits each (CR 613.1d, 205.3m).
    AddSubtypes(u64),
    /// Layer 4: adds the creature type its source chose as it entered (CR 607.2, 613.1d, 205.3m).
    AddChosenType,
    /// Layer 4: the land types become the one its source chose as it entered (CR 305.7, 607.2d).
    SetChosenLand,
    /// Layer 4: the creature types become these ids, 16 bits each; others stay (CR 205.3m, 613.1d).
    SetCreatureTypes(u64),
    ClearLandTypes,
    /// Layer 4: replaces existing subtypes of the matching card-type kinds
    /// with these ids, 16 bits each; basic land types also strip printed
    /// abilities and grant intrinsic mana abilities (CR 205.3i, 305.7, 613.1d).
    SetSubtypes(u64),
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
    /// Layer 7c: [`Op::ModPtCount`] with its multipliers beside the count, for
    /// one whose tests fill the byte of `ext` that holds them (CR 107.1a, 613.4c).
    ModPtCountBy {
        /// The count.
        arg: u64,
        /// What the count multiplies for power.
        p: i8,
        /// What it multiplies for toughness.
        t: i8,
    },
    /// Layer 7a, a characteristic-defining ability of a `*/N` card (CR 604.3,
    /// 208.2a, 613.4a): base power becomes `n`, the count `arg` names (read
    /// as [`Op::SetPtCount`]'s), and base toughness keeps its printed number.
    SetPowerCount(u64),
    /// Layer 7a, a characteristic-defining ability of an `N/*` card (CR 604.3,
    /// 208.2a, 613.4a): base toughness gains `n`, the count `arg` names (read
    /// as [`Op::SetPtCount`]'s), power keeping its own.
    SetToughnessCount(u64),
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
    /// Layer 6: gains the static in `Row::statics` at this index (CR 113.10, 613.1f),
    /// rebased as [`Op::GrantTrigger`] is.
    GrantStatic(u8),
    /// The static ability `n` among those the card gives is a player's, for as long as the
    /// effect lasts (CR 611.2a; `Effect::SeatAbility`): no object has it. For a part read from the
    /// registers the second number says what of the first X register it keeps (`gx_prog::player_rule::kept`).
    SeatStatic(u8, u8),
    /// Layer 7b non-CDA counted base size (CR 604.3a, 613.4b): bit 0 sets
    /// power, bit 1 sets toughness.
    SetBasePtCount(u64, u8),
    /// Layer 7b: base size becomes the last linked creature card's under this
    /// link (CR 607.2a, 613.4b).
    SetPtLinked(u8),
    /// Layer 4: adds that card's creature types (CR 607.2a, 613.1d).
    AddTypesLinked(u8),
    /// Layer 6: every activated ability of the cards this word names (CR 113.10, 613.1f;
    /// `gx_view`'s `GrantActivatedOf`).
    GrantActivatedOf(u64),
    /// Layer 6: each keyword of a list that a creature card of a set has, by a word of
    /// `gx_prog::keyword_set` (CR 113.10, 613.1f; `gx_view`'s `GrantKeywordsOf`).
    GrantKeywordsOf(u64),
    /// Layer 6: those keywords of `list` that an effect found as it was made (CR 611.2c), whose bits
    /// start at bit `at` of what its record keeps (`gx_prog::keyword_set`).
    KeywordsFound {
        /// The keywords it may give.
        list: u64,
        /// Where its bits start, or `gx_prog::keyword_set::MORE`.
        at: u16,
    },
    /// A part of an effect's Ring-bearer designation (CR 701.54a, 701.54c).
    RingBearer(crate::rule::Ring),
    /// A part of a suspect designation (CR 701.60c).
    Suspect(crate::rule::Suspect),
}

impl Op {
    /// Where the bits of a [`Op::KeywordsFound`] part start, 0 for any other: the part's `ext`.
    pub const fn found_at(self) -> u16 {
        match self {
            Self::KeywordsFound { at, .. } => at,
            _ => 0,
        }
    }

    /// The count word of an op that counts for a size (`gx_prog::count`), `None` for any other.
    pub const fn count_word(self) -> Option<u64> {
        match self {
            Self::SetPtCount(a)
            | Self::ModPtCount(a)
            | Self::ModPtCountBy { arg: a, .. }
            | Self::SetPowerCount(a)
            | Self::SetToughnessCount(a)
            | Self::SetBasePtCount(a, _) => Some(a),
            _ => None,
        }
    }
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

/// Runtime condition codes for [`StaticRow::cond`] (`cond.rs`).
pub mod cond;

/// The filter of the permanents a static size counts ([`gate::size`]).
pub(crate) fn size_gate(
    f: &gx_ir::filter::Filter,
    st: &Subtypes,
) -> Result<gx_prog::filter::Filter, Refusal> {
    gate::size(f, st)
}

mod tree;
pub use tree::{CondTree, cond_tree};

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
    /// of cards in its controller's graveyard (CR 611.3a, 404.1) and `17` the
    /// host passes a filter ([`StaticRow::cond_filter`], CR 611.3a, 303.4).
    pub cond: u8,
    /// The condition's argument: a card-type mask in `Face::types`' bit order
    /// ([`crate::filter::type_bit`]) and `n` (CR 611.3a, 119.1, 508.1c,
    /// 509.1b); `(0, 0)` for every other code.
    pub arg: (u16, u8),
    /// Whether this static is Ascend on a permanent (CR 702.131b).
    pub ascend: bool,
    /// The filter a `CONTROLS_AT_LEAST` count tests past its type mask: "as
    /// long as you control a [filter]" (CR 611.3a, 109.4; [`gate`]), or the
    /// one a `HOST_MATCHES` host must pass.
    pub cond_filter: Option<gx_prog::filter::Filter>,
    /// The tree of a `COMPOUND` condition ([`tree`]).
    pub cond_tree: Option<Box<CondTree>>,
    /// Whether this static works from its owner's graveyard instead of the
    /// battlefield (CR 113.6b, 604.2; [`crate::cycling::yard_static`]).
    pub yard: bool,
    /// Whether this static's layer parts are characteristic-defining (CR 604.3,
    /// 613.3): applied before non-CDA effects in their layer and suppressed by
    /// copy exceptions that define the same characteristic (CR 707.9d).
    pub cda: bool,
    /// The watches its `TURN_HISTORY` conditions count, those that are no fixed tally: `arg`, or a leaf of
    /// the tree, holds the local id until the program's link lists it.
    pub watches: Vec<gx_prog::spell::tally::Watch>,
    /// Player rules carried by a granted static ability (empty for printed
    /// statics, whose rules live on `Row::player_rules`).
    pub player_rules: Vec<gx_prog::player_rule::PlayerRule>,
    /// Changes of what spells cost, of an ability an effect gives a player (CR 601.2f, 611.2a);
    /// a printed one's live on `Row::cost_mods`.
    pub cost_mods: Vec<gx_prog::costmod::CostMod>,
    /// The way to cast its card that a given static is (CR 702.34a); `None` for a printed one,
    /// whose record lives on `Row::casting`.
    pub casting: Option<gx_prog::casting::Casting>,
    /// The keywords a given static says its object has (CR 113.10; `gx_prog::side::WORDS`).
    pub words: u16,
    /// The replacement effects a given static is (CR 113.10, 614.1a), none for a printed one, whose rows
    /// live on `Row::repl`; with the body rows they name.
    pub repl: Vec<crate::replace::ReplDef>,
    /// See [`Self::repl`].
    pub repl_bodies: Vec<gx_prog::repl::body::Body>,
}

impl StaticRow {
    /// The filters of its scopes and of its condition.
    pub(crate) fn filters(&self) -> impl Iterator<Item = &gx_prog::filter::Filter> {
        let leaves = self.cond_tree.iter().flat_map(|t| &t.leaves);
        (self.parts.iter())
            .filter_map(|p| p.scope.prog.as_ref())
            .chain(&self.cond_filter)
            .chain(leaves.filter_map(|l| l.filter.as_ref()))
    }
}

/// A face's static abilities, in printed order (`layout::Row::statics`).
pub type Rows = Vec<StaticRow>;

/// The refusal of a change that makes no layer part here: a flash grant (a
/// seat's rule, CR 601.3e), the player prohibition of a game end (its
/// subject is a seat, `crate::replace::game_end`; CR 101.2, 104.3a, 104.2b)
/// and the layer parts seam M1-IR2 appended.
fn no_part(c: &Change) -> Refusal {
    match c {
        Change::ProhibitGameEnd { .. } => "engine:prohibit game end scope",
        Change::CopyOf(..) => "engine:copy of not built",
        Change::Pump { .. } => "engine:static amount",
        Change::SetBasePtExpr { .. } => "engine:static set pt expr",
        Change::Times { .. } => "engine:static times",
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
/// (CR 122.1) are a `chars` slot input. Equipped, enchanted and modified
/// (CR 700.9) are read from the walk's own entries
/// (`gx-view` `chars::fill_worn_walk`), and `ce::head::special::WORN_SCOPE`
/// walks every host when any slot is dirty, so an attachment that attaches,
/// leaves, phases or changes controller or type moves the scope (CR 611.3a, 613.6).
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
    // The history bit is let through for the counters put this turn, the one history the walk
    // reads (CR 122.6); any other is refused below, by a name that says so.
    let fills = crate::filter::fills::SCOPE | gx_prog::filter::needs::MARK;
    let pf = crate::filter::compile_with(filter, Site::Other, st, fills)?;
    // CR 120.3a, 509.1h, 506.7: the walk fills whom a member attacks, not these facts.
    if let Some(fact) = crate::filter::sites::unwalked(&pf) {
        return Err(if pf.reads_mark() {
            HISTORY_IN_STATIC.into()
        } else {
            atom(fact)
        });
    }
    if pf.chars_reads & cf::CHARS_PT != 0 && !rules_only {
        return Err(atom("compare"));
    }
    // CR 613.8a: the walk orders no part by the words that another part gives or takes.
    if pf.asked_words() != 0 && !rules_only {
        return Err(atom("keyword word"));
    }
    Ok(Scope {
        prog: Some(pf),
        ..Scope::SET
    })
}

/// Whether every change is a rules-layer part (`Op::Rule`, CR 613.11) or a
/// blocker-rule check (`RuleKind::Blocker`).
fn all_rules(s: &StaticAbility) -> bool {
    !s.changes.is_empty()
        && s.changes.iter().all(|c| {
            matches!(c, Change::Rule(x) if !matches!(crate::rule::kind(x), RuleKind::Seat | RuleKind::Tax | RuleKind::NoCombatDamage))
        })
}

/// The layer scope of the static: a static of blocker rules only makes
/// combat checks, each of which compiles its own subject (`crate::combat`),
/// so no layer part reads a scope for it.
fn layer_scope(s: &StaticAbility, st: &Subtypes) -> Result<Scope, Refusal> {
    if blocker_rules_only(s) {
        Ok(Scope::SET)
    } else {
        let out = scope(&s.scope, st, all_rules(s))?;
        // CR 613.8: what a layer up to the sixth does can depend on who has an ability, and the
        // trial of a dependency gives none. A size and a rule come after all of them.
        let late = (s.changes.iter()).all(|c| matches!(c, Change::Pump { .. } | Change::Rule(_)));
        if !late
            && out
                .prog
                .as_ref()
                .is_some_and(|f| f.reads_abilities_now() || f.reads_base_size())
        {
            return Err(atom("abilities"));
        }
        Ok(out)
    }
}

/// The combat check of a blocker-rule `r` of static `s` (CR 509.1b):
/// a check carries no layer condition.
fn blocker_check(
    r: &Rule,
    s: &StaticAbility,
    st: &Subtypes,
) -> Result<gx_prog::combat::Check, Refusal> {
    let flags = check_flags(s, |x| x == r, "engine:blocked by condition")?;
    let check = match r {
        Rule::CantBlockMatching(f) => crate::combat::cant_block(f, &s.scope, st),
        Rule::BlockedBy(f) => crate::combat::blocked_by(f, &s.scope, st),
        Rule::MaxBlockers(n) => crate::combat::max_blockers(*n, &s.scope, st),
        Rule::MinBlockers(n) => crate::combat::min_blockers(*n, &s.scope, st),
        Rule::BlockedOnlyByAll => {
            crate::combat::min_blockers(gx_prog::combat::ANY_NUMBER, &s.scope, st)
        }
        Rule::BlockExtra(n) => crate::combat::block_extra(*n, &s.scope, st),
        Rule::BlockExtraEach(n) => crate::combat::block_extra_each(n, &s.scope, st),
        Rule::AssignAsUnblocked { may } => crate::combat::as_unblocked(*may, &s.scope, st),
        Rule::Company { .. } => crate::combat::company(r, &s.scope, st),
        Rule::BlocksDespite(w) => crate::combat::despite(*w, &s.scope, st),
        _ => Err("engine:blocked by scope".to_owned()),
    }?;
    Ok(gx_prog::combat::Check {
        flags: flags | check.flags,
        ..check
    })
}

/// Whether every change of the static is a blocker rule (CR 509.1b) or combat
/// requirement (CR 508.1d, 509.1c), a combat check that compiles its own subject.
fn blocker_rules_only(s: &StaticAbility) -> bool {
    !s.changes.is_empty()
        && s.changes.iter().all(|c| {
            matches!(
                c,
                Change::Rule(x)
                    if matches!(
                        crate::rule::kind(x),
                        RuleKind::Blocker
                            | RuleKind::Tax
                            | RuleKind::Lure
                            | RuleKind::CombatReq
                            | RuleKind::AttackWhere
                    )
            )
        })
}

/// The scope of a static (CR 611.3a). `rules_only` says every change is a
/// rules-layer part, which may compare power or toughness ([`program_scope`]).
pub(crate) fn scope(s: &IrScope, st: &Subtypes, rules_only: bool) -> Result<Scope, Refusal> {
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
        IrScope::Objects(set @ (ObjSet::Zone { .. } | ObjSet::Union(_))) => {
            zone::scope(set, st, rules_only)?
        }
        IrScope::Objects(ObjSet::EventGroup) => return Err(atom("event group")),
        IrScope::Objects(ObjSet::Created(_) | ObjSet::CreatedWhere(..)) => {
            return Err(atom("created objects"));
        }
        IrScope::Objects(ObjSet::Affected(_)) => return Err(atom("affected objects")),
        IrScope::Objects(ObjSet::ChosenUpTo(_)) => return Err(atom("chosen objects")),
        IrScope::Objects(ObjSet::Held) => return Err("engine:held set".into()),
        // CHUNK-m1thisway (seam M1-IR2): objects an effect moved are no scope.
        IrScope::Objects(s) => {
            debug_assert!(
                crate::routine::results::any(s).is_some()
                    || matches!(
                        s,
                        ObjSet::Found(_) | ObjSet::RunWord | ObjSet::Entering(_) | ObjSet::Top(_)
                    )
            );
            return Err(atom("moved objects"));
        }
        // CR 109.2a, 611.3a: a card, so no copy of a spell; the filter names the zones.
        IrScope::Elsewhere(f) => {
            let all = Filter::AllOf(vec![Filter::Card, f.clone()]);
            program_scope(&all, st, rules_only)?
        }
        // A seat subject is not a layer scope: it compiles to a player rule
        // (`crate::player_rule`) or, under this path, refuses.
        IrScope::Players(_) => return Err("engine:player rule scope".to_owned()),
    })
}

/// The combat checks' flags for a static's condition. A check carries a
/// game-state condition on its own flags, read at the declaration (CR 604.3,
/// 611.3a): "while this is untapped", "while this is attacking" and "while you
/// have an enduring story" are the three the engine serves, and any other condition would be
/// charged always.
fn check_flags(
    s: &StaticAbility,
    pred: impl Fn(&gx_ir::rule::Rule) -> bool,
    err: &str,
) -> Result<u8, Refusal> {
    if !s
        .changes
        .iter()
        .any(|c| matches!(c, Change::Rule(x) if pred(x)))
    {
        return Ok(0);
    }
    Ok(match s.cond {
        None => 0,
        Some(StaticCond::SourceUntapped) => gx_prog::combat::flags::SOURCE_UNTAPPED,
        Some(StaticCond::SourceAttacking) => gx_prog::combat::flags::SOURCE_ATTACKING,
        Some(StaticCond::EnduringStory) => gx_prog::combat::flags::ENDURING_STORY,
        Some(_) => return Err(err.to_owned()),
    })
}

/// Check flags for static combat-requirement rules (lure and non-lure).
fn combat_req_flags(s: &StaticAbility) -> Result<u8, Refusal> {
    // CR 509.1c: a second creature obeys no more than the first (`gx_prog::combat::be_blocked::TWO`).
    let has = |r: &Rule| { s.changes.iter() }.any(|c| matches!(c, Change::Rule(x) if **x == *r));
    if has(&Rule::MustBeBlockedByTwo) && !has(&Rule::MustBeBlocked) {
        return Err("engine:must be blocked by two alone".to_owned());
    }
    let lure = check_flags(
        s,
        |r| crate::rule::kind(r) == RuleKind::Lure,
        "engine:lure condition",
    )?;
    let other = check_flags(
        s,
        |r| crate::rule::kind(r) == RuleKind::CombatReq,
        "engine:combat req condition",
    )?;
    let at = check_flags(
        s,
        |r| crate::rule::kind(r) == RuleKind::AttackWhere,
        "engine:attack where condition",
    )?;
    Ok(lure | other | at | crate::combat::alone_flags(s)?)
}

/// The id of an enduring story (`gx_state::event::designation::ENDURING_STORY`, which this
/// crate does not link).
pub(crate) const STORY: u16 = 3;
/// The static's controller, as a set of players.
const YOU: PlayerSet = PlayerSet::One(PlayerRef::You);

/// Rule `x` of static `s`: its layer part, or `None` once its checks are pushed on `combat`.
/// The flags are those of a combat tax and of a requirement.
fn rule_part(
    x: &Rule,
    s: &StaticAbility,
    sc: &Scope,
    (tax_flags, req_flags): (u8, u8),
    st: &Subtypes,
    combat: &mut Vec<gx_prog::combat::Check>,
) -> Result<Option<PartRow>, Refusal> {
    let alone = || s.cond.as_ref().is_some_and(crate::combat::alone_cond);
    let check = match crate::rule::kind(x) {
        RuleKind::Tax => crate::combat::check(x, &s.scope, tax_flags, st)?,
        RuleKind::Lure | RuleKind::CombatReq | RuleKind::AttackWhere => {
            crate::combat::combat_req(x, &s.scope, req_flags, st)?
        }
        RuleKind::Blocker => blocker_check(x, s, st)?,
        RuleKind::Flag(_) if *x == Rule::CantBeBlocked && alone() => {
            crate::combat::combat_req(x, &s.scope, req_flags, st)?
        }
        // A rule for players is refused before (`crate::rule::for_players`).
        RuleKind::Seat
        | RuleKind::NoCombatDamage
        | RuleKind::NoRegen
        | RuleKind::CantHappen
        | RuleKind::Flag(_)
        | RuleKind::Goad
        | RuleKind::TurnSeat => {
            return crate::rule::static_part(x, s, sc, st, combat).map(Some);
        }
    };
    combat.push(crate::combat::hosted(check, &s.scope)?);
    Ok(None)
}

/// No condition of its own: the static holds always, or its checks hold the condition.
const FREE: (u8, (u16, u8)) = (cond::NONE, (0, 0));

/// The condition row of a source that matches a filter and was cast for the alternative cost `cost`
/// (CR 118.9).
fn alt_cost_paid(
    cost: gx_ir::casting::AltCost,
    of: &StaticCond,
) -> Result<(u8, (u16, u8)), Refusal> {
    let StaticCond::SourceMatches(_) = of else {
        return Err("engine:static alt cost paid".to_owned());
    };
    let code = u16::from(crate::casting::alt_code(cost));
    Ok((cond::SOURCE_MATCHES, (code, 0)))
}

/// The refusal of `c` at a static the layers apply. A tree has a row of its own (`tree`), and no other
/// place reads one. The others only a rule for players or for combat asks (`crate::combat::gated`; CR
/// 613.11), of a creature that attacks (506.2) or of finished powers.
fn outside_layers(c: &StaticCond) -> Refusal {
    match c {
        StaticCond::All(_) | StaticCond::Any(_) | StaticCond::SomePlayer(..) => {
            "engine:static condition tree".to_owned()
        }
        StaticCond::PowersAtLeast { .. } => "engine:static powers".to_owned(),
        StaticCond::OpponentHasMore(_) => "engine:static opponent has more".to_owned(),
        StaticCond::DuringCombat | StaticCond::DuringWindow(..) => {
            "engine:static during combat".to_owned()
        }
        _ => "engine:defending player condition".to_owned(),
    }
}

/// "Unless" and "as long as ... isn't": the code of `inner` with [`cond::NOT`] in its count byte. A
/// condition turned twice, one whose code cannot be turned and a count that needs the bit are refused.
fn turned(
    inner: &StaticCond,
    no_parts: bool,
    tax_flags: u8,
    st: &Subtypes,
) -> Result<(u8, (u16, u8)), Refusal> {
    if matches!(inner, StaticCond::Not(_)) {
        return Err("engine:static not condition".to_owned());
    }
    let (code, (mask, n)) = cond_arg(Some(inner), no_parts, tax_flags, st)?;
    if !cond::negatable(code) {
        return Err("engine:static not condition".to_owned());
    }
    if n & cond::NOT != 0 {
        return Err("engine:static not count".to_owned());
    }
    Ok((code, (mask, n | cond::NOT)))
}

/// The count byte of "during your turn". Wrong compile (scenario mutant, CR 611.3a): the static applies in
/// every turn but its controller's.
fn whose_turn() -> u8 {
    cond::NOT * u8::from(crate::toggle::on("turn-static-gate-turned"))
}

/// The condition code and argument of a static ([`StaticRow::cond`]).
fn cond_arg(
    c: Option<&StaticCond>,
    no_parts: bool,
    tax_flags: u8,
    st: &Subtypes,
) -> Result<(u8, (u16, u8)), Refusal> {
    let by_flags = no_parts && tax_flags != 0;
    Ok(match c {
        None => FREE,
        Some(StaticCond::Monarch) => (cond::MONARCH, (0, 0)),
        Some(StaticCond::TenPermanents) => (cond::TEN_PERMANENTS, (0, 0)),
        Some(StaticCond::Storied) => (cond::TEN_PERMANENTS, (STORY, 0)),
        Some(StaticCond::EnduringStory) => (cond::HAS_DESIGNATION, (STORY, 0)),
        // CR 702.131d: the controller's designation, read in the layer walk.
        // Wrong compile (scenario mutant): the static always applies.
        Some(StaticCond::CitysBlessing) if crate::toggle::on("blessing-static-gate-dropped") => {
            FREE
        }
        Some(StaticCond::CitysBlessing) => (cond::CITYS_BLESSING, (0, 0)),
        // A tax reads these two off its checks' flags; with layer parts the code stays too (CR 611.3a).
        Some(StaticCond::SourceAttackingAlone | StaticCond::HostAttackingAlone) => FREE,
        Some(StaticCond::SourceUntapped | StaticCond::SourceAttacking) if by_flags => FREE,
        Some(StaticCond::SourceUntapped) => (cond::SOURCE_UNTAPPED, (0, 0)),
        Some(StaticCond::SourceAttacking) => (cond::SOURCE_ATTACKING, (0, 0)),
        Some(StaticCond::YouAreMonarch) => (cond::HAS_DESIGNATION, (0, 0)),
        Some(&StaticCond::ControlsAtLeast(t, n)) => {
            (cond::CONTROLS_AT_LEAST, (1 << type_bit(t), n))
        }
        Some(StaticCond::ControlsCommander) => (cond::CONTROLS_COMMANDER, (0, 0)),
        Some(&StaticCond::LifeAtLeast(n)) => (cond::LIFE_AT_LEAST, (0, n)),
        Some(&StaticCond::LifeOverStart(n)) => (cond::LIFE_OVER_START, (0, n)),
        Some(StaticCond::LifeAtMostHalfStart) => (cond::LIFE_OVER_START, (cond::AT_MOST_HALF, 0)),
        Some(&StaticCond::NoOtherPower(n)) => (cond::UNLESS_OTHER_POWER, (0, n)),
        Some(StaticCond::DuringYourTurn) => (cond::DURING_YOUR_TURN, (0, whose_turn())),
        // CR 726.2, 611.3a: read by the view from the host's controller.
        Some(StaticCond::HostControllerIsMonarch) => (cond::HOST_CONTROLLER_MONARCH, (0, 0)),
        Some(StaticCond::HostControllerNotMonarch) => (cond::HOST_CONTROLLER_NOT_MONARCH, (0, 0)),
        // CR 607.2a, 611.3a: the link number rides in the argument.
        Some(&StaticCond::LinkedCreatureCard(n)) => (cond::LINKED_CREATURE_CARD, (0, n)),
        // CR 607.2f, 607.2m: the index of the word rides in the argument.
        Some(&StaticCond::ChosenWord(n)) => (cond::CHOSEN_WORD, (0, n)),
        // CR 611.3a, 109.4: a count over any type, its filter beside the row (`gate`).
        Some(&StaticCond::ControlsWhere { n, .. }) => (cond::CONTROLS_AT_LEAST, (0, n)),
        // CR 611.3a, 122.1: the counters on them, by the same row and filter.
        Some(&StaticCond::CountersAmong { n, .. }) => {
            (cond::CONTROLS_AT_LEAST, (cond::COUNTERS_ON_THEM, n))
        }
        // CR 611.3a, 122.1: the kinds of counters among them, in their own row and filter.
        Some(&StaticCond::CounterKindsAmong { n, .. }) => (cond::COUNTER_KINDS_AMONG, (0, n)),
        // CR 611.3a, 709.5: the unlocked doors of them, the same way.
        Some(&StaticCond::DoorsAmong { n, .. }) => {
            (cond::CONTROLS_AT_LEAST, (cond::DOORS_ON_THEM, n))
        }
        // CR 611.3a, 303.4: the host's filter rides beside the row (`gate`).
        Some(StaticCond::HostMatches(f)) => gate::host_test(f),
        // CR 611.3a, 122.1: the source's own filter rides beside the row.
        Some(StaticCond::SourceMatches(_)) => (cond::SOURCE_MATCHES, (0, 0)),
        // CR 611.3a, 404.1: cards of a type mask in the controller's graveyard.
        Some(StaticCond::YardAtLeast { filter, n }) => gate::yard_cond(filter, *n, st)?,
        // CR 611.3a, 205.2a, 404.1, 709.4: the types are counted in the walk.
        Some(&StaticCond::YardTypesAtLeast(n)) => (cond::YARD_TYPES_AT_LEAST, (0, n)),
        // CR 611.3a, 309.7: a number the seat keeps.
        Some(&StaticCond::DungeonsCompleted(n)) => (cond::DUNGEONS_DONE, (0, n)),
        // CR 611.3a, 700.5: the symbols are counted in the walk.
        Some(&StaticCond::DevotionAtLeast(mask, n)) => {
            // Wrong compile (CR 700.5): a symbol of any colour counts.
            let any = 0b1_1111 * u8::from(crate::toggle::on("devotion-gate-any-colour"));
            (cond::DEVOTION_AT_LEAST, (u16::from(mask | any), n))
        }
        Some(
            c @ (StaticCond::ExileAtLeast { .. }
            | StaticCond::LinkedAtLeast { .. }
            | StaticCond::LinkedTypes { n: 1.., .. }
            | StaticCond::LibraryAtLeast(_)
            | StaticCond::LibraryTopMatches(_)
            | StaticCond::UnspentAtLeast(_)
            | StaticCond::HandAtLeast(_)
            | StaticCond::MostCommonColour(_)
            | StaticCond::ShareColour(_)
            | StaticCond::MostCardsInHand),
        ) => gate::counted_cond(c)?,
        Some(c) if of_this_turn(c) => (cond::TURN_HISTORY, turn_count(c)?),
        // CR 702.178a, 702.179e: controller has max speed (`speed >= 4`).
        Some(StaticCond::MaxSpeed) if crate::toggle::on("max-speed-static-gate-dropped") => FREE,
        Some(StaticCond::MaxSpeed) => (cond::MAX_SPEED, (0, 0)),
        // CR 611.3a, 508.1c, 509.1b: the inner gate turned round, a flag in the count byte's top bit.
        Some(StaticCond::Not(inner)) => turned(inner, no_parts, tax_flags, st)?,
        Some(StaticCond::OpponentCountersAtLeast(k, n)) => opponent_counters(*k, *n)?,
        Some(StaticCond::AltCostPaid(cost, inner)) => alt_cost_paid(*cost, inner)?,
        Some(
            c @ (StaticCond::DuringCombat
            | StaticCond::DuringWindow(..)
            | StaticCond::DefenderControls { .. }
            | StaticCond::DefenderCounters(..)
            | StaticCond::DefenderControlsMost(_)
            | StaticCond::PowersAtLeast { .. }
            | StaticCond::OpponentHasMore(_)
            | StaticCond::LinkedTypes { .. }
            | StaticCond::TurnHistory(..)
            | StaticCond::Watched(..)
            | StaticCond::All(_)
            | StaticCond::Any(_)
            | StaticCond::SomePlayer(..)),
        ) => return Err(outside_layers(c)),
    })
}

/// `OpponentCountersAtLeast` static gate (CR 122.1f, 611.3a, 102.2, 800.4a).
fn opponent_counters(k: gx_ir::effect::Counter, n: u8) -> Result<(u8, (u16, u8)), Refusal> {
    let id = crate::routine::counter::seat_of(k)?;
    Ok((cond::OPPONENT_SEAT_COUNTERS, (u16::from(id), n)))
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
/// scope (including CR 305.7 basic-land type replacement) with the counters it
/// enters with, but nothing is attached to it to read (CR 700.9).
fn counter_site(sc: &Scope, parts: &[PartRow]) -> Result<(), Refusal> {
    if sc.prog.is_some_and(|f| f.reads_worn() || f.reads_host())
        && parts
            .iter()
            .any(|p| matches!(p.op, Op::RemoveAll | Op::SetSubtypes(_)))
    {
        return Err(crate::filter::COUNTER_SITE.into());
    }
    Ok(())
}

/// Whether `c` is a count of this turn, a fixed tally or a watch (CR 500.4).
fn history(c: &StaticCond) -> bool {
    matches!(c, StaticCond::TurnHistory(..) | StaticCond::Watched(..))
}

/// Whether `c` asks for a count of this turn, the controller's or some opponent's (CR 102.2).
fn of_this_turn(c: &StaticCond) -> bool {
    let theirs = PlayerSet::Opponents(PlayerRef::You);
    history(c) || matches!(c, StaticCond::SomePlayer(of, x) if *of == theirs && history(x))
}

/// The argument of the `TURN_HISTORY` row of `c` (CR 611.3a, 500.4): the tally's id in the mask, that of
/// a watch until [`name_watch`] names it, and the least count. Some opponent's is the same with a flag.
fn turn_count(c: &StaticCond) -> Result<(u16, u8), Refusal> {
    match c {
        &StaticCond::TurnHistory(h, n) => {
            Ok((crate::routine::m1p::history::activation_tally(&YOU, h)?, n))
        }
        StaticCond::SomePlayer(_, x) => {
            let (id, n) = turn_count(x)?;
            Ok((id | gx_prog::spell::tally::ANY_OPPONENT, n))
        }
        StaticCond::Watched(_, _, n) => Ok((watch_local(0), *n)),
        _ => Err(outside_layers(c)),
    }
}

/// Lists the watch that the row of `c` counts, if it counts one, in `watches`, and names it in `arg`.
fn name_watch(
    c: &StaticCond,
    arg: &mut (u16, u8),
    watches: &mut Vec<gx_prog::spell::tally::Watch>,
    st: &Subtypes,
) -> Result<(), Refusal> {
    match c {
        StaticCond::Watched(edge, f, _) => {
            let id = crate::routine::m1p::history::watch_of_source(*edge, f, watches, st)?;
            arg.0 = arg.0 & gx_prog::spell::tally::ANY_OPPONENT | id;
            Ok(())
        }
        StaticCond::Not(x) | StaticCond::AltCostPaid(_, x) | StaticCond::SomePlayer(_, x) => {
            name_watch(x, arg, watches, st)
        }
        _ => Ok(()),
    }
}

/// The filter that rides beside a `ControlsWhere`, `HostMatches` or
/// `SourceMatches` row (`gate`).
fn cond_gate(
    c: Option<&StaticCond>,
    parts: &[PartRow],
    st: &Subtypes,
) -> Result<Option<gx_prog::filter::Filter>, Refusal> {
    Ok(match c {
        Some(
            StaticCond::ControlsWhere { filter, .. }
            | StaticCond::CountersAmong { filter, .. }
            | StaticCond::CounterKindsAmong { filter, .. }
            | StaticCond::DoorsAmong { filter, .. },
        ) => Some(gate::filter(filter, parts, st, "controls where")?),
        Some(StaticCond::ExileAtLeast { filter, .. }) if **filter != Filter::Any => {
            Some(gate::filter(filter, parts, st, "exile where")?)
        }
        Some(StaticCond::SourceMatches(filter)) => Some(gate::source_filter(filter, parts, st)?),
        Some(StaticCond::LibraryTopMatches(filter)) => {
            Some(gate::filter(filter, parts, st, "library top")?)
        }
        // Its colours are final after layer 5 (CR 613.1e, 613.8).
        Some(StaticCond::MostCommonColour(_)) if !parts.iter().all(|p| gate::late(p.op)) => {
            return Err("engine:static common colour layer".to_owned());
        }
        Some(StaticCond::HostMatches(f)) if gate::host_colour(f).is_some() => {
            // With no host the negation would hold, of nothing that a part of the host's alone changes.
            if !parts.iter().all(|p| p.scope.attached && gate::late(p.op)) {
                return Err("engine:static host matches common colour".to_owned());
            }
            None
        }
        Some(StaticCond::HostMatches(filter)) => {
            Some(gate::filter(filter, parts, st, "host matches")?)
        }
        Some(StaticCond::ShareColour(f)) => Some(gate::filter(f, parts, st, "colours of")?),
        Some(StaticCond::Not(inner) | StaticCond::AltCostPaid(_, inner)) => {
            cond_gate(Some(inner), parts, st)?
        }
        _ => None,
    })
}

/// The `AddKeywords` argument of a granted keyword (CR 613.1f); a protection
/// from a quality that is not a colour carries its filter id (CR 702.16a).
pub(crate) fn granted_keyword_bits(k: Keyword, st: &Subtypes) -> Result<u64, Refusal> {
    match k {
        Keyword::Devoid => Err("engine:granted devoid".to_owned()),
        Keyword::ProtectionFrom(ref q) => crate::granted_protection::static_bits(q, st),
        Keyword::ProtectionKeeps(ref q, k) => crate::granted_protection::keeping_bits(q, k, st),
        Keyword::ProtectionOutsideIdentity => Ok(crate::granted_protection::outside_identity()),
        k => match crate::layout::granted_bits(k) {
            0 => Err("engine:keyword bit".to_owned()),
            m => Ok(m),
        },
    }
}

/// The `RemoveKeywords` argument of a lost keyword (CR 613.1f).
/// Parameterised keyword families (`Protection`, `Landwalk`, `Ward`) compile
/// only with their empty/zero parameter ("loses protection", "loses landwalk",
/// "loses ward"); a narrowed quality or cost refuses by name because the
/// layer-6 op removes the whole family.
pub(crate) fn lost_keyword_bits(k: Keyword) -> Result<u64, Refusal> {
    use gx_prog::op::d02_ir_program_filters::signature_keywords as kw;
    if crate::toggle::on("lose-keyword-drops-bits") {
        return Ok(0);
    }
    match k {
        Keyword::Devoid => Err("engine:lose devoid".to_owned()),
        Keyword::Changeling => Err("engine:lose changeling".to_owned()),
        Keyword::Protection(0) => Ok(kw::PROTECTION),
        Keyword::Protection(_)
        | Keyword::ProtectionFrom(_)
        | Keyword::ProtectionKeeps(..)
        | Keyword::ProtectionOutsideIdentity => Err("engine:lose protection quality".to_owned()),
        Keyword::Landwalk(0) => Ok(kw::LANDWALK),
        Keyword::Landwalk(_) => Err("engine:lose landwalk type".to_owned()),
        Keyword::Ward(m) if m == gx_ir::cost::ManaCost::default() => Ok(kw::WARD),
        Keyword::Ward(_) | Keyword::WardLife(_) | Keyword::WardCost(_) => {
            Err("engine:lose ward cost".to_owned())
        }
        Keyword::HexproofFrom(_) => Err("engine:lose hexproof quality".to_owned()),
        Keyword::Toxic(_) => Err("engine:lose toxic".to_owned()),
        Keyword::Annihilator(_) => Err("engine:lose annihilator".to_owned()),
        k => match crate::layout::keyword_bit(k) {
            0 => Err("engine:keyword bit".to_owned()),
            m => Ok(m),
        },
    }
}

/// The `RemoveKeywords` argument of a keyword the objects lose and can't have or gain (CR 113.11).
/// One with no `cant_have` code refuses: an effect could not name it as left out.
fn barred_keyword_bits(k: Keyword) -> Result<u64, Refusal> {
    let bits = lost_keyword_bits(k)?;
    if gx_prog::cant_have::code(bits) == 0 {
        return Err("engine:can't have keyword".to_owned());
    }
    // The wrong compile only takes the keyword away.
    let bar = !crate::toggle::on("cant-have-only-loses");
    Ok(bits
        | if bar {
            gx_prog::cant_have::CANT_HAVE
        } else {
            0
        })
}

/// The tables of the card a static's change may add rows to: its combat checks and the
/// abilities it grants.
type Tables<'a> = (
    &'a mut Vec<gx_prog::combat::Check>,
    &'a mut Vec<crate::layout::granted::Granted>,
);

/// The parts of a change `c` of static `s` that a family of its own builds: a granted ability,
/// a counted size, a characteristic-defining change, a rule (whose checks go to the table).
/// `None` for a change that is one plain op.
fn made(
    c: &Change,
    s: &StaticAbility,
    sc: &Scope,
    flags: (u8, u8),
    st: &Subtypes,
    (combat, granted): Tables<'_>,
) -> Result<Option<Vec<PartRow>>, Refusal> {
    let mut grant = |a: &gx_ir::ability::Ability| {
        let ops = crate::layout::granted::grant_all(a, st, granted)?;
        Ok(Some(
            ops.into_iter().map(|op| PartRow::plain(op, *sc)).collect(),
        ))
    };
    Ok(Some(vec![match c {
        Change::GrantKeyword(k @ Keyword::Annihilator(_)) => {
            return grant(&gx_ir::ability::Ability::Keyword(k.clone()));
        }
        Change::GrantAbility(a) => return grant(a),
        Change::PumpExpr { power, toughness } => {
            return crate::count::pump_parts(power, toughness, st, *sc).map(Some);
        }
        Change::SetBasePtExpr { power, toughness } => {
            return crate::count::set_parts(power.as_ref(), toughness.as_ref(), st, *sc).map(Some);
        }
        Change::Cda(x) => crate::cda::part(x, sc, st)?,
        Change::Rule(x) if !crate::rule::for_players(x) => {
            return Ok(Some(
                rule_part(x, s, sc, flags, st, combat)?
                    .into_iter()
                    .collect(),
            ));
        }
        _ => return Ok(None),
    }]))
}

/// The op of a change that is one plain part of a static of scope `sc`.
fn plain(c: &Change, sc: &Scope, st: &Subtypes) -> Result<Op, Refusal> {
    Ok(match c.clone() {
        Change::Pump {
            power: Amount::Fixed(p),
            toughness: Amount::Fixed(t),
        } => Op::ModPt { p, t },
        Change::GrantKeyword(k) => Op::AddKeywords(granted_keyword_bits(k, st)?),
        Change::LoseKeyword(k) => Op::RemoveKeywords(lost_keyword_bits(k)?),
        Change::CantHaveKeyword(k) => Op::RemoveKeywords(barred_keyword_bits(k)?),
        Change::Control if sc.attached => Op::Control,
        Change::MonarchControls if sc.attached => Op::MonarchControls,
        Change::Control | Change::MonarchControls => {
            return Err("engine:static control scope".to_owned());
        }
        Change::Times { power, toughness } if (power, toughness) == (2, 2) => Op::Double,
        // A flash grant's subject is a seat too (CR 601.3e); seam M1-IR2's
        // two changes (M1S-4, M1L-22) are built by their lanes. A layer-1a
        // copy (CR 707.2, 613.1a) keeps refusing as a static: a walk part
        // has no `COPY_VALUE` to read; `crate::layout::copy` builds the
        // copy a resolving effect makes.
        Change::FlashFor(_)
        | Change::ProhibitGameEnd { .. }
        | Change::NoDraws(_)
        | Change::CopyOf(..)
        | Change::Pump { .. }
        | Change::SetBasePtExpr { .. }
        | Change::BoastCostLess { .. }
        | Change::Times { .. } => {
            return Err(no_part(c));
        }
        // CR 607.2a, 613.4b, 613.1d: the source's own size and types, from
        // the last card exiled with it; no other scope reads a link.
        Change::SetPtFromLinked(_) | Change::AddTypesFromLinked(_) if !sc.self_only => {
            return Err("engine:linked part scope".to_owned());
        }
        Change::SetPtFromLinked(n) => Op::SetPtLinked(n),
        Change::AddTypesFromLinked(n) => Op::AddTypesLinked(n),
        Change::GainActivatedOf(of) => {
            Op::GrantActivatedOf(crate::routine::linked::set_word(&of, false, st)?)
        }
        Change::GainLoyaltyOf(of) => {
            Op::GrantActivatedOf(crate::routine::linked::set_word(&of, true, st)?)
        }
        Change::GainKeywordsOf(of) => {
            Op::GrantKeywordsOf(crate::effects::of_set::static_word(&of, st)?)
        }
        // M1P-0b (seam M1P): the permit, mana and small lanes build these.
        Change::PlayFromTop { .. }
        | Change::PlayFromTopGrant { .. }
        | Change::CastFromHandFree(_)
        | Change::PlayFromGraveyardPerType
        | Change::PlayLandsFromGraveyard(_)
        | Change::PlayLimited { .. }
        | Change::PlayFromYards { .. }
        | Change::RetainMana(_)
        | Change::PlayRevealed { .. }
        | Change::PlayFromExile { .. }
        | Change::CostInstead { .. }
        | Change::CastCost { .. }
        | Change::LookFaceDown
        | Change::LookExiled(_)
        | Change::CastEnters { .. }
        | Change::NoLifeGain
        | Change::NoLifeLoss => crate::routine::m1p::change(c)?,
        // Built above (`made`), but a rule for players has no part.
        Change::GrantAbility(_) | Change::PumpExpr { .. } | Change::Cda(_) | Change::Rule(_) => {
            return Err(no_part(c));
        }
    })
}

/// [`row`] with the card's granted triggers: a static that grants a
/// triggered ability (CR 113.10) compiles it onto `granted`.
pub fn row_with(
    s: &StaticAbility,
    st: &Subtypes,
    combat: &mut Vec<gx_prog::combat::Check>,
    granted: &mut Vec<crate::layout::granted::Granted>,
) -> Result<StaticRow, Refusal> {
    let counted = crate::combat::at_declaration(s);
    let s = counted.as_ref().unwrap_or(s);
    let sc = layer_scope(s, st)?;
    let tax_flags = check_flags(
        s,
        |r| crate::rule::kind(r) == RuleKind::Tax,
        "engine:combat tax condition",
    )?;
    let req_flags = combat_req_flags(s)?;
    let mut parts = Vec::new();
    for c in &s.changes {
        if let Some(own) = made(c, s, &sc, (tax_flags, req_flags), st, (combat, granted))? {
            parts.extend(own);
            continue;
        }
        parts.push(PartRow::plain(plain(c, &sc, st)?, sc));
    }
    crate::cda::order_layer4(&mut parts, |p| p.op);
    // CR 614.12: an entering permanent is tested against a "loses all
    // abilities" scope before it has counters (`gx-core`
    // `act::entering::remove_all`), so that scope may not count them.
    counter_site(&sc, &parts)?;
    let needed = crate::count::needed_cond(s, &parts);
    let gate = tree::gate_of(needed, &parts, tax_flags | req_flags, st)?;
    let size = crate::count::size_filter(&s.changes, &parts, gate.cond, st)?;
    Ok(StaticRow {
        ascend: gate.cond == cond::TEN_PERMANENTS && parts.is_empty(),
        parts,
        cond: gate.cond,
        arg: gate.arg,
        cond_filter: gate.filter.or(size),
        cond_tree: gate.tree,
        watches: gate.watches,
        ..StaticRow::default()
    })
}
