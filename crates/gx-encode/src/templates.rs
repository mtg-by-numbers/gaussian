//! `gx-encode::templates`: static per-`(card, face)` ability and casting
//! templates precomputed once from a compiled [`Program`] and [`CardFacts`].
//!
//! Design: [22-encoders.md](../../../docs/hld/22-encoders.md); module map row
//! in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! Each card face receives deterministic [`AbilityTemplate`] records carrying
//! hashed `(feature_id, value)` leaves for zero-allocation lookup. Like
//! [`CardFacts`], the table is card data, never an observation; a viewer
//! reaches it only for known objects via [`crate::view::SeatView::templates_of`].

use gx_core::control::activate::MAX_ABILITIES;
use gx_prog::casting::{Casting, flag as cast_flag};
use gx_prog::op::Opcode;
use gx_prog::op::d02_ir_program_filters::Op as ProgOp;
use gx_prog::spell::{Ability, On, Pips, Spell, Target, Timing, Trigger, leg};
use gx_prog::subtype_kinds::ty;
use gx_view::ce::part::{Op as CeOp, Part, Program, Rel, Static, layout, zone_bit};

use crate::facts::{CardFacts, FaceFacts};

const MAX_TRIGGERS: u8 = 16;

/// Deterministic SplitMix64 feature hash mapped into `2..=i32::MAX` (reserving `0` and `1`).
#[inline]
pub const fn hash_feature(tag: u64, a: u64, b: u64) -> i32 {
    const RANGE: u64 = (i32::MAX as u64) - 1;
    let mut z = tag
        .wrapping_mul(0x9e37_79b9_7f4a_7c15)
        .wrapping_add(a.wrapping_mul(0xbf58_476d_1ce4_e5b9))
        .wrapping_add(b.wrapping_mul(0x94d0_49bb_1331_11eb));
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^= z >> 31;
    (2 + (z % RANGE)) as i32
}

macro_rules! define_tags {
    ($($name:ident = $val:literal),* $(,)?) => { $(pub const $name: u64 = $val;)* };
}

/// Hash domain tags (`100..=142`) for [`AbilityTemplate::leaves`].
pub mod tag {
    #[rustfmt::skip]
    define_tags!(
        TEMPLATE_KIND = 100, MANA_VALUE = 101, PIP_LANE = 102, HAS_X = 103, FLEX_PIPS = 104,
        TIMING = 105, MODES = 106, GIFT = 107, DIVIDE = 108, UNCOUNTERABLE = 109, REBOUND = 110,
        FACE_KIND_BIT = 111, FACE_EFFECT_BIT = 112, FACE_DAMAGE = 113, TARGET_COUNT = 114,
        TARGET_FLAG = 115, ROUTINE_OPCODE = 116, ALT_CAST_FLAG = 117, ALT_CAST_RIDER = 118,
        ALT_SPECIAL = 119, ABILITY_TAP = 120, ABILITY_MANA = 121, ABILITY_ZONE = 122,
        ABILITY_ANY_PLAYER = 123, ABILITY_LEG_KIND = 124, ABILITY_EFFECT_BIT = 125,
        ABILITY_LOYALTY = 126, ABILITY_ATTACH = 127, ABILITY_GRANT = 128, PRODUCES_BIT = 129,
        PRODUCES_ANY = 130, TRIGGER_ON = 131, TRIGGER_STEP = 132, TRIGGER_SEAT = 133,
        TRIGGER_THIS = 134, TRIGGER_ZONE = 135, STATIC_ZONES = 136, STATIC_COND = 137,
        PART_LAYER = 138, PART_OP = 139, PART_PT = 140, PART_SCOPE = 141, PART_KW_BIT = 142,
    );
}

/// Structural category of a precomputed static ability template.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum TemplateKind {
    SpellCast = 0,
    AltCast = 1,
    ManaAbility = 2,
    ActivatedAbility = 3,
    TriggeredAbility = 4,
    StaticAbility = 5,
}

/// Lookup key naming one [`AbilityTemplate`] within [`CardTemplates`].
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct TemplateKey {
    pub card: u16,
    pub face: u8,
    pub kind: TemplateKind,
    pub ordinal: u8,
}

/// One precomputed ability or casting template for a `(card, face)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AbilityTemplate {
    pub kind: TemplateKind,
    pub index: u8,
    /// Precomputed 1-bit property flags (see [`AbilityTemplate::STRATEGIC_MANA`]).
    pub flags: u8,
    pub routine: u16,
    pub leaves: Vec<(i32, i32)>,
}

impl AbilityTemplate {
    /// Precomputed flag bit: this [`TemplateKind::ManaAbility`] is strategically
    /// non-redundant with `AUTOPAY` (sacrifice-cost, special non-tap/non-mana
    /// cost, or variable board-counted mana production).
    pub const STRATEGIC_MANA: u8 = 1 << 0;

    /// Returns `true` when this template is a strategically non-redundant
    /// Priority mana ability (O(1) precomputed bit test).
    #[inline]
    pub const fn is_strategic_mana(&self) -> bool {
        self.flags & Self::STRATEGIC_MANA != 0
    }
}

/// Precomputed [`AbilityTemplate`] table indexed by `(card, face)` (`1..=cards`).
#[derive(Clone, Debug, Default)]
pub struct CardTemplates {
    faces: Vec<Vec<AbilityTemplate>>,
    index: Vec<u32>,
}

impl CardTemplates {
    /// Precomputes static ability templates for card ids `1..=cards` of `p`.
    pub fn build(p: &dyn Program, cards: u16, facts: &CardFacts) -> Self {
        let mut faces = Vec::with_capacity(usize::from(cards) + 1);
        let mut index = Vec::with_capacity(usize::from(cards) + 2);
        index.push(0);
        for card in 0..=cards {
            if card != 0 {
                let n = faces_of_layout(p.layout(card));
                faces.extend((0..n).map(|f| build_face(p, card, f, facts.get(card, f))));
            }
            index.push(faces.len() as u32);
        }
        Self { faces, index }
    }

    /// Returns all templates for `(card, face)`, or an empty slice.
    #[inline]
    pub fn get(&self, card: u16, face: u8) -> &[AbilityTemplate] {
        let i = usize::from(card);
        let (Some(&start), Some(&end)) = (self.index.get(i), self.index.get(i + 1)) else {
            return &[];
        };
        let Some(at) = start.checked_add(u32::from(face)).filter(|&a| a < end) else {
            return &[];
        };
        self.faces.get(at as usize).map_or(&[], Vec::as_slice)
    }

    /// Returns the template matching `key`, or `None`.
    pub fn get_key(&self, key: TemplateKey) -> Option<&AbilityTemplate> {
        self.get(key.card, key.face)
            .iter()
            .find(|t| t.kind == key.kind && t.index == key.ordinal)
    }
    /// Returns `true` when `(card, face, ability_idx)` is a precomputed
    /// strategic Priority mana ability (O(1) bit check on the matching
    /// [`AbilityTemplate`]).
    #[inline]
    pub fn is_strategic_mana(&self, card: u16, face: u8, ability_idx: u8) -> bool {
        card != 0
            && self
                .get(card, face)
                .iter()
                .find(|t| t.kind == TemplateKind::ManaAbility && t.index == ability_idx)
                .is_some_and(AbilityTemplate::is_strategic_mana)
    }

    /// Finds the index within `self.get(card, face)` of activated or mana ability `ability_idx`.
    pub fn find_activated(&self, card: u16, face: u8, ability_idx: u8) -> Option<usize> {
        self.get(card, face).iter().position(|t| {
            matches!(
                t.kind,
                TemplateKind::ManaAbility | TemplateKind::ActivatedAbility
            ) && t.index == ability_idx
        })
    }
    /// Finds the index within `self.get(card, face)` matching `routine`.
    pub fn find_by_routine(&self, card: u16, face: u8, routine: u16) -> Option<usize> {
        (routine != 0).then(|| {
            self.get(card, face)
                .iter()
                .position(|t| t.routine == routine)
        })?
    }
    /// Builds a template for a Layer-6 dynamically granted routine (CR 113.10, 613.1f).
    pub fn build_granted_routine(p: &dyn Program, routine: u16) -> Option<AbilityTemplate> {
        if routine == 0 {
            return None;
        }
        let mut tpl = p
            .ability_by_routine(routine)
            .map(|ab| build_ability(0, &ab, None))
            .or_else(|| {
                p.trigger_by_routine(routine)
                    .map(|tr| build_trigger(0, &tr, 0))
            })?;
        if tpl.routine == 0 {
            tpl.routine = routine;
        }
        Some(tpl)
    }
    /// Number of cards covered (`1..=cards`).
    pub fn cards(&self) -> u16 {
        u16::try_from(self.index.len().saturating_sub(2)).unwrap_or(u16::MAX)
    }
    /// Total number of `(card, face)` entries stored.
    pub fn face_count(&self) -> usize {
        self.faces.len()
    }
}

impl crate::view::SeatView<'_> {
    /// Static ability templates of `o`'s card for `face`, fenced on what this
    /// seat knows (`&[]` when `!o.known || o.card == 0`).
    #[inline]
    pub fn templates_of<'t>(
        &self,
        o: &crate::view::Object,
        face: u8,
        t: &'t CardTemplates,
    ) -> &'t [AbilityTemplate] {
        if !o.known || o.card == 0 {
            &[]
        } else {
            t.get(o.card, face)
        }
    }
}

/// Number of faces to index for a card layout.
pub const fn faces_of_layout(card_layout: u8) -> u8 {
    use layout::*;
    match card_layout {
        SPLIT | ROOM => 3,
        MODAL | ADVENTURE | OMEN | PROTOTYPE | BESTOW | TRANSFORMING | FLIP | MELD => 2,
        _ => 1,
    }
}

struct Leaves(Vec<(i32, i32)>);

impl Leaves {
    fn new(kind: TemplateKind, cap: usize) -> Self {
        let mut l = Self(Vec::with_capacity(cap));
        l.put(tag::TEMPLATE_KIND, kind as u64, 1);
        l
    }
    fn put(&mut self, t: u64, a: u64, v: i32) {
        self.0.push((hash_feature(t, a, 0), v));
    }
    fn put2(&mut self, t: u64, a: u64, b: u64, v: i32) {
        self.0.push((hash_feature(t, a, b), v));
    }
    fn nz_key(&mut self, t: u64, a: u8) {
        if a != 0 {
            self.put(t, u64::from(a), 1);
        }
    }
    fn timing(&mut self, timing: Timing) {
        self.put(tag::TIMING, u64::from(matches!(timing, Timing::Sorcery)), 1);
    }
    fn nz(&mut self, pairs: &[(u64, i32)]) {
        for &(t, v) in pairs {
            if v != 0 {
                self.put(t, 0, v);
            }
        }
    }
    fn bits(&mut self, t: u64, mask: u64, range: core::ops::Range<u64>) {
        for bit in range {
            if mask & (1 << bit) != 0 {
                self.put(t, bit, 1);
            }
        }
    }
    fn pips(&mut self, pips: Pips) {
        self.nz(&[(tag::MANA_VALUE, pips.iter().map(|&c| i32::from(c)).sum())]);
        for (lane, &count) in pips.iter().enumerate() {
            if count > 0 {
                self.put(tag::PIP_LANE, lane as u64, i32::from(count));
            }
        }
    }
    fn targets(&mut self, targets: &[Target]) {
        if targets.is_empty() {
            return;
        }
        self.put(tag::TARGET_COUNT, 0, targets.len() as i32);
        let flags = targets.iter().fold(0u64, |acc, t| {
            acc | u64::from(t.players)
                | (u64::from(t.types & Target::OPPONENTS != 0) << 1)
                | (u64::from(t.types & ty::CREATURE != 0) << 2)
                | (u64::from(t.types & (ty::ARTIFACT | ty::ENCHANTMENT) != 0) << 3)
                | (u64::from(t.types & ty::LAND != 0) << 4)
                | (u64::from(t.zones & Target::YOURS != 0) << 5)
                | (u64::from(t.zones & zone_bit::GRAVEYARD != 0) << 6)
                | (u64::from(t.zones & zone_bit::STACK != 0) << 7)
        });
        self.bits(tag::TARGET_FLAG, flags, 0..8);
    }
    fn opcodes(&mut self, ops: &[ProgOp]) {
        let mut seen = [0u64; 4];
        for &op in ops {
            let (word, bit) = (usize::from(op.opcode >> 6), 1u64 << (op.opcode & 63));
            if seen[word] & bit == 0 {
                seen[word] |= bit;
                self.put(tag::ROUTINE_OPCODE, u64::from(op.opcode), 1);
            }
        }
    }
    fn finish_with_flags(
        self,
        kind: TemplateKind,
        index: u8,
        flags: u8,
        routine: u16,
    ) -> AbilityTemplate {
        AbilityTemplate {
            kind,
            index,
            flags,
            routine,
            leaves: self.0,
        }
    }
    fn finish(self, kind: TemplateKind, index: u8, routine: u16) -> AbilityTemplate {
        self.finish_with_flags(kind, index, 0, routine)
    }
    fn finish_effect(mut self, kind: TemplateKind, index: u8, eff: &Spell<'_>) -> AbilityTemplate {
        self.targets(eff.targets);
        self.opcodes(eff.ops);
        self.finish(kind, index, eff.routine)
    }
    fn finish_effect_flags(
        mut self,
        kind: TemplateKind,
        index: u8,
        flags: u8,
        eff: &Spell<'_>,
    ) -> AbilityTemplate {
        self.targets(eff.targets);
        self.opcodes(eff.ops);
        self.finish_with_flags(kind, index, flags, eff.routine)
    }
}

fn build_face(p: &dyn Program, c: u16, f: u8, ff: Option<&FaceFacts>) -> Vec<AbilityTemplate> {
    let mut out = Vec::new();
    let face = p.face(c, f);
    if face.types & ty::LAND == 0
        && let Some(s) = p.spell(c, f)
    {
        out.push(build_spell(p, c, f, &s, face.mana_value, ff));
    }
    push_alt_casts(&mut out, p, c, f);
    out.extend(
        (0..MAX_ABILITIES).map_while(|i| p.ability(c, f, i).map(|a| build_ability(i, &a, ff))),
    );
    out.extend((0..MAX_TRIGGERS).map_while(|i| {
        p.trigger(c, f, i)
            .map(|tr| build_trigger(i, &tr, p.trigger_zone(c, f, i)))
    }));
    out.extend(
        p.statics(c, f)
            .iter()
            .enumerate()
            .map(|(i, st)| build_static(p, i as u8, st, p.static_cond(c, f, i as u8))),
    );
    out
}

fn push_alt_casts(out: &mut Vec<AbilityTemplate>, p: &dyn Program, c: u16, f: u8) {
    let (rider, castings) = (p.alt_rider(c, f), p.casting(c, f));
    out.extend(
        castings
            .iter()
            .enumerate()
            .map(|(i, r)| build_alt_cast(i as u8, r, rider)),
    );
    let mut idx = castings.len() as u8;
    let mut add = |kind: u64, pips: Pips, param: i32| {
        let mut l = Leaves::new(TemplateKind::AltCast, 10);
        l.put(tag::ALT_SPECIAL, kind, param);
        l.pips(pips);
        out.push(l.finish(TemplateKind::AltCast, idx, 0));
        idx = idx.saturating_add(1);
    };
    if f == 0 {
        let morph = p.morph_cost(c);
        let fd =
            (morph.is_none() && p.has_face_down_cast(c)).then_some(([0, 0, 0, 0, 0, 0, 0, 3], 1));
        for (k, spec) in [
            (1, p.suspend(c).map(|(n, p)| (p, i32::from(n)))),
            (2, p.foretell_cost(c).map(|p| (p, 1))),
            (3, p.plot_cost(c).map(|p| (p, 1))),
            (4, morph.map(|p| (p, 1))),
            (5, fd),
        ] {
            if let Some((pips, param)) = spec {
                add(k, pips, param);
            }
        }
    }
    if let Some(pips) = p.madness_cost(c, f) {
        add(6, pips, 1);
    }
}

fn build_spell(
    p: &dyn Program,
    c: u16,
    f: u8,
    s: &Spell<'_>,
    mv: u8,
    ff: Option<&FaceFacts>,
) -> AbilityTemplate {
    let mut l = Leaves::new(TemplateKind::SpellCast, 24);
    l.put(tag::MANA_VALUE, 1, i32::from(mv));
    l.pips(s.cost);
    l.nz(&[
        (tag::HAS_X, i32::from(s.x != 0)),
        (tag::FLEX_PIPS, p.flex_pips(c, f).len() as i32),
    ]);
    l.timing(s.timing);
    // The tag says "always": a spell that is safe only while a condition holds hasn't it.
    let always = |k: &gx_prog::spell::Cond| k.kind == gx_prog::spell::cond::NONE;
    let uncounterable = p.cant_be_countered(c, f).is_some_and(always);
    l.nz(&[
        (tag::MODES, i32::from(s.modes)),
        (tag::GIFT, i32::from(s.gift)),
        (tag::DIVIDE, i32::from(s.divide != 0)),
        (tag::UNCOUNTERABLE, i32::from(uncounterable)),
        (tag::REBOUND, i32::from(p.rebound(c, f))),
    ]);
    if let Some(ff) = ff {
        l.bits(tag::FACE_KIND_BIT, u64::from(ff.kind), 0..8);
        l.bits(tag::FACE_EFFECT_BIT, u64::from(ff.effects), 8..24);
        l.nz(&[(tag::FACE_DAMAGE, i32::from(ff.face_damage.max(0)))]);
    }
    l.finish_effect(TemplateKind::SpellCast, 0, s)
}

#[rustfmt::skip]
const CAST_FLAGS: [u32; 13] = [
    cast_flag::FLASHBACK, cast_flag::PRINTED, cast_flag::REDUCE, cast_flag::ADDITIONAL,
    cast_flag::KICK, cast_flag::MULTI, cast_flag::PER_TYPE, cast_flag::PER_POWER,
    cast_flag::TAP_PAY, cast_flag::ALTERNATIVE, cast_flag::CHOICE, cast_flag::FLASH_FOR,
    cast_flag::DELVE,
];

fn build_alt_cast(idx: u8, c: &Casting, rider: u8) -> AbilityTemplate {
    let mut l = Leaves::new(TemplateKind::AltCast, 12);
    l.pips(c.pips);
    for (bit, &mask) in CAST_FLAGS.iter().enumerate() {
        if c.flags & mask != 0 {
            l.put(tag::ALT_CAST_FLAG, bit as u64, 1);
        }
    }
    l.nz_key(tag::ALT_CAST_RIDER, rider);
    if c.alt.kind != 0 {
        l.put(
            tag::ABILITY_LEG_KIND,
            c.alt.kind.into(),
            c.alt.n.max(1).into(),
        );
    }
    l.finish(TemplateKind::AltCast, idx, 0)
}

fn build_ability(idx: u8, ab: &Ability<'_>, ff: Option<&FaceFacts>) -> AbilityTemplate {
    let kind = if ab.mana {
        TemplateKind::ManaAbility
    } else {
        TemplateKind::ActivatedAbility
    };
    let mut l = Leaves::new(kind, 20);
    l.pips(ab.cost);
    l.nz(&[
        (tag::ABILITY_TAP, ab.tap.into()),
        (tag::ABILITY_MANA, ab.mana.into()),
    ]);
    l.nz_key(tag::ABILITY_ZONE, ab.zone);
    l.nz(&[(tag::ABILITY_ANY_PLAYER, ab.any_player.into())]);
    l.timing(ab.effect.timing);
    for leg in ab.costs {
        l.put(tag::ABILITY_LEG_KIND, leg.kind.into(), leg.n.max(1).into());
    }
    if let Some(f) = ff {
        push_ability_facts(&mut l, idx, ab.mana, f);
    }
    let flags = if is_strategic_mana_ability(ab) {
        AbilityTemplate::STRATEGIC_MANA
    } else {
        0
    };
    l.finish_effect_flags(kind, idx, flags, &ab.effect)
}

/// Returns `true` when `ab` is a mana ability that is strategically
/// non-redundant with `AUTOPAY`:
/// 1. Sacrifice-cost or special non-tap/non-life cost legs;
/// 2. Variable / board-counted mana routines (`Count`, `ForEachObj`, `CountCounters`);
/// 3. Non-tap, zero-mana-cost mana abilities (excluding mana-cost filter loops).
fn is_strategic_mana_ability(ab: &Ability<'_>) -> bool {
    if !ab.mana {
        return false;
    }
    if ab.costs.iter().any(|c| is_strategic_mana_leg(c.kind)) {
        return true;
    }
    if ab
        .effect
        .ops
        .iter()
        .any(|op| is_variable_mana_opcode(op.opcode))
    {
        return true;
    }
    !ab.tap && ab.cost.iter().all(|&c| c == 0)
}

const fn is_strategic_mana_leg(kind: u8) -> bool {
    matches!(
        kind,
        leg::SACRIFICE_SELF
            | leg::SACRIFICE
            | leg::SACRIFICE_OTHER
            | leg::SACRIFICE_OTHER_POWER
            | leg::TAP_UNTAPPED
            | leg::TAP_POWER
            | leg::ADD_COUNTERS_SELF
            | leg::REMOVE_COUNTERS_SELF
            | leg::DISCARD
            | leg::DISCARD_RANDOM
            | leg::MOVE
            | leg::MOVE_EXILE
    )
}

const fn is_variable_mana_opcode(opcode: u8) -> bool {
    opcode == Opcode::Count as u8
        || opcode == Opcode::ForEachObj as u8
        || opcode == Opcode::CountCounters as u8
}

fn push_ability_facts(l: &mut Leaves, idx: u8, mana: bool, f: &FaceFacts) {
    if mana {
        l.bits(tag::PRODUCES_BIT, u64::from(f.produces), 0..6);
        l.nz(&[(tag::PRODUCES_ANY, f.produces_any.into())]);
    }
    if let Some(af) = f.abilities.get(usize::from(idx)) {
        l.bits(tag::ABILITY_EFFECT_BIT, u64::from(af.effects), 0..9);
        l.nz(&[
            (tag::ABILITY_LOYALTY, i32::from(af.loyalty)),
            (tag::ABILITY_ATTACH, i32::from(af.attach)),
            (tag::ABILITY_GRANT, i32::from(af.grant)),
        ]);
    }
}

fn build_trigger(idx: u8, tr: &Trigger<'_>, tzone: u8) -> AbilityTemplate {
    let mut l = Leaves::new(TemplateKind::TriggeredAbility, 16);
    let (code, step) = match tr.on {
        On::Step(s) => (7, Some(s)),
        on => (pos(&ON_TABLE, &on), None),
    };
    l.put(tag::TRIGGER_ON, code, 1);
    if let Some(s) = step {
        l.put(tag::TRIGGER_STEP, u64::from(s), 1);
    }
    l.put(tag::TRIGGER_SEAT, u64::from(tr.seat), 1);
    l.put(tag::TRIGGER_THIS, u64::from(tr.this), 1);
    l.nz_key(tag::TRIGGER_ZONE, tzone);
    l.finish_effect(TemplateKind::TriggeredAbility, idx, &tr.effect)
}

fn build_static(p: &dyn Program, idx: u8, st: &Static, cond: u8) -> AbilityTemplate {
    let mut l = Leaves::new(TemplateKind::StaticAbility, 12);
    l.nz_key(tag::STATIC_ZONES, st.zones);
    l.nz_key(tag::STATIC_COND, cond);
    for part_idx in 0..st.parts {
        if let Some(part) = p.part(st.routine, part_idx) {
            push_part(&mut l, &part);
        }
    }
    l.finish(TemplateKind::StaticAbility, idx, st.routine)
}

fn push_part(l: &mut Leaves, part: &Part) {
    let op_code = pos(&CE_OP_TABLE, &part.op);
    l.put(tag::PART_LAYER, u64::from(part.layer), 1);
    l.put(tag::PART_OP, op_code, 1);
    for (axis, v) in [(0, part.p), (1, part.t)] {
        if v != 0 {
            l.put(tag::PART_PT, axis, i32::from(v));
        }
    }
    let f = &part.filter;
    let scope = match (f.self_only, f.attached, f.ctl, f.other) {
        (true, ..) => 1,
        (_, true, ..) => 2,
        (_, _, Rel::You, false) => 3,
        (_, _, Rel::You, true) => 4,
        (_, _, Rel::Opponent, _) => 5,
        (_, _, Rel::Any, false) => 6,
        (_, _, Rel::Any, true) => 7,
    };
    l.put2(tag::PART_SCOPE, scope, u64::from(f.types_any), 1);
    if matches!(part.op, CeOp::AddKeywords | CeOp::RemoveKeywords) {
        let mut mask = part.arg;
        while mask != 0 {
            l.put2(
                tag::PART_KW_BIT,
                op_code,
                u64::from(mask.trailing_zeros()),
                1,
            );
            mask &= mask - 1;
        }
    }
}

#[rustfmt::skip]
const ON_TABLE: [On; 48] = [
    On::Enter, On::Die, On::Leave, On::ToExile(zone_bit::BATTLEFIELD), On::LeaveToHand, On::ToGraveyard,
    On::Step(0), On::Attacks, On::Blocks, On::Tapped, On::Cast, On::Draw, On::GainLife,
    On::LoseLife, On::Damage, On::Discard, On::Transforms, On::TurnedFaceUp, On::ManifestDread,
    On::RingTempts, On::Unattached, On::ClassLevel, On::Unblocked, On::BlockersDeclared,
    On::Chapter, On::Countered, On::PlayerLoses, On::PhasesOut, On::DamagePrevented,
    On::Sacrifice, On::State, On::BecomesTarget, On::LeaveGraveyard, On::CommitsCrime,
    On::Room, On::CopiesSpell, On::Unlock, On::FullyUnlock, On::GetsEnergy,
    On::DayNightChanges, On::ControlChange, On::BecomesMonstrous, On::Connives,
    On::CreatesToken, On::ExertAttack, On::Exerts, On::Fights, On::Crewed,
];

#[rustfmt::skip]
const CE_OP_TABLE: [CeOp; 27] = [
    CeOp::Control, CeOp::AddTypes, CeOp::SetTypes, CeOp::RemoveTypes, CeOp::AddSubtypes,
    CeOp::RemoveSubtypes, CeOp::SetSubtypes, CeOp::AddColors, CeOp::SetColors,
    CeOp::AddKeywords, CeOp::RemoveKeywords, CeOp::RemoveAll, CeOp::SetPt, CeOp::ModPt,
    CeOp::Switch, CeOp::Rule, CeOp::Copy, CeOp::SetCreatureSubtypes, CeOp::ClearLandSubtypes,
    CeOp::SetPower, CeOp::SetToughness, CeOp::ModPtCount, CeOp::SetPtCount, CeOp::AddChosenType,
    CeOp::Double, CeOp::GrantTrigger, CeOp::GrantActivated,
];

fn pos<T: PartialEq>(tbl: &[T], v: &T) -> u64 {
    tbl.iter().position(|x| x == v).map_or(0, |i| i as u64 + 1)
}
