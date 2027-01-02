//! `gx-bench::real::statics`: the real-card program's static abilities
//! (CR 604) as `gx-view` reads them: `Program::statics` and `Program::part`
//! of [`super::RealBook`].
//!
//! Each compiled `gx_compile::statics::StaticRow` is one [`Static`] whose
//! routine id is [`BASE`]` + n` for the n-th static of the whole book, in card
//! order then printed order (above the spell routines, which are card ids, and
//! below the activated abilities at `0x1C00`; up to 5,120 statics), and each of its
//! part rows one [`Part`]: a pump at layer 7c (CR 613.4c), a keyword grant
//! at layer 6 (CR 613.1f), a control change at layer 2 (CR 613.1b), the
//! scope mapped onto `ce::part::Filter` field by field.
//!
//! A part whose scope needs a filter atom past the five tests also holds
//! a program filter, in a table sorted by (routine, part) (06 "Static
//! scopes"). Each static's condition code and argument are kept by card and
//! printed index (`Program::static_cond`, `Program::static_cond_arg`,
//! CR 726.5, 611.3a), with the program-level facts the engine reads to
//! skip the work (`Program::has_statics`, `Program::has_static_conds`,
//! `Program::has_dynamic_static_conds`, `Program::has_unless_rules`).
//!
//! Cost: the `Static` lists and one flat table of every part are built once
//! with the program; `Statics::part` is two reads of the offset table and one
//! of the part table. A card with no static answers an empty slice, which is
//! all a program of the proof-of-concept decks ever answers - and such a
//! program says so once, through `has_statics`, so `ce` never asks per slot.
//!
//! Design: [06-layers.md](../../../../docs/hld/06-layers.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use gx_compile::layout::Row;
use gx_compile::statics::{CondTree, PartRow, StaticRow};
use gx_prog::player_rule::PlayerRule;
use gx_view::ce::part::features::static_reads_hand_or_stack as reads;
use gx_view::ce::part::{GrantedStatic, Op, Part, Static, static_cond, zone_bit};

use super::layer_op::{self, Grants};

// The compiled condition codes and the codes the engine reads are two tables
// (`gx-compile` has no `gx-view` edge), so a program maps one onto the other:
// they must agree.
const _: () = assert!(gx_compile::statics::cond::NONE == static_cond::NONE);
const _: () = assert!(gx_compile::statics::cond::MONARCH == static_cond::MONARCH);
const _: () = assert!(gx_compile::statics::cond::TEN_PERMANENTS == static_cond::TEN_PERMANENTS);
const _: () = assert!(gx_compile::statics::cond::CITYS_BLESSING == static_cond::CITYS_BLESSING);
const _: () = assert!(gx_compile::statics::cond::SOURCE_UNTAPPED == static_cond::SOURCE_UNTAPPED);
const _: () =
    assert!(gx_compile::statics::cond::CONTROLS_AT_LEAST == static_cond::CONTROLS_AT_LEAST);
const _: () =
    assert!(gx_compile::statics::cond::CONTROLS_COMMANDER == static_cond::CONTROLS_COMMANDER);
const _: () = assert!(gx_compile::statics::cond::LIFE_AT_LEAST == static_cond::LIFE_AT_LEAST);
const _: () =
    assert!(gx_compile::statics::cond::UNLESS_OTHER_POWER == static_cond::UNLESS_OTHER_POWER);
const _: () = assert!(gx_compile::statics::cond::DURING_YOUR_TURN == static_cond::DURING_YOUR_TURN);
const _: () = assert!(gx_compile::statics::cond::NOT == static_cond::NOT);

/// Routine ids of static abilities: `BASE + n` for the n-th static of the
/// book, above the spell rows (card ids) and below the mana abilities.
pub const BASE: u16 = 0x0800;
/// The first routine id past the statics' (the mana abilities').
pub const END: u16 = 0x1C00;

/// The statics of every card, by card id - 1.
#[derive(Default)]
pub struct Statics {
    by_card: Vec<Vec<Static>>,
    /// The routine id of each card's first static, or where it would be.
    base: Vec<u16>,
    /// The condition code and argument of every static, in routine order
    /// (`Program::static_cond`, `Program::static_cond_arg`).
    conds: Vec<(u8, (u16, u8))>,
    /// Some static carries a condition (`Program::has_static_conds`): a fact
    /// of the table, so the answer is constant time on every `ce` refresh.
    conds_any: bool,
    /// Some condition reads board state (`Program::has_dynamic_static_conds`).
    dynamic_any: bool,
    /// Some static is an "unless" lift (`Program::has_unless_rules`).
    unless_any: bool,
    /// Some card has a static ability (`Program::has_statics`): a fact of the
    /// table, so a game whose cards have none never asks `statics` per slot.
    any: bool,
    /// The seat designations some permanent gives (`Program::gives_designations`, CR 702.131b,
    /// 702.195a).
    gives: u8,
    /// The cards with a static that works off the battlefield, a bit per card
    /// id (`Program::statics_off_field`).
    off_field: Vec<u64>,
    /// Some counted P/T part counts untapped objects (`Program::has_count_status`,
    /// CR 110.5, 604.3): a fact of the part table, so a board whose counted
    /// parts count anything else keeps the status-only patch.
    count_status: bool,
    /// Some static's count or condition may read a hand or the stack
    /// (`Program::has_hand_stack_reads`).
    hand_stack: bool,
    /// Some static gives split second (`Program::gives_split_second`).
    split_second: bool,
    /// The gate filters of `CONTROLS_AT_LEAST` counts that test one, by
    /// routine (`Program::static_cond_filter`, CR 611.3a).
    gates: Vec<(u16, gx_prog::filter::Filter)>,
    /// The condition trees, by routine (`Program::static_cond_tree`).
    trees: Vec<(u16, CondTree)>,
    /// The player rules of the given statics that have any, by routine (CR 113.10).
    rules: Vec<(u16, Vec<PlayerRule>)>,
    /// The changes of what spells cost of the statics given to a player, by routine (CR 611.2a).
    costs: Vec<(u16, Vec<gx_prog::costmod::CostMod>)>,
    /// The way to cast the grantee each given static that has one gives, by routine (CR 702.34a).
    ways: Vec<(u16, gx_prog::casting::Casting)>,
    /// The words of the given statics that have any, by routine (CR 113.10).
    words: Vec<(u16, u16)>,
    /// Every part of every static, in routine order.
    parts: Vec<Part>,
    /// Index into `parts` of each static's first part, one entry per static
    /// plus one (the end).
    first: Vec<u32>,
}

/// The `gx-view` part of one compiled part row of a static of the card of `g`.
fn part_of(r: &PartRow, g: Grants, static_cda: bool) -> Part {
    let (layer, op, arg, p, t) = layer_op::of(r.op, g);
    Part {
        ext: r.ext,
        layer,
        op,
        arg,
        p,
        t,
        from_regs: false,
        cda: static_cda || layer_op::is_cda(r.op),
        filter: layer_op::filter(r.scope),
    }
}

/// The zones the printed static `s` functions in: every zone for a characteristic-defining
/// ability (CR 604.3), its owner's graveyard alone for one that says so (CR 113.6b, 604.2),
/// the stack alone for one that gives its own card flash (CR 113.6e: it grants an ability that changes how
/// that card can be cast), else the battlefield.
fn zones(s: &StaticRow) -> u8 {
    if s.parts.iter().any(|p| layer_op::is_cda(p.op)) {
        zone_bit::ALL
    } else if s.yard {
        zone_bit::GRAVEYARD
    } else if own_flash(&s.parts) && !gx_compile::toggle::on("own-flash-not-on-the-stack") {
        zone_bit::STACK
    } else {
        0
    }
}

/// Whether all that the parts `ps` of a static do is to give the card itself flash (CR 702.8a).
fn own_flash(ps: &[PartRow]) -> bool {
    let flash = gx_view::chars::kw::FLASH;
    let gives = |p: &PartRow| {
        p.scope.self_only && matches!(p.op, gx_compile::statics::Op::AddKeywords(k) if k == flash)
    };
    !ps.is_empty() && ps.iter().all(gives)
}

/// The row of `routine` in a table sorted by routine id.
pub(super) fn row<T>(table: &[(u16, T)], routine: u16) -> Option<&T> {
    let at = table.binary_search_by_key(&routine, |r| r.0).ok()?;
    table.get(at).map(|r| &r.1)
}

impl Statics {
    /// The statics of `rows` (card id = index + 1). Routine ids are dense in
    /// book order; more statics than fit below [`END`] is an error.
    pub fn of(rows: &[Row]) -> Result<Self, String> {
        let mut x = Self {
            first: vec![0],
            ..Self::default()
        };
        for (card, r) in (1u16..).zip(rows) {
            let total = || rows.iter().map(|r| r.statics.len()).sum::<usize>();
            let base = usize::from(BASE) + x.conds.len();
            if base + r.statics.len() > usize::from(END) {
                return Err(format!(
                    "{} statics leave no room for routine ids below {END:#06x} (card {card} is past it)",
                    total()
                ));
            }
            x.base.push(base as u16);
            // CR 113.10: the last rows are given to other objects, never the card's own.
            let own = r.statics.len() - usize::from(r.granted_statics);
            let mut v = Vec::with_capacity(own);
            for (i, s) in r.statics.iter().enumerate() {
                let routine = (base + i) as u16;
                x.push(routine, s, x.grants(card))?;
                if i < own {
                    v.push(Static {
                        routine,
                        parts: u8::try_from(s.parts.len()).map_err(|e| e.to_string())?,
                        zones: zones(s),
                    });
                }
            }
            x.any |= !v.is_empty();
            x.by_card.push(v);
        }
        x.count_status = x
            .parts
            .iter()
            .any(|p| p.op.is_pt_count() && p.arg & gx_view::ce::part::COUNT_UNTAPPED != 0);
        x.hand_stack |= x
            .parts
            .iter()
            .any(|p| reads(p.op, p.arg, static_cond::NONE));
        x.split_second = x
            .parts
            .iter()
            .any(|p| p.op == Op::AddKeywords && p.arg & gx_view::chars::kw::SPLIT_SECOND != 0);
        Ok(x)
    }

    /// Adds static `s` as `routine`, the next id: every table stays sorted by it (D-M2).
    fn push(&mut self, routine: u16, s: &StaticRow, g: Grants) -> Result<(), String> {
        self.parts
            .extend(s.parts.iter().map(|p| part_of(p, g, s.cda)));
        self.first
            .push(u32::try_from(self.parts.len()).map_err(|e| e.to_string())?);
        self.conds.push((s.cond, s.arg));
        if let Some(f) = s.cond_filter {
            self.gates.push((routine, f));
        }
        if let Some(t) = &s.cond_tree {
            self.trees.push((routine, (**t).clone()));
        }
        if !s.player_rules.is_empty() {
            self.rules.push((routine, s.player_rules.clone()));
        }
        if !s.cost_mods.is_empty() {
            self.costs.push((routine, s.cost_mods.clone()));
        }
        if let Some(c) = s.casting {
            self.ways.push((routine, c));
        }
        if s.words != 0 {
            self.words.push((routine, s.words));
        }
        self.conds_any |= s.cond != static_cond::NONE;
        self.dynamic_any |=
            s.cond != static_cond::UNLESS_OTHER_POWER && s.cond >= static_cond::DYNAMIC;
        self.unless_any |= s.cond == static_cond::UNLESS_OTHER_POWER;
        self.gives |= gx_view::ce::designations_given(s.cond, s.arg.0);
        self.hand_stack |= reads(Op::AddTypes, 0, s.cond);
        Ok(())
    }

    /// The statics of `row`, the `card`th of the book from 0, each with its routine.
    pub(super) fn of_row<'r>(
        &self,
        card: usize,
        row: &'r Row,
    ) -> impl Iterator<Item = (u16, &'r StaticRow)> + use<'r> {
        (self.base.get(card).copied().unwrap_or(END)..).zip(&row.statics)
    }

    /// Where the abilities card id `card` gives have their routines (CR 113.10).
    pub(super) fn grants(&self, card: u16) -> Grants {
        let k = usize::from(card).checked_sub(1);
        let statics = k.and_then(|k| self.base.get(k)).copied();
        Grants {
            card,
            statics: statics.unwrap_or(END),
        }
    }

    /// The static ability `routine` that an object is given (`Program::granted_static`,
    /// CR 113.10, 613.1f): the same rows a printed one has.
    pub fn granted(&self, routine: u16) -> Option<GrantedStatic<'_>> {
        let k = usize::from(routine.checked_sub(BASE)?);
        let &(cond, cond_arg) = self.conds.get(k)?;
        Some(GrantedStatic {
            parts: (self.first.get(k + 1)? - self.first.get(k)?) as u8,
            cond,
            cond_arg,
            cond_filter: row(&self.gates, routine),
            player_rules: row(&self.rules, routine).map_or(&[], Vec::as_slice),
            casting: row(&self.ways, routine),
            words: row(&self.words, routine).copied().unwrap_or(0),
            cost_mods: row(&self.costs, routine).map_or(&[], Vec::as_slice),
            repl: &[],
        })
    }

    /// Whether some given static says something about its controller (CR 402.2, 305.2) or lets
    /// its card be cast from the graveyard (CR 702.34a).
    pub fn any_granted_rules(&self) -> bool {
        !self.rules.is_empty() || self.any_given_costs() || self.any_way()
    }

    /// Whether some given static says that something can't be done (`gx_prog::player_rule::bans`;
    /// CR 101.2, 611.2a).
    pub fn any_given_ban(&self) -> bool {
        self.rules
            .iter()
            .any(|(_, r)| gx_prog::player_rule::bans(r))
    }

    /// Whether some given static says that a player can't play lands (CR 101.2, 305.2), search libraries (CR 701.23a)
    /// or become the monarch (CR 726.2), or that the legend rule doesn't apply to some permanents (CR 704.5j).
    pub fn any_given_wide_rule(&self) -> bool {
        use gx_prog::player_rule::{PlayerRule, kind};
        let wide = |r: &PlayerRule| {
            matches!(
                r.what(),
                kind::CANT_PLAY_LANDS
                    | kind::NO_LEGEND_RULE
                    | kind::CANT_SEARCH
                    | kind::CANT_BECOME_MONARCH
            )
        };
        self.rules.iter().any(|(_, r)| r.iter().any(wide))
    }

    /// Whether some given static names a cost that a player pays rather than a mana cost (CR 118.9).
    pub fn any_given_spell_cost(&self) -> bool {
        (self.rules.iter()).any(|(_, r)| gx_prog::player_rule::gives_cost(r))
            // A way to cast with a written cost is such a cost too (CR 118.9).
            || (self.ways.iter()).any(|(_, c)| c.given() && !c.added())
    }

    /// Whether some given static changes what spells cost (CR 601.2f, 611.2a).
    pub fn any_given_costs(&self) -> bool {
        !self.costs.is_empty()
    }

    /// Whether some given static is a way to cast its card.
    pub fn any_way(&self) -> bool {
        !self.ways.is_empty()
    }

    /// The abilities given that have a casting record, in the order of their routines, and those records.
    pub fn ways(&self) -> impl Iterator<Item = (u16, &gx_prog::casting::Casting)> {
        self.ways.iter().map(|(r, c)| (*r, c))
    }

    /// The condition code and argument of static `i` of card id `card`.
    fn gate(&self, card: u16, i: u8) -> Option<&(u8, (u16, u8))> {
        let s = self.of_card(card).get(usize::from(i))?;
        self.conds.get(usize::from(s.routine - BASE))
    }

    /// The statics of card id `card`, in printed order.
    pub fn of_card(&self, card: u16) -> &[Static] {
        usize::from(card)
            .checked_sub(1)
            .and_then(|k| self.by_card.get(k))
            .map_or(&[], Vec::as_slice)
    }

    /// Whether some card has a static ability (`Program::has_statics`): a
    /// fact of the table, so a game with none keeps `ce`'s rebuild and quiet
    /// test off the per-slot lookup (CR 604.5, 604.6).
    pub fn any(&self) -> bool {
        self.any
    }

    /// The seat designations some card's static ability gives (`Program::gives_designations`,
    /// CR 702.131b, 702.195a): a game with none never counts permanents for it.
    pub fn gives(&self) -> u8 {
        self.gives
    }

    /// Records the cards with a static that works off the battlefield, on any
    /// face `row_of` gives them: a face has the statics of its own row.
    #[must_use]
    pub fn with_off_field(mut self, row_of: impl Fn(u16, u8) -> u16) -> Self {
        let mut words = vec![0u64; self.by_card.len() / 64 + 1];
        for card in 1..=self.by_card.len() as u16 {
            let works = |f| self.of_card(row_of(card, f)).iter().any(|s| s.zones != 0);
            if (0..3).any(works) {
                words[usize::from(card / 64)] |= 1 << (card % 64);
            }
        }
        self.off_field = words;
        self
    }

    /// The cards [`with_off_field`](Self::with_off_field) found
    /// (`Program::statics_off_field`); `None` when it never looked.
    pub fn off_field(&self) -> Option<&[u64]> {
        (!self.off_field.is_empty()).then_some(&self.off_field)
    }

    /// Whether some static's count or condition may read a hand or the stack
    /// (`Program::has_hand_stack_reads`, CR 604.3, 611.3a).
    pub fn any_hand_stack(&self) -> bool {
        self.hand_stack
    }

    /// Whether some static gives split second (`Program::gives_split_second`, CR 702.61a).
    pub fn split_second(&self) -> bool {
        self.split_second
    }

    /// Whether some static carries a condition (`Program::has_static_conds`).
    /// A fact of the table, so a program whose cards are unconditional keeps
    /// `ce` and combat on the cheap path (CR 611.3a).
    pub fn any_conds(&self) -> bool {
        self.conds_any
    }

    /// Whether some static's condition reads board state
    /// (`Program::has_dynamic_static_conds`, CR 611.3a): [`source_untapped`],
    /// a count, a commander or a life total; an "unless" (code 8) is a
    /// declaration-time check, not a layer condition (CR 508.1c, 509.1b).
    ///
    /// [`source_untapped`]: static_cond::SOURCE_UNTAPPED
    pub fn any_dynamic(&self) -> bool {
        self.dynamic_any
    }

    /// Whether some static carries an "unless" restriction
    /// (`Program::has_unless_rules`, CR 508.1c, 509.1b).
    pub fn any_unless(&self) -> bool {
        self.unless_any
    }

    /// The condition code of static `i` of card id `card`
    /// (`Program::static_cond`, CR 726.5, 611.3a).
    pub fn cond_of(&self, card: u16, i: u8) -> u8 {
        self.gate(card, i).map_or(static_cond::NONE, |g| g.0)
    }

    /// The condition's argument `(type mask, n)` for static `i` of card id
    /// `card` (`Program::static_cond_arg`, CR 611.3a, 119.1, 508.1c, 509.1b).
    pub fn cond_arg_of(&self, card: u16, i: u8) -> (u16, u8) {
        self.gate(card, i).map_or((0, 0), |g| g.1)
    }

    /// The gate filter of static `i` of card id `card`
    /// (`Program::static_cond_filter`), by binary search of the sorted table.
    pub fn cond_filter_of(&self, card: u16, i: u8) -> Option<&gx_prog::filter::Filter> {
        row(&self.gates, self.of_card(card).get(usize::from(i))?.routine)
    }

    /// The condition tree of static `i` of card id `card` (`Program::static_cond_tree`).
    pub fn cond_tree_of(&self, card: u16, i: u8) -> Option<static_cond::Compound<'_>> {
        row(&self.trees, self.of_card(card).get(usize::from(i))?.routine).map(CondTree::compound)
    }

    /// Whether some counted P/T part counts untapped objects
    /// (`Program::has_count_status`, CR 110.5, 604.3).
    pub fn has_count_status(&self) -> bool {
        self.count_status
    }

    /// Part `part` of static routine `routine`: one read of the flat table.
    pub fn part(&self, routine: u16, part: u8) -> Option<Part> {
        let k = usize::from(routine.checked_sub(BASE)?);
        let at = *self.first.get(k)? as usize;
        let end = *self.first.get(k + 1)? as usize;
        let j = at + usize::from(part);
        if j < end {
            self.parts.get(j).copied()
        } else {
            None
        }
    }
}
