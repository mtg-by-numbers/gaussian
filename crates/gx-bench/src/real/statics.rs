//! `gx-bench::real::statics`: the real-card program's static abilities
//! (CR 604) as `gx-view` reads them: `Program::statics` and `Program::part`
//! of [`super::RealBook`].
//!
//! Each compiled `gx_compile::statics::StaticRow` is one [`Static`] whose
//! routine id is [`BASE`]` + n` for the n-th static of the whole book, in card
//! order then printed order (above the spell routines, which are card ids, and
//! below the mana abilities at `0x2800`; up to 8,192 statics), and each of its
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
use gx_compile::statics::{Op as COp, PartRow, Rel as CRel};
use gx_view::ce::part::features::static_reads_hand_or_stack as reads;
use gx_view::ce::part::{Filter, Op, Part, Rel, Static, layer, linked, static_cond, zone_bit};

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
pub const END: u16 = 0x2800;

/// The statics of every card, by card id - 1.
pub struct Statics {
    by_card: Vec<Vec<Static>>,
    /// The condition code and argument of every static, by card and printed
    /// index (`Program::static_cond`, `Program::static_cond_arg`).
    conds: Vec<Vec<(u8, (u16, u8))>>,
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
    /// Some permanent has ascend (`Program::has_ascend`, CR 702.131b).
    ascend_any: bool,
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
    /// The program filters of scopes that need one, by (routine, part).
    filters: Vec<(u16, u8, gx_prog::filter::Filter)>,
    /// The gate filters of `CONTROLS_AT_LEAST` counts that test one, by
    /// (card, printed index) (`Program::static_cond_filter`, CR 611.3a).
    gates: Vec<(u16, u8, gx_prog::filter::Filter)>,
    /// Every part of every static, in routine order.
    parts: Vec<Part>,
    /// Index into `parts` of each static's first part, one entry per static
    /// plus one (the end).
    first: Vec<u32>,
}

/// The layer of a rule part: a granted rule is an ability, so layer 6 orders it
/// against a "loses all abilities" (CR 613.1f, 613.7); any other is a rules
/// effect (CR 613.11).
fn rule_layer(b: u16) -> u8 {
    if b & gx_compile::rule::GRANTED != 0 {
        layer::L6
    } else {
        layer::RULES
    }
}

/// The `gx-view` part of one compiled part row, and whether it is a
/// characteristic-defining ability (CR 604.3).
fn part_of(r: &PartRow, card: u16) -> Part {
    let link = linked::arg;
    let (layer, op, arg, p, t, cda) = match r.op {
        COp::ModPt { p, t } => (layer::L7C, Op::ModPt, 0, p, t, false),
        COp::AddKeywords(k) => (layer::L6, Op::AddKeywords, k, 0, 0, false),
        COp::RemoveKeywords(k) => (layer::L6, Op::RemoveKeywords, k, 0, 0, false),
        COp::Control => (layer::L2, Op::Control, Part::EFFECT_CONTROLLER, 0, 0, false),
        COp::Rule(b) => (rule_layer(b), Op::Rule, u64::from(b), 0, 0, false),
        COp::SetPt { p, t } => (layer::L7B, Op::SetPt, 0, p, t, false),
        COp::AddTypes(m) => (layer::L4, Op::AddTypes, u64::from(m), 0, 0, false),
        COp::SetTypes(m) => (layer::L4, Op::SetTypes, u64::from(m), 0, 0, false),
        COp::RemoveTypes(m) => (layer::L4, Op::RemoveTypes, u64::from(m), 0, 0, false),
        COp::RemoveSubtypes(a) => (layer::L4, Op::RemoveSubtypes, a, 0, 0, false),
        COp::Switch => (layer::L7D, Op::Switch, 0, 0, 0, false),
        COp::AddColors(m) => (layer::L5, Op::AddColors, u64::from(m), 0, 0, false),
        COp::SetColors(m) => (layer::L5, Op::SetColors, u64::from(m), 0, 0, false),
        COp::RemoveAll => (layer::L6, Op::RemoveAll, 0, 0, 0, false),
        COp::SetPower(v) => (layer::L7B, Op::SetPower, 0, v, 0, false),
        COp::SetToughness(v) => (layer::L7B, Op::SetToughness, 0, 0, v, false),
        COp::AddSubtypes(a) => (layer::L4, Op::AddSubtypes, a, 0, 0, false),
        COp::SetCreatureTypes(a) => (layer::L4, Op::SetCreatureSubtypes, a, 0, 0, false),
        COp::SetSubtypes(a) => (layer::L4, Op::SetSubtypes, a, 0, 0, false),
        // CR 607.2, 613.1d: the source's chosen type, read from its mark (D-M2).
        COp::AddChosenType => (layer::L4, Op::AddChosenType, 0, 0, 0, false),
        // CR 607.2a, 613.4b, 613.1d: the last linked card's size and creature
        // types, read from the link rows each walk (D-M2).
        COp::SetPtLinked(n) => (layer::L7B, Op::SetPt, link(linked::SET_PT, n), 0, 0, false),
        COp::AddTypesLinked(n) => (
            layer::L4,
            Op::AddChosenType,
            linked::arg(linked::ADD_TYPES, n),
            0,
            0,
            false,
        ),
        // CR 604.3, 613.4a: a counted base size is a CDA, layer 7a.
        COp::SetPtCount(a) => (layer::L7A, Op::SetPtCount, a, 1, 1, true),
        // CR 613.4c, 107.1a: a pump of one count on both sides (D-M2).
        COp::ModPtCount(a) => (layer::L7C, Op::ModPtCount, a, 1, 1, false),
        // CR 604.3, 208.2a, 613.4a: a `*/N` card's counted power, a layer-7a
        // CDA on the printed `*` base of 0, so adding the count to power alone
        // sets it and the printed toughness stays (D-M2).
        COp::SetPowerCount(a) => (layer::L7A, Op::ModPtCount, a, 1, 0, true),
        // CR 604.3, 208.2a: an `N/*` card's counted toughness, the same on the other side.
        COp::SetToughnessCount(a) => (layer::L7A, Op::ModPtCount, a, 0, 1, true),
        // CR 613.4c: the walk reads the object's own size, so no operand.
        COp::Double => (layer::L7C, Op::Double, 0, 0, 0, false),
        // CR 707.2, 613.1a: a static copy refuses at compile
        // (`statics::row`), so no static part ever names this op.
        COp::Copy { .. } => (layer::L1A, Op::Copy, 0, 0, 0, false),
        // CR 113.10, 613.1f, 603.3a: the granted trigger's routine, its row past the card's own.
        COp::GrantTrigger(i) => (
            layer::L6,
            Op::GrantTrigger,
            u64::from(super::trigger_routine(card, i).unwrap_or(0)),
            0,
            0,
            false,
        ),
        // CR 113.10a, 602.2: the granted ability's routine, its row past the card's own.
        COp::GrantActivated(i) => (
            layer::L6,
            Op::GrantActivated,
            u64::from(super::ABILITIES + card * 8 + u16::from(i)),
            0,
            0,
            false,
        ),
        // CR 701.54a: a Ring-bearer's parts are an effect's alone
        // (`real::effects`); no static makes one, so this part is inert.
        COp::RingBearer(_) | COp::Suspect(_) => (layer::RULES, Op::Rule, 0, 0, 0, false),
    };
    let s = r.scope;
    Part {
        ext: r.ext,
        layer,
        op,
        arg,
        p,
        t,
        from_regs: false,
        cda,
        filter: Filter {
            self_only: s.self_only,
            types_any: s.types_any,
            ctl: match s.ctl {
                CRel::Any => Rel::Any,
                CRel::You => Rel::You,
                CRel::Opponent => Rel::Opponent,
            },
            other: s.other,
            attached: s.attached,
        },
    }
}

impl Statics {
    /// The statics of `rows` (card id = index + 1). Routine ids are dense in
    /// book order; more statics than fit below [`END`] is an error.
    pub fn of(rows: &[Row]) -> Result<Self, String> {
        let mut by_card = Vec::with_capacity(rows.len());
        let mut conds = Vec::with_capacity(rows.len());
        let (mut conds_any, mut dynamic_any, mut unless_any) = (false, false, false);
        let (mut any, mut hand_stack) = (false, false);
        let mut ascend_any = false;
        let mut filters = Vec::new();
        let mut gates = Vec::new();
        let mut parts = Vec::new();
        let mut first = vec![0u32];
        for (k, r) in rows.iter().enumerate() {
            let mut v = Vec::with_capacity(r.statics.len());
            let mut c = Vec::with_capacity(r.statics.len());
            for (i, s) in r.statics.iter().enumerate() {
                let n = first.len() - 1;
                let routine = usize::from(BASE) + n;
                if routine >= usize::from(END) {
                    let total: usize = rows.iter().map(|r| r.statics.len()).sum();
                    return Err(format!(
                        "{total} statics leave no room for routine ids below {END:#06x} (card {} is past it)",
                        k + 1
                    ));
                }
                // Routine ids ascend with (card, i), so the table is sorted.
                for (k, p) in s.parts.iter().enumerate() {
                    if let Some(f) = p.scope.prog {
                        filters.push((routine as u16, k as u8, f));
                    }
                }
                parts.extend(s.parts.iter().map(|p| part_of(p, k as u16 + 1)));
                first.push(u32::try_from(parts.len()).map_err(|e| e.to_string())?);
                v.push(Static {
                    routine: routine as u16,
                    parts: u8::try_from(s.parts.len()).map_err(|e| e.to_string())?,
                    // CR 604.3: a characteristic-defining ability works in
                    // every zone; every other static is the battlefield's.
                    // CR 113.6b, 604.2: a static that says it works from its
                    // owner's graveyard is that zone's alone.
                    zones: if s.parts.iter().any(|p| {
                        matches!(
                            p.op,
                            COp::SetPtCount(_) | COp::SetPowerCount(_) | COp::SetToughnessCount(_)
                        )
                    }) {
                        zone_bit::ALL
                    } else if s.yard {
                        zone_bit::GRAVEYARD
                    } else {
                        0
                    },
                });
                conds_any |= s.cond != static_cond::NONE;
                dynamic_any |=
                    s.cond != static_cond::UNLESS_OTHER_POWER && s.cond >= static_cond::DYNAMIC;
                unless_any |= s.cond == static_cond::UNLESS_OTHER_POWER;
                ascend_any |= s.cond == static_cond::TEN_PERMANENTS;
                hand_stack |= reads(Op::AddTypes, 0, s.cond);
                c.push((s.cond, s.arg));
                // Card then printed order, so the table is sorted (D-M2).
                if let Some(f) = s.cond_filter {
                    gates.push((k as u16 + 1, i as u8, f));
                }
            }
            any |= !v.is_empty();
            by_card.push(v);
            conds.push(c);
        }
        let count_status = parts
            .iter()
            .any(|p| p.op.is_pt_count() && p.arg & gx_view::ce::part::COUNT_UNTAPPED != 0);
        hand_stack |= parts.iter().any(|p| reads(p.op, p.arg, static_cond::NONE));
        Ok(Self {
            hand_stack,
            by_card,
            conds,
            conds_any,
            dynamic_any,
            unless_any,
            any,
            ascend_any,
            off_field: Vec::new(),
            count_status,
            filters,
            gates,
            parts,
            first,
        })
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

    /// Whether some card has ascend as a static ability (`Program::has_ascend`,
    /// CR 702.131b): a game with none never counts permanents for it.
    pub fn ascend(&self) -> bool {
        self.ascend_any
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
        usize::from(card)
            .checked_sub(1)
            .and_then(|k| self.conds.get(k))
            .and_then(|v| v.get(usize::from(i)))
            .map_or(static_cond::NONE, |&(code, _)| code)
    }

    /// The condition's argument `(type mask, n)` for static `i` of card id
    /// `card` (`Program::static_cond_arg`, CR 611.3a, 119.1, 508.1c, 509.1b).
    pub fn cond_arg_of(&self, card: u16, i: u8) -> (u16, u8) {
        usize::from(card)
            .checked_sub(1)
            .and_then(|k| self.conds.get(k))
            .and_then(|v| v.get(usize::from(i)))
            .map_or((0, 0), |&(_, arg)| arg)
    }

    /// The gate filter of static `i` of card id `card`
    /// (`Program::static_cond_filter`), by binary search of the sorted table.
    pub fn cond_filter_of(&self, card: u16, i: u8) -> Option<&gx_prog::filter::Filter> {
        let at = self
            .gates
            .binary_search_by_key(&(card, i), |&(c, j, _)| (c, j))
            .ok()?;
        self.gates.get(at).map(|x| &x.2)
    }

    /// Whether some static's scope carries a program filter
    /// (`Program::has_part_filters`): a fact of the table, so a program with
    /// none keeps the layer walk on its five tests.
    pub fn has_part_filters(&self) -> bool {
        !self.filters.is_empty()
    }

    /// Whether some counted P/T part counts untapped objects
    /// (`Program::has_count_status`, CR 110.5, 604.3).
    pub fn has_count_status(&self) -> bool {
        self.count_status
    }

    /// The program filter of part `part` of static routine `routine`
    /// (`Program::part_filter`), by binary search of the sorted table.
    pub fn part_filter(&self, routine: u16, part: u8) -> Option<&gx_prog::filter::Filter> {
        let i = self
            .filters
            .binary_search_by_key(&(routine, part), |&(r, p, _)| (r, p))
            .ok()?;
        self.filters.get(i).map(|x| &x.2)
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
