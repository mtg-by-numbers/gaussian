//! Stateless per-`choose` observation stager and deterministic hidden-zone redeal.
//! Design: [28-rl-interface-spec.md](../../../../docs/hld/28-rl-interface-spec.md).

use core::mem::offset_of;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use gx_core::chosen::{CHOSEN_COLOUR_LINK, CHOSEN_TYPE_LINK};
use gx_core::control::{
    self, Ctx, Decision, Env, FrameKind, Outcome, StoreRng, combat, game, priority, step, turn,
};
use gx_core::legal::{self, Sink};
use gx_core::marks::link as mark_link;
use gx_encode::facts::CardFacts;
use gx_front::json::Value;
use gx_prog::format::FormatId;
use gx_prog::subtype_kinds::ty as card_ty;
use gx_state::event::emit::{
    CREATE_COPY, CREATE_TOKEN, SOURCELESS, cast_as, combat_at, emit, with_class_level, with_solved,
};
use gx_state::event::verify::{self, Damaged};
use gx_state::event::{
    EmitDerived, EmitStore, Event, EventKind, counter, designation, facet, mana, push_ability,
    stack_word, tally,
};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d04_control_stack::{
    FrameGame, FrameHeader, FramePriority, FrameStep, FrameTurn,
};
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Program, layout, split};
use gx_view::sba_cand::counter as ctr;

use crate::sbagent::choice::color_idx;
use crate::sbagent::msg::{
    Candidate, Choose, ChosenRec, ObjRec, Observation, PermanentRec, Player, StackRec, WireTarget,
};
use crate::shadow::belief::fold_turn_history_events;
use crate::shadow::observed::{fold_stub_sizes, stage_observed};
use crate::shadow::prog::{stack_ability_routine, subtypes_for};
use crate::shadow::redeal::{BeliefStageStats, PlannedCard, plan_legacy_redeal, plan_seat_redeal};
use crate::shadow::{ShadowProgram, ShadowSession, build_facts_with_cardlib};

const TYPES: &str = "artifact battle conspiracy creature dungeon enchantment instant kindred land phenomenon plane planeswalker scheme sorcery vanguard";
const SUPERTYPES: &str = "basic legendary ongoing snow world";
pub(crate) const KWS: &str = "flying reach first_strike double_strike deathtouch lifelink trample vigilance haste menace defender indestructible hexproof shroud flash infect wither ward protection landwalk fear intimidate shadow horsemanship skulk flanking banding hexproof_from toxic split_second phasing decayed changeling devoid prowess exalted morph disguise kicker convoke affinity suspend cumulative_upkeep unearth madness foretell cascade flashback";

pub struct StagedState {
    pub buf: Box<(n4::Store, n4::Derived, Scratch)>,
    pub prog: ShadowProgram,
    pub facts: Arc<CardFacts>,
    pub decision: Decision,
    pub codes: Vec<u32>,
    pub v2_to_obj: BTreeMap<String, ObjRef>,
    pub obj_to_v2: BTreeMap<u16, String>,
    pub lossy_reasons: Vec<String>,
    /// Observed keyword changes no routine can stage (a ward cost or protection quality the
    /// wire leaves out), counted rather than made lossy.
    pub observed_unstaged: u32,
    pub belief_stats: BeliefStageStats,
    pub seat: u8,
    pub ordinal: u32,
    pub seed: u64,
}

impl StagedState {
    pub fn apply(&mut self, idx: usize) -> Option<Decision> {
        let ((g, d, x), mut src) = (
            (&mut self.buf.0, &mut self.buf.1, &mut self.buf.2),
            StoreRng,
        );
        let mut env = Env::new(&mut src, &self.prog, x);
        let i = u16::try_from(idx).ok()?;
        let out =
            control::apply::<NoJournal, (), _, _>(g, d, &mut (), &mut env, self.decision.tag, i)
                .ok()?;
        let Outcome::Decision(dec) = out else {
            return None;
        };
        (self.decision, self.codes) = (dec, collect_codes(g, d, x, &self.prog, dec));
        Some(dec)
    }
    pub fn attacker_v2(&self, row: u32) -> Option<String> {
        let slot = self.buf.0.combatants.get(row as usize)?.obj & 0xffff;
        self.obj_to_v2.get(&(slot as u16)).cloned()
    }
}

struct Stager<'a> {
    sess: &'a ShadowSession,
    viewer: u8,
    buf: Box<(n4::Store, n4::Derived, Scratch)>,
    prog: ShadowProgram,
    dyn_stubs: bool,
    init_stubs: BTreeSet<u16>,
    /// Stubs whose base size is known (a token copy of a known card): an observed size
    /// difference on them is an effect, not part of the stub.
    known_base: BTreeSet<u16>,
    dyn_pool: Vec<(Option<String>, bool, u16)>,
    extra_keys: BTreeMap<u16, i32>,
    used_keys: BTreeSet<i32>,
    v2_to_obj: BTreeMap<String, ObjRef>,
    obj_to_v2: BTreeMap<u16, String>,
    lossy: Vec<String>,
    observed_unstaged: u32,
    belief_stats: BeliefStageStats,
    vis: [BTreeMap<u16, u32>; 2],
    hidden_slots: [Vec<u16>; 2],
    attaches: Vec<(ObjRef, String)>,
    attackers: Vec<(ObjRef, u8)>,
    blockers: Vec<(ObjRef, Vec<String>)>,
}

impl<'a> Stager<'a> {
    fn new(sess: &'a ShadowSession, viewer: u8, seed: u64) -> Self {
        let mut buf = Box::new((n4::Store::EMPTY, n4::Derived::ZERO, Scratch::ZERO));
        buf.0.set_rng(&Xoshiro256::from_seed(seed));
        let r = buf.0.regions();
        r.header.seat_fields[0] = 2;
        r.header.seat_fields[6] = FormatId::Pauper as u8;
        r.header.seat_fields[offset_of!(SeatHeader, flags)] |= verify::AUTOPAY;
        for s in 0..2 {
            (r.seats[s].life, r.seat_facts[s].start_life) = (20, 20);
        }
        let used_keys = sess
            .oracle_keys
            .iter()
            .copied()
            .filter(|&k| k > 0)
            .collect();
        Self {
            sess,
            viewer,
            buf,
            prog: (*sess.prog).clone(),
            dyn_stubs: false,
            init_stubs: BTreeSet::new(),
            known_base: BTreeSet::new(),
            dyn_pool: Vec::new(),
            extra_keys: BTreeMap::new(),
            used_keys,
            v2_to_obj: BTreeMap::new(),
            obj_to_v2: BTreeMap::new(),
            lossy: Vec::new(),
            observed_unstaged: 0,
            belief_stats: BeliefStageStats::default(),
            vis: [BTreeMap::new(), BTreeMap::new()],
            hidden_slots: [Vec::new(), Vec::new()],
            attaches: Vec::new(),
            attackers: Vec::new(),
            blockers: Vec::new(),
        }
    }
    fn emit(&mut self, ev: Event) -> Result<ObjRef, String> {
        emit::<NoJournal, (), n4::Store>(&mut self.buf.0, &mut self.buf.1, &mut (), &ev, &[])
            .map_err(|e| format!("{e:?}"))
    }
    fn stack_word(&mut self, obj: ObjRef, b: u32, pool: u32, idx: u8, n: u8) {
        let ev = Event::new(EventKind::StackWord, 0)
            .with_a(obj.to_u32())
            .with_b(b)
            .with_c(stack_word::c(pool, idx, n));
        let _ = self.emit(ev);
    }
    fn create(&mut self, ow: u8, to: u8, card: u16) -> Result<ObjRef, String> {
        self.create_made(ow, to, card, false, false)
    }
    fn create_made(
        &mut self,
        ow: u8,
        to: u8,
        card: u16,
        tok: bool,
        copy: bool,
    ) -> Result<ObjRef, String> {
        let slot = {
            let r = self.buf.0.regions();
            (0..r.slots.len()).find(|&i| zone::bit(r.free, i))
        }
        .ok_or("no_free_slot")?;
        let a = (slot as u32)
            | if tok || copy {
                u32::from(card) << 16
            } else {
                0
            };
        let fl = if tok {
            CREATE_TOKEN
        } else if copy {
            CREATE_COPY
        } else {
            0
        };
        let ev = Event::zone_move(0, a, pack_dest(to, Pos::Bottom), Cause::Create)
            .with_b(u32::from(card) | (u32::from(ow) << 24))
            .with_flags(fl);
        let obj = self.emit(ev)?;
        if tok && copy {
            self.buf.0.regions().slots[usize::from(obj.slot)].status |= status::COPY;
        }
        Ok(obj)
    }
    fn mark_known_to_viewer(&mut self, obj: ObjRef) {
        self.buf.0.regions().slots[usize::from(obj.slot)].known |= 1u8 << self.viewer;
    }
    fn bind(&mut self, id: &str, obj: ObjRef) {
        if !id.is_empty() {
            self.v2_to_obj.insert(id.to_owned(), obj);
            self.obj_to_v2.insert(obj.slot, id.to_owned());
        }
    }
    fn bind_stub(&mut self, base_id: Option<u16>, rec: &ObjRec, pt_delta: (i32, i32)) -> u16 {
        let face = face_from_rec_with_delta(rec, pt_delta);
        let subs = subtypes_for(&self.prog, &rec.subtypes);
        let nm = rec
            .card_name
            .as_deref()
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        if let Some(id) = base_id {
            if self.init_stubs.insert(id) {
                self.prog.set_stub(id, face);
                self.prog.set_stub_subtypes(id, subs);
                self.maybe_record_stub_key(id, nm.as_deref(), rec.is_token);
                self.dyn_stubs = true;
                return id;
            }
            if self.prog.face(id, 0) == face && self.prog.subtypes(id, 0) == subs {
                return id;
            }
        }
        if let Some(&(_, _, id)) = self.dyn_pool.iter().find(|(n, tok, id)| {
            *tok == rec.is_token
                && *n == nm
                && self.prog.face(*id, 0) == face
                && self.prog.subtypes(*id, 0) == subs
        }) {
            return id;
        }
        self.dyn_stubs = true;
        let id = self.prog.push_stub(face);
        self.prog.set_stub_subtypes(id, subs);
        self.maybe_record_stub_key(id, nm.as_deref(), rec.is_token);
        self.dyn_pool.push((nm, rec.is_token, id));
        id
    }
    fn maybe_record_stub_key(&mut self, id: u16, name: Option<&str>, is_token: bool) {
        if !is_token
            && let Some(nm) = name
            && let k = self.sess.lookup_oracle_key(nm)
            && k > 0
            && self.used_keys.insert(k)
        {
            self.extra_keys.insert(id, k);
        }
    }
    fn resolve_with_delta(&mut self, rec: &ObjRec, pt_delta: (i32, i32)) -> (u16, bool, u16) {
        if let Some(full) = rec.full_name.as_deref()
            && let Some((front, back)) = full.split_once(" // ")
            && rec
                .card_name
                .as_deref()
                .is_some_and(|n| !n.eq_ignore_ascii_case(front) && n.eq_ignore_ascii_case(back))
            && let Some(id) = self.sess.lookup_card(full, rec.is_token)
            && id < self.prog.stub_base()
        {
            return (id, true, id);
        }
        let id = rec
            .card_name
            .as_deref()
            .and_then(|nm| self.sess.lookup_card(nm, rec.is_token));
        if let Some(id) = id {
            if id >= self.prog.stub_base() {
                let slot_id = self.bind_stub(Some(id), rec, pt_delta);
                return (slot_id, false, id);
            }
            return (id, false, id);
        }
        if let Some(id) = rec
            .card_name
            .as_deref()
            .and_then(|nm| self.sess.lookup_back_face(nm, rec.is_token))
        {
            return (id, true, id);
        }
        // A token copy of a known card has the card's size: what the wire adds is a pump,
        // staged until end of turn after the base, not baked into the stub.
        let base = self.token_copy_base(rec);
        let pt_delta = match (base, rec.power, rec.toughness) {
            (Some((bp, bt)), Some(p), Some(t)) => (p.saturating_sub(bp), t.saturating_sub(bt)),
            _ => pt_delta,
        };
        let slot_id = self.bind_stub(None, rec, pt_delta);
        if base.is_some() {
            self.known_base.insert(slot_id);
        }
        (slot_id, false, slot_id)
    }
    /// The printed size of a token copy of a card the program knows: an embalmed token keeps
    /// the card's size, an eternalized one is 4/4. Other unlinked tokens have no base on the
    /// wire, so their observed size stays their stub's base.
    fn token_copy_base(&self, rec: &ObjRec) -> Option<(i32, i32)> {
        let nm = rec.card_name.as_deref()?.strip_suffix(" Token")?;
        let (card, eternal) = match nm.strip_suffix(" Eternalized") {
            Some(c) => (c, true),
            None => (nm.strip_suffix(" Embalmed")?, false),
        };
        let id = self
            .sess
            .lookup_card(card, false)
            .filter(|&id| id < self.prog.stub_base())?;
        let f = self.prog.face(id, 0);
        Some(if eternal {
            (4, 4)
        } else {
            (f.power.into(), f.toughness.into())
        })
    }
    fn stage_player(&mut self, obs: &Observation, p: &Player) {
        let s = seat_idx(&p.seat);
        let st = &mut self.buf.0.regions().seats[s];
        (st.life, st.lands_played) = (p.life, p.lands_played.min(255) as u8);
        self.stage_seat_meta(s as u8, p);
        for (k, &v) in &p.mana_pool {
            if v > 0
                && let Some(ty) = mana_type(k)
            {
                let c = mana::word(mana::key(0, ty, mana::GENERIC), v.min(255) as u8);
                let _ = self.emit(
                    Event::new(EventKind::AddMana, 0)
                        .with_seat(s as u8)
                        .with_c(c),
                );
            }
        }
        let zs = [
            (&p.hand, zone::hand(s), "hand"),
            (&p.graveyard, zone::graveyard(s), "graveyard"),
            (&p.exile, zone::exile(n4::N), "exile"),
        ];
        for (recs, z, zname) in zs {
            for rec in recs {
                self.stage_zone_rec(obs, s, z, zname, rec);
            }
        }
        for perm in &p.battlefield {
            self.stage_perm(s, perm);
        }
    }
    fn stage_zone_rec(&mut self, obs: &Observation, s: usize, z: u8, zname: &str, rec: &ObjRec) {
        let ow = seat_idx_or(&rec.owner_seat, s);
        let zn = if z == zone::hand(s) {
            zone::hand(ow)
        } else {
            z
        };
        let known_nm = rec
            .card_name
            .as_deref()
            .filter(|n| !n.is_empty())
            .or_else(|| {
                (!rec.object_id.is_empty()).then_some(())?;
                obs.known
                    .iter()
                    .find(|k| k.zone == zname && k.object_id.as_deref() == Some(&rec.object_id))
                    .map(|k| k.card_name.as_str())
                    .filter(|n| !n.is_empty())
            });
        let is_exile_down = z == zone::exile(n4::N) && rec.face_down;
        let is_hidden = known_nm.is_none() && (z == zone::hand(s) || is_exile_down);
        let (card, deck_card) = if is_hidden {
            (self.sess.unknown_card, self.sess.unknown_card)
        } else if known_nm != rec.card_name.as_deref() {
            let mut tmp = rec.clone();
            tmp.card_name = known_nm.map(str::to_owned);
            let (c, _, dc) = self.resolve_with_delta(&tmp, (0, 0));
            (c, dc)
        } else {
            let (c, _, dc) = self.resolve_with_delta(rec, (0, 0));
            (c, dc)
        };
        let Ok(obj) = self.create_made(ow as u8, zn, card, rec.is_token, rec.copy) else {
            return;
        };
        if is_exile_down {
            let sl = &mut self.buf.0.regions().slots[usize::from(obj.slot)];
            sl.status |= status::FACE_DOWN;
            sl.known = if known_nm.is_some() {
                1u8 << self.viewer
            } else if ow != usize::from(self.viewer) {
                1u8 << (ow as u8)
            } else {
                0
            };
        } else if z == zone::hand(s) && known_nm.is_some() {
            self.mark_known_to_viewer(obj);
        }
        self.bind(&rec.object_id, obj);
        if is_hidden {
            if ow < 2 {
                self.hidden_slots[ow].push(obj.slot);
            }
        } else if !rec.is_token && !rec.copy {
            *self.vis[ow].entry(deck_card).or_default() += 1;
        }
    }
    fn stage_seat_meta(&mut self, seat: u8, p: &Player) {
        let mut emit_s = |k: EventKind, c: u32| {
            let _ = self.emit(Event::new(k, 0).with_seat(seat).with_c(c));
        };
        for (id, n) in [
            (counter::POISON, p.poison),
            (counter::ENERGY, p.energy),
            (counter::RAD, p.rad),
        ] {
            if n > 0 {
                emit_s(EventKind::AddCounters, u32::from(id) | (n.min(0xffff) << 8));
            }
        }
        if p.experience > 0 {
            emit_s(
                EventKind::Designate,
                u32::from(designation::EXPERIENCE) | (p.experience.min(0xffff) << 8),
            );
        }
        for d in &p.designations {
            if let Some(id) = designation_id(d) {
                emit_s(EventKind::Designate, u32::from(id));
            }
        }
        if let Some(sp) = p.speed.filter(|&v| v > 0) {
            emit_s(
                EventKind::Designate,
                u32::from(designation::SPEED) | (sp.min(255) << 8),
            );
        }
    }
    fn stage_perm(&mut self, s: usize, perm: &PermanentRec) {
        let (ow, ctl) = (
            seat_idx_or(&perm.obj.owner_seat, s),
            seat_idx_or(&perm.obj.controller_seat, s) as u8,
        );
        let viewer_knows = perm.obj.card_name.as_deref().is_some_and(|n| !n.is_empty());
        let is_hidden_down = perm.obj.face_down && !viewer_knows;
        let pt_delta = counters_pt_delta(&perm.counters);
        let (card, back_face, deck_card) = if is_hidden_down {
            (self.sess.unknown_card, false, self.sess.unknown_card)
        } else {
            self.resolve_with_delta(&perm.obj, pt_delta)
        };
        let Ok(obj) = self.create_made(
            ow as u8,
            zone::battlefield(n4::N),
            card,
            perm.obj.is_token,
            perm.obj.copy,
        ) else {
            return self.lossy.push("slot_full".into());
        };
        self.bind(&perm.obj.object_id, obj);
        if is_hidden_down {
            if ow < 2 {
                self.hidden_slots[ow].push(obj.slot);
            }
        } else if !perm.obj.is_token && !perm.obj.copy {
            *self.vis[ow].entry(deck_card).or_default() += 1;
        }
        self.set_perm_status(obj, perm, (card, ow as u8, ctl), back_face);
        if perm.tapped {
            let _ = self.emit(Event::tap(0, obj.to_u32()));
        }
        for (ck, &cnt) in &perm.counters {
            if cnt > 0
                && let Some(cid) = counter_id(ck)
            {
                let c = u32::from(cid) | (cnt.min(0xffff) << 8);
                let _ = self.emit(
                    Event::new(EventKind::AddCounters, 0)
                        .with_a(obj.to_u32())
                        .with_c(c),
                );
            }
        }
        if let Some(h) = &perm.attached_to {
            self.attaches.push((obj, h.clone()));
        }
        if perm.attacking {
            self.attackers.push((obj, ctl));
        }
        if !perm.blocked_attackers.is_empty() {
            self.blockers.push((obj, perm.blocked_attackers.clone()));
        }
        self.stage_chosen(obj, &perm.chosen);
    }
    fn set_perm_status(
        &mut self,
        obj: ObjRef,
        perm: &PermanentRec,
        (card, ow, ctl): (u16, u8, u8),
        back_face: bool,
    ) {
        let has = |k: &str| perm.statuses.iter().any(|x| x.eq_ignore_ascii_case(k));
        let (tr, fl) = (back_face || has("transformed"), has("flipped"));
        let down = perm
            .obj
            .face_down
            .then(|| self.prog.face_down_profile(card));
        let lay = self.prog.layout(card);
        let sl = &mut self.buf.0.regions().slots[usize::from(obj.slot)];
        if ctl != ow {
            sl.set_controller(ctl);
        }
        if perm.summoning_sick {
            sl.status |= status::SICK;
        }
        if perm.phased_out {
            sl.status |= status::PHASED_OUT;
        }
        if let Some(p) = down {
            sl.status |= status::FACE_DOWN;
            sl.down = p;
            let viewer_knows = perm.obj.card_name.as_deref().is_some_and(|n| !n.is_empty());
            sl.known = (1u8 << ctl) | if viewer_knows { 1u8 << self.viewer } else { 0 };
        }
        if let Some(lv) = perm.class_level.filter(|&l| l >= 1) {
            sl.ctl_base = with_class_level(sl.ctl_base, lv.min(4) as u8);
        }
        if has("solved") {
            sl.ctl_base = with_solved(sl.ctl_base, true);
        }
        if tr {
            sl.status |= status::TRANSFORMED;
            if lay == layout::TRANSFORMING {
                sl.face = 1;
            }
        }
        if fl {
            sl.status |= status::FLIPPED;
            if lay == layout::FLIP {
                sl.face = 1;
            }
        }
        if perm.damage > 0 {
            sl.damage = perm.damage.min(u32::from(u16::MAX)) as u16;
        }
    }
    fn stage_chosen(&mut self, obj: ObjRef, chosen: &[ChosenRec]) {
        for ch in chosen {
            let entry = match ch.kind.to_ascii_lowercase().as_str() {
                "color" | "colour" => color_idx(&ch.value).map(|c| (CHOSEN_COLOUR_LINK, c as u16)),
                "creature_type" | "subtype" => (1..self.prog.subtype_id_end())
                    .find(|&id| {
                        self.prog
                            .subtype_name(id)
                            .is_some_and(|n| n.eq_ignore_ascii_case(&ch.value))
                    })
                    .map(|id| (CHOSEN_TYPE_LINK, id)),
                _ => None,
            };
            if let Some((link, val)) = entry {
                let b = u32::from(link) | (u32::from(val) << 16);
                let _ = self.emit(
                    Event::new(EventKind::LinkSet, 0)
                        .with_a(obj.to_u32())
                        .with_b(b),
                );
            }
        }
    }
    fn stage_exile_permits(&mut self, cands: &[Candidate], seat: u8, turn: u32) {
        let exile = zone::exile(n4::N);
        for c in cands {
            if !matches!(c.semantic.kind.as_str(), "cast_spell" | "play_land") {
                continue;
            }
            let Some(&obj) = c
                .semantic
                .source_id
                .as_deref()
                .and_then(|id| self.v2_to_obj.get(id))
            else {
                continue;
            };
            if self.buf.0.slots[usize::from(obj.slot)].zone != exile {
                continue;
            }
            let is_plot = c
                .semantic
                .raw_semantic
                .get("method")
                .and_then(Value::str)
                .is_some_and(|m| m.eq_ignore_ascii_case("plot"));
            let (link, val) = if is_plot {
                let prior = (turn.wrapping_sub(1) & 0x1FFF) as u16;
                (mark_link::PLOTTED, u16::from(seat & 7) | (prior << 3))
            } else {
                let t = (turn & 0x3FF) as u16;
                (mark_link::EXILE_PERMIT, u16::from(seat & 7) | (t << 5))
            };
            let b = u32::from(link) | (u32::from(val) << 16);
            let _ = self.emit(
                Event::new(EventKind::LinkSet, 0)
                    .with_a(obj.to_u32())
                    .with_b(b),
            );
        }
    }
    fn stage_combat(&mut self) {
        for (obj, ctl) in core::mem::take(&mut self.attackers) {
            let ev = Event::new(EventKind::DeclareAttacker, 0)
                .with_seat(ctl)
                .with_a(obj.to_u32());
            let _ = self.emit(ev.with_b(u32::from(1 - (ctl & 1))));
        }
        for (blk, atts) in core::mem::take(&mut self.blockers) {
            for att_v2 in atts {
                if let Some(&att) = self.v2_to_obj.get(&att_v2) {
                    let ev = Event::new(EventKind::DeclareBlocker, 0)
                        .with_a(blk.to_u32())
                        .with_b(att.to_u32());
                    let _ = self.emit(ev);
                }
            }
        }
    }
    fn stage_stack_and_links(&mut self, obs: &Observation) {
        for (obj, host_v2) in core::mem::take(&mut self.attaches) {
            if let Some(&h) = self.v2_to_obj.get(&host_v2) {
                let _ = self.emit(
                    Event::new(EventKind::Attach, 0)
                        .with_a(obj.to_u32())
                        .with_b(h.to_u32()),
                );
            }
        }
        // SpellBench v2 lists `obs.stack` top-first (`obs.stack[0]` is the top
        // of the stack), and `create` appends with `Pos::Bottom` so index 0 of
        // `zone::stack` remains the top of the stack (CR 405.2).
        let mut staged = Vec::with_capacity(obs.stack.len());
        for (i, st) in obs.stack.iter().enumerate() {
            if let Some(obj) = self.stage_stack_item(st) {
                staged.push((obj, i));
            }
        }
        for (obj, i) in staged {
            let tgts = &obs.stack[i].targets;
            let count = tgts.len().min(stack_word::MAX_TARGETS);
            for (k, wt) in tgts.iter().take(count).enumerate() {
                let w = match wt {
                    WireTarget::Player(s) => seat_idx(s) as u32,
                    WireTarget::Object(id) => self
                        .v2_to_obj
                        .get(id)
                        .copied()
                        .map_or(stack_word::UNCHOSEN, ObjRef::to_u32),
                    WireTarget::Missing => stack_word::UNCHOSEN,
                };
                self.stack_word(obj, w, stack_word::TARGETS, k as u8, count as u8);
            }
        }
    }
    fn resolve_stack_source(&self, st: &StackRec) -> (Option<ObjRef>, u16, bool) {
        let perm_obj = st
            .source_id
            .as_deref()
            .and_then(|id| self.v2_to_obj.get(id).copied());
        let (card, back) = st
            .card_name
            .as_deref()
            .and_then(|nm| {
                self.sess
                    .lookup_card(nm, false)
                    .map(|id| (id, false))
                    .or_else(|| self.sess.lookup_back_face(nm, false).map(|id| (id, true)))
            })
            .unwrap_or_else(|| {
                let fb = perm_obj.map_or(self.sess.unknown_card, |o| {
                    self.buf.0.slots[usize::from(o.slot)].card
                });
                (fb, false)
            });
        (perm_obj, card, back)
    }
    fn stage_stack_item(&mut self, st: &StackRec) -> Option<ObjRef> {
        let ctl = seat_idx(&st.controller_seat) as u8;
        let ow = seat_idx_or(&st.owner_seat, usize::from(ctl)) as u8;
        let (perm_obj, source_card, back) = self.resolve_stack_source(st);
        let is_act = matches!(st.stack_kind.as_str(), "activated_ability" | "activated");
        let is_trig = matches!(st.stack_kind.as_str(), "triggered_ability" | "trigger");
        let is_ability =
            is_act || is_trig || (!st.stack_kind.is_empty() && st.stack_kind != "spell");
        let slot_card = if is_ability { 0 } else { source_card };
        let obj = self
            .create_made(ow, zone::stack(n4::N), slot_card, false, st.copy)
            .ok()?;
        self.bind(&st.object_id, obj);
        let (face, spell_cast_as) = if is_ability {
            let src_face = perm_obj.map_or(u8::from(back), |o| {
                self.buf.0.slots[usize::from(o.slot)].face
            });
            (src_face, cast_as::NORMAL)
        } else {
            resolve_stack_spell_face(&self.prog, source_card, back, st)
        };
        let rt = if is_ability {
            stack_ability_routine(&self.prog, source_card, face, st, is_act)
        } else {
            self.prog.spell(source_card, face).map_or(0, |x| x.routine)
        };
        self.write_stack_slot(
            obj,
            (ctl, source_card, face, spell_cast_as, rt),
            (perm_obj, is_ability, is_act),
            st,
        );
        if !is_trig && let Some(x) = st.x_value.filter(|&v| v > 0) {
            self.stack_word(obj, x.min(u32::from(u16::MAX)), stack_word::X, 0, 1);
        }
        self.stage_stack_choices(obj, (source_card, face, rt, is_act, is_trig), st);
        if !is_ability && !st.copy {
            *self.vis[usize::from(ow)].entry(source_card).or_default() += 1;
        }
        Some(obj)
    }
    fn write_stack_slot(
        &mut self,
        obj: ObjRef,
        (ctl, source_card, face, spell_cast_as, rt): (u8, u16, u8, u8, u16),
        (perm_obj, is_ability, is_act): (Option<ObjRef>, bool, bool),
        st: &StackRec,
    ) {
        let down = (!is_ability && st.face_down).then(|| self.prog.face_down_profile(source_card));
        let sl = &mut self.buf.0.regions().slots[usize::from(obj.slot)];
        sl.set_controller(ctl);
        if !is_ability {
            (sl.face, sl.cast_as) = (face, spell_cast_as);
        }
        if let Some(p) = down {
            sl.status |= status::FACE_DOWN;
            sl.down = p;
            let viewer_knows = st.card_name.as_deref().is_some_and(|n| !n.is_empty());
            sl.known = (1u8 << ctl) | if viewer_knows { 1u8 << self.viewer } else { 0 };
        }
        if is_ability {
            sl.stack_source = perm_obj.map_or(SOURCELESS, ObjRef::to_u32);
            sl.cast_flags = if is_act {
                sl.cast_flags | push_ability::ACTIVATED
            } else {
                (sl.cast_flags & !push_ability::ACTIVATED)
                    | if rt != 0 { push_ability::PROGRAM } else { 0 }
            };
        }
        if rt != 0 {
            sl.stack_ability = rt;
        }
    }
    fn stage_stack_choices(
        &mut self,
        obj: ObjRef,
        (card, face, rt, is_act, is_trig): (u16, u8, u16, bool, bool),
        st: &StackRec,
    ) {
        let is_modal = if is_act {
            self.prog
                .ability_by_routine(rt)
                .is_some_and(|a| a.effect.modes > 0)
        } else if is_trig {
            self.prog
                .trigger_by_routine(rt)
                .is_some_and(|t| t.effect.modes > 0)
        } else {
            self.prog.spell(card, face).is_some_and(|sp| sp.modes > 0)
        };
        let explicit = st.modes.len() > 1 || st.modes.iter().any(|&m| m > 0);
        if (st.modes.is_empty() || !(is_modal || explicit)) && st.divided.is_empty() {
            return;
        }
        let mask = st
            .modes
            .iter()
            .filter(|&&m| m < 32)
            .fold(0u32, |a, &m| a | (1u32 << m));
        let n = stack_word::run_words(st.divided.len()).min(stack_word::MAX_RUN) as u8;
        self.stack_word(obj, mask, stack_word::CHOICES, 0, n);
        for (pi, ch) in st.divided.chunks(2).enumerate() {
            let wi = 1 + pi;
            if wi >= usize::from(n) {
                break;
            }
            let (lo, hi) = (
                ch[0].min(u32::from(u16::MAX)),
                ch.get(1).copied().unwrap_or(0).min(u32::from(u16::MAX)),
            );
            self.stack_word(obj, lo | (hi << 16), stack_word::CHOICES, wi as u8, n);
        }
    }
    fn redeal_hidden(&mut self, obs: &Observation, seed: u64) {
        let viewer = usize::from(self.viewer);
        for p in &obs.players {
            let s = seat_idx(&p.seat);
            let plan = if self.sess.belief_redeal {
                plan_seat_redeal(
                    self.sess,
                    obs,
                    p,
                    &self.vis[s],
                    (s, viewer, seed),
                    &mut self.belief_stats,
                )
            } else {
                plan_legacy_redeal(self.sess, obs, p, &self.vis[s], (s, viewer, seed))
            };
            self.materialize_zone(s as u8, zone::hand(s), plan.hand);
            self.materialize_zone(s as u8, zone::library(s), plan.library);
            if s < 2 && !self.hidden_slots[s].is_empty() {
                let mut spare = plan.spare_pool.into_iter();
                let slots = core::mem::take(&mut self.hidden_slots[s]);
                let r = self.buf.0.regions();
                for si in slots {
                    if let Some(sl) = r.slots.get_mut(usize::from(si)) {
                        sl.card = spare.next().unwrap_or(self.sess.unknown_card);
                    }
                }
            }
        }
    }
    fn materialize_zone(&mut self, s: u8, z: u8, cards: Vec<PlannedCard<'_>>) {
        for pc in cards {
            if let Ok(obj) = self.create(s, z, pc.card) {
                if pc.known_to_viewer {
                    self.mark_known_to_viewer(obj);
                }
                if let Some(id) = pc.object_id {
                    self.bind(id, obj);
                }
            }
        }
    }
    /// Stages what the observation states over the staged base ([`super::observed`]): a
    /// stubbed card's size difference goes into a stub base of its own (keeping its oracle key),
    /// a known card's into an until-end-of-turn effect.
    fn stage_observed(&mut self, obs: &Observation) {
        let (g, d, x) = &mut *self.buf;
        let folded = fold_stub_sizes(
            (g, d, x),
            &mut self.prog,
            obs,
            &self.v2_to_obj,
            &self.known_base,
        );
        for (from, to) in folded {
            self.dyn_stubs = true;
            let key = self.extra_keys.get(&from).copied().or_else(|| {
                let i = usize::from(from).checked_sub(1)?;
                self.sess.oracle_keys.get(i).copied().filter(|&k| k > 0)
            });
            if let Some(k) = key {
                self.extra_keys.insert(to, k);
            }
        }
        let (g, d, x) = &mut *self.buf;
        let seen = stage_observed((g, d, x), &self.prog, obs, &self.v2_to_obj);
        self.lossy.extend(seen.lossy);
        self.observed_unstaged += seen.unstaged;
    }
    fn build_facts(&self) -> Arc<CardFacts> {
        if !self.dyn_stubs {
            return Arc::clone(&self.sess.facts);
        }
        let mut keys = self.sess.oracle_keys.clone();
        if !keys.is_empty() || !self.extra_keys.is_empty() {
            keys.resize(usize::from(self.prog.total_cards()), 0);
            for (&cid, &k) in &self.extra_keys {
                if let Some(slot) = usize::from(cid)
                    .checked_sub(1)
                    .and_then(|i| keys.get_mut(i))
                {
                    *slot = k;
                }
            }
        }
        Arc::new(build_facts_with_cardlib(
            &self.prog,
            &keys,
            self.sess.cardlib.as_ref(),
        ))
    }
}

pub fn stage_observation(
    sess: &ShadowSession,
    req: &Choose,
    seed: u64,
) -> Result<StagedState, String> {
    stage_inner(sess, req, seed, true)
}
/// Stages the board, stack, links, and hidden-zone redeal without running
/// `enter_and_step` (infallible snapshot for choice/mulligan deciders).
pub fn stage_board(sess: &ShadowSession, req: &Choose, seed: u64) -> StagedState {
    stage_inner(sess, req, seed, false).expect("board stage without step is infallible")
}
fn stage_inner(
    sess: &ShadowSession,
    req: &Choose,
    seed: u64,
    step: bool,
) -> Result<StagedState, String> {
    let obs = &req.decision.observation;
    let viewer = seat_idx(&obs.viewer) as u8;
    let mut st = Stager::new(sess, viewer, seed);
    for p in &obs.players {
        st.stage_player(obs, p);
    }
    st.stage_stack_and_links(obs);
    st.redeal_hidden(obs, seed);
    st.buf.0.recount_damaged();

    let kind = req
        .decision
        .candidates
        .first()
        .map_or("", |c| c.semantic.kind.as_str());
    let active = seat_idx(&obs.active_seat) as u8;
    let prio = obs
        .priority_seat
        .as_deref()
        .map_or_else(|| seat_idx(&req.decision.acting_seat), seat_idx) as u8;
    let step_id = match kind {
        "declare_attack" => step::id::ATTACKERS,
        "declare_block" => step::id::BLOCKERS,
        _ => step_id_of(&obs.phase_step),
    };
    let turn_no = obs.turn.max(1);
    {
        let r = st.buf.0.regions();
        (r.turn_plan.turn_no, r.turn_plan.active, r.turn_plan.cursor) = (turn_no, active, step_id);
        (
            r.header.seat_fields[1],
            r.header.seat_fields[2],
            r.header.seat_fields[3],
        ) = (active, active, prio);
        if step_id >= step::id::BEGIN_COMBAT {
            r.combat[combat_at::PHASE_IX] = 1;
        }
    }
    if kind != "declare_attack" && !st.attackers.is_empty() {
        st.stage_combat();
    }
    stage_turn_history(&mut st.buf.0, sess, &st.prog, req, active);
    st.stage_exile_permits(&req.decision.candidates, prio, turn_no);
    super::shields::restage((&mut st.buf.0, &mut st.buf.1), &st.prog, sess, turn_no);
    st.buf.1.regions().bump(facet::ALL);
    st.stage_observed(obs);

    let (decision, codes) = if step {
        enter_and_step(&mut st.buf, &st.prog, obs, kind, step_id, active, prio)?
    } else {
        (empty_decision(sess.own_seat), Vec::new())
    };
    let _ = gx_view::chars::pull(&st.buf.0, &mut st.buf.1, &st.prog, &mut st.buf.2);
    let facts = st.build_facts();
    Ok(StagedState {
        buf: st.buf,
        prog: st.prog,
        facts,
        decision,
        codes,
        v2_to_obj: st.v2_to_obj,
        obj_to_v2: st.obj_to_v2,
        lossy_reasons: st.lossy,
        observed_unstaged: st.observed_unstaged,
        belief_stats: st.belief_stats,
        seat: sess.own_seat,
        ordinal: req.decision.seat_step as u32,
        seed,
    })
}

fn empty_decision(seat: u8) -> Decision {
    Decision {
        tag: 0,
        frame: 0,
        seat,
        answerer: seat,
        kind: gx_core::control::DecisionKind::Priority,
        topic: gx_core::control::Topic::Plain,
        count: 0,
    }
}

fn stage_turn_history(
    g: &mut n4::Store,
    sess: &ShadowSession,
    prog: &ShadowProgram,
    req: &Choose,
    active: u8,
) {
    let obs = &req.decision.observation;
    let mut t = sess.belief.turn_tallies_for(obs.turn, usize::from(active));
    if sess.belief.last_seat_step() != Some(req.decision.seat_step)
        && !req.decision.public_history.is_empty()
    {
        fold_turn_history_events(
            &mut t,
            &req.decision.public_history,
            &|nm| sess.lookup_card(nm, true),
            prog,
        );
    }
    for (s, row) in g.regions().history.iter_mut().enumerate().take(2) {
        (row[tally::LIFE_GAINED], row[tally::LIFE_LOST]) = (t.life_gained[s], t.life_lost[s]);
        (row[tally::DRAWS], row[tally::CASTS]) = (t.draws[s], t.casts[s]);
        (
            row[tally::CREATURES_DIED],
            row[tally::DAMAGE_TAKEN],
            row[tally::NONLAND_ENTERED],
        ) = (t.creatures_died[s], t.damage_taken[s], t.nonland_entered[s]);
    }
}

fn enter_and_step(
    buf: &mut (n4::Store, n4::Derived, Scratch),
    prog: &ShadowProgram,
    obs: &Observation,
    kind: &str,
    step_id: u8,
    active: u8,
    prio: u8,
) -> Result<(Decision, Vec<u32>), String> {
    let ((g, d, x), mut src, mut log) = ((&mut buf.0, &mut buf.1, &mut buf.2), StoreRng, ());
    let mut env = Env::new(&mut src, prog, x);
    {
        let mut cx = Ctx::<NoJournal, (), _, _>::new(g, d, &mut log, &mut env);
        if kind == "declare_attack" || kind == "declare_block" {
            push_combat_frames(&mut cx, step_id, active, kind == "declare_block")
                .map_err(|e| format!("combat_frames:{e:?}"))?;
        } else {
            turn::enter(&mut cx, step_id).map_err(|e| format!("turn_enter:{e:?}"))?;
            if step_id == step::id::CLEANUP
                && let Some(top) = cx.top().filter(|t| t.kind == FrameKind::Step)
            {
                let fl = cx.read(top.at as usize + offset_of!(FrameStep, flags), 1) as u8;
                let _ = cx.set(
                    top.at as usize + offset_of!(FrameStep, flags),
                    1,
                    u64::from(fl | step::flag::REPEAT),
                );
                let _ = cx.set_pc(top.at, step::pc::END);
                priority::push(&mut cx, prio).map_err(|e| format!("cleanup_prio:{e:?}"))?;
            }
            if let Some(top) = cx.top().filter(|t| t.kind == FrameKind::Priority) {
                let _ = cx.set(
                    top.at as usize + offset_of!(FramePriority, passes),
                    1,
                    obs.passed_seats.len().min(1) as u64,
                );
                let _ = cx.set(
                    top.at as usize + offset_of!(FramePriority, flags),
                    1,
                    u64::from(priority::flag::LOOP_DONE),
                );
            }
        }
    }
    let Outcome::Decision(dec) = control::step::<NoJournal, (), _, _>(g, d, &mut log, &mut env)
        .map_err(|e| format!("step:{e:?}"))?
    else {
        return Err("no_decision".into());
    };
    Ok((dec, collect_codes(g, d, x, prog, dec)))
}

fn push_combat_frames(
    cx: &mut Ctx<'_, '_, NoJournal, (), n4::Store, StoreRng>,
    step_id: u8,
    active: u8,
    is_block: bool,
) -> Result<(), control::StepError> {
    let h = FrameHeader::SIZE;
    let mut gm = [0u8; FrameGame::SIZE - FrameHeader::SIZE];
    gm[offset_of!(FrameGame, start) - h] = active;
    cx.push(FrameKind::Game, game::pc::PLAYING, &gm)?;
    let (mut tn, turn_no) = (
        [0u8; FrameTurn::SIZE - FrameHeader::SIZE],
        cx.g.regions().turn_plan.turn_no,
    );
    let toff = offset_of!(FrameTurn, turn_no) - h;
    tn[toff..toff + 4].copy_from_slice(&turn_no.to_le_bytes());
    (
        tn[offset_of!(FrameTurn, active) - h],
        tn[offset_of!(FrameTurn, flags) - h],
    ) = (active, turn::flag::BEGUN);
    cx.push(
        FrameKind::Turn,
        (u16::from(step_id) + 1) | (u16::from(step_id) << 8),
        &tn,
    )?;
    let st = step::push(cx, step_id, turn::LAST_NONE)?;
    step::mark_actions_done(cx, st)?;
    cx.set_pc(st, step::pc::PRIORITY)?;
    if is_block {
        combat::block::push(cx)
    } else {
        combat::attack::push(cx, active).map(|_| ())
    }
}

fn collect_codes(
    g: &mut n4::Store,
    d: &mut n4::Derived,
    x: &mut Scratch,
    prog: &ShadowProgram,
    dec: Decision,
) -> Vec<u32> {
    if let Some(cs) = legal::posed(&*x, &*g, &dec) {
        return cs.to_vec();
    }
    let mut cs = vec![0u32; usize::from(dec.count)];
    let n = {
        let (mut src, mut log, mut sink) = (StoreRng, (), Sink::all(&mut cs));
        let mut env = Env::new(&mut src, prog, x);
        let mut cx = Ctx::<NoJournal, (), _, _>::new(g, d, &mut log, &mut env);
        if let Some(f) = cx.frame(dec.frame) {
            legal::enumerate(&mut cx, f, dec.kind, &mut sink);
        }
        sink.count() as usize
    };
    cs.truncate(n);
    cs
}

fn resolve_stack_spell_face(
    prog: &ShadowProgram,
    card: u16,
    back: bool,
    st: &StackRec,
) -> (u8, u8) {
    if st.face_down {
        return (0, cast_as::FACE_DOWN);
    }
    let has_slash = st.card_name.as_deref().is_some_and(|n| n.contains(" // "));
    match prog.layout(card) {
        layout::SPLIT | layout::ROOM => resolve_split_stack_face(prog, card, back, has_slash, st),
        layout::ADVENTURE | layout::OMEN
            if back || (has_slash && face_matches_stack(prog, card, 1, 0, st)) =>
        {
            (1, cast_as::INSET)
        }
        layout::PROTOTYPE if back || face_matches_stack(prog, card, 1, 0, st) => {
            (1, cast_as::PROTOTYPE)
        }
        layout::MODAL | layout::BESTOW
            if back || (has_slash && face_matches_stack(prog, card, 1, 0, st)) =>
        {
            (1, cast_as::NORMAL)
        }
        layout::TRANSFORMING if back => (1, cast_as::TRANSFORMED),
        _ => (0, cast_as::NORMAL),
    }
}

fn resolve_split_stack_face(
    prog: &ShadowProgram,
    card: u16,
    back: bool,
    has_slash: bool,
    st: &StackRec,
) -> (u8, u8) {
    if back {
        return (2, cast_as::HALF);
    }
    if !has_slash {
        return (1, cast_as::HALF);
    }
    if prog.split_flags(card) & split::FUSE != 0
        && (st.mana_value == 0 || u8::try_from(st.mana_value) == Ok(prog.face(card, 0).mana_value))
    {
        (0, cast_as::FUSED)
    } else if face_matches_stack(prog, card, 2, 1, st) {
        (2, cast_as::HALF)
    } else {
        (1, cast_as::HALF)
    }
}

fn face_matches_stack(prog: &ShadowProgram, card: u16, want: u8, alt: u8, st: &StackRec) -> bool {
    let (fw, fa) = (prog.face(card, want), prog.face(card, alt));
    if !st.types.is_empty() {
        let st_ty = parse_types(&st.types);
        if st_ty != 0 && (fw.types == st_ty) != (fa.types == st_ty) {
            return fw.types == st_ty;
        }
        let non_perm = card_ty::INSTANT | card_ty::SORCERY;
        if (st_ty & non_perm != 0) && ((fw.types & non_perm != 0) != (fa.types & non_perm != 0)) {
            return fw.types & non_perm != 0;
        }
    }
    st.mana_value > 0
        && fw.mana_value != fa.mana_value
        && u8::try_from(st.mana_value) == Ok(fw.mana_value)
}

pub(crate) fn parse_types(ts: &[String]) -> u16 {
    ts.iter()
        .filter_map(|t| TYPES.split(' ').position(|w| w.eq_ignore_ascii_case(t)))
        .fold(0u16, |m, i| m | (1u16 << i))
}

fn counters_pt_delta(counters: &BTreeMap<String, u32>) -> (i32, i32) {
    let (mut dp_sum, mut dt_sum) = (0i32, 0i32);
    for (ck, &cnt) in counters {
        if cnt > 0
            && let Some((dp, dt)) = parse_pt_pair(&ck.to_ascii_lowercase())
        {
            let c = cnt.min(0xffff) as i32;
            dp_sum = dp_sum.saturating_add(i32::from(dp) * c);
            dt_sum = dt_sum.saturating_add(i32::from(dt) * c);
        }
    }
    (dp_sum, dt_sum)
}

fn face_from_rec_with_delta(rec: &ObjRec, (dp, dt): (i32, i32)) -> Face {
    let types = parse_types(&rec.types);
    let supertypes = rec
        .supertypes
        .iter()
        .filter_map(|t| {
            SUPERTYPES
                .split(' ')
                .position(|w| w.eq_ignore_ascii_case(t))
        })
        .fold(0u8, |m, i| m | (1u8 << i));
    let keywords = rec
        .keywords
        .iter()
        .filter_map(|k| keyword_bit(k))
        .fold(0u64, |m, i| m | (1u64 << i));
    let colours = rec
        .colors
        .iter()
        .filter_map(|c| color_idx(c))
        .fold(0u8, |m, i| m | (1u8 << i));
    let cl = |v: Option<i32>, d: i32| {
        v.map_or(0, |x| x.saturating_sub(d))
            .clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16
    };
    Face {
        types,
        supertypes,
        colours,
        keywords,
        power: cl(rec.power, dp),
        toughness: cl(rec.toughness, dt),
        mana_value: rec.mana_value.min(255) as u8,
        ..Face::default()
    }
}

/// The keyword bits the wire's `keywords` list states (flying through protection, the
/// evergreen ones): a staged keyword past them (affinity, devoid) is not stated either way.
pub(crate) const WIRE_KWS: u64 = (1 << 19) - 1;

/// The keyword bits of the keyword counters the wire states on a permanent (a flying counter
/// grants flying, CR 122.1b), whether or not its keyword list repeats them.
pub(crate) fn counter_keywords(counters: &BTreeMap<String, u32>) -> u64 {
    let on = counters.iter().filter(|&(_, &n)| n > 0);
    on.filter_map(|(k, _)| wire_keyword_bit(k))
        .fold(0, |m, b| m | 1 << b)
}

/// A wire keyword's `chars` bit, folding the qualities the bits do not carry
/// (`protection_from_red` is protection, `ward_2` is ward, `islandwalk` is landwalk).
pub(crate) fn wire_keyword_bit(k: &str) -> Option<u32> {
    let n = k.to_ascii_lowercase().replace([' ', '-'], "_");
    keyword_bit(&n).or_else(|| {
        let base = if n.starts_with("hexproof_from") {
            "hexproof_from"
        } else if n.starts_with("protection") {
            "protection"
        } else if n.starts_with("ward") {
            "ward"
        } else if n.ends_with("walk") {
            "landwalk"
        } else {
            return None;
        };
        keyword_bit(base)
    })
}

/// The `chars` keyword bit of a wire keyword name (`first strike`, `first_strike`).
pub(crate) fn keyword_bit(k: &str) -> Option<u32> {
    let k = k.to_ascii_lowercase().replace([' ', '-'], "_");
    KWS.split(' ').position(|w| w == k).map(|i| i as u32)
}
pub(crate) fn seat_idx(s: &str) -> usize {
    usize::from(s == "p1")
}
fn seat_idx_or(s: &str, fb: usize) -> usize {
    match s {
        "p0" => 0,
        "p1" => 1,
        _ => fb,
    }
}
pub(crate) fn mana_type(k: &str) -> Option<u8> {
    (k.len() == 1)
        .then(|| {
            "WUBRGC"
                .find(k.to_ascii_uppercase().as_str())
                .map(|i| i as u8)
        })
        .flatten()
}
fn designation_id(d: &str) -> Option<u8> {
    match d.to_ascii_lowercase().replace([' ', '-'], "_").as_str() {
        "monarch" => Some(designation::MONARCH),
        "initiative" => Some(designation::INITIATIVE),
        "city_blessing" | "citys_blessing" | "city's_blessing" => Some(designation::CITYS_BLESSING),
        _ => None,
    }
}
const NAMED_CTRS: &str = "loyalty defense stun page shield finality hone lore level charge gold soul incubation fellowship divinity revival wish bait stash time";

pub(crate) fn counter_id(k: &str) -> Option<u8> {
    let norm = k.to_ascii_lowercase();
    if let Some(id) = pt_counter_id(&norm) {
        return Some(id);
    }
    let snake = norm.replace([' ', '-'], "_");
    NAMED_CTRS
        .split(' ')
        .position(|w| w == snake)
        .map(|i| ctr::LOYALTY + i as u8)
        .or_else(|| {
            KWS.split(' ')
                .position(|w| w == snake)
                .filter(|&i| i < 48)
                .map(|i| counter::KEYWORD_FROM + i as u8)
        })
}
fn pt_counter_id(s: &str) -> Option<u8> {
    let (dp, dt) = parse_pt_pair(s)?;
    match (dp, dt) {
        (1, 1) => Some(ctr::PLUS_ONE),
        (-1, -1) => Some(ctr::MINUS_ONE),
        _ => ctr::PT_COUNTERS
            .iter()
            .find(|&&(_, _, p, t)| (p, t) == (dp, dt))
            .map(|&(_, id, _, _)| id),
    }
}
fn parse_pt_pair(s: &str) -> Option<(i8, i8)> {
    if let Some((a, b)) = s.split_once('/') {
        return Some((a.parse().ok()?, b.parse().ok()?));
    }
    if let Some((a, b)) = s.split_once('_') {
        let w = |x: &str| {
            x.strip_prefix("plus")
                .and_then(|d| d.parse::<i8>().ok())
                .or_else(|| {
                    x.strip_prefix("minus")
                        .and_then(|d| d.parse::<i8>().ok())
                        .map(|n| -n)
                })
        };
        return Some((w(a)?, w(b)?));
    }
    let b = s.as_bytes();
    if b.len() == 4 && matches!(b[0], b'p' | b'm') && matches!(b[2], b'p' | b'm') {
        let sgn = |c: u8, d: u8| {
            (d as char)
                .to_digit(10)
                .map(|n| if c == b'm' { -(n as i8) } else { n as i8 })
        };
        return Some((sgn(b[0], b[1])?, sgn(b[2], b[3])?));
    }
    None
}
fn step_id_of(s: &str) -> u8 {
    match s.to_ascii_lowercase().as_str() {
        "untap" | "upkeep" => step::id::UPKEEP,
        "draw" => step::id::DRAW,
        "begin_combat" | "beginning_of_combat" => step::id::BEGIN_COMBAT,
        "declare_attackers" => step::id::ATTACKERS,
        "declare_blockers" => step::id::BLOCKERS,
        "combat_damage" | "first_strike_damage" => step::id::DAMAGE,
        "end_combat" | "end_of_combat" => step::id::END_COMBAT,
        "main_2" | "main2" | "postcombat_main" => step::id::MAIN2,
        "end" | "end_step" => step::id::END,
        "cleanup" => step::id::CLEANUP,
        _ => step::id::MAIN1,
    }
}
