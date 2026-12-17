//! Stateless per-`choose` observation stager and deterministic hidden-zone redeal.
//! Design: [28-rl-interface-spec.md](../../../../docs/hld/28-rl-interface-spec.md).

use core::mem::offset_of;
use std::collections::BTreeMap;
use std::sync::Arc;

use gx_core::control::{
    self, Ctx, Decision, Env, FrameKind, Outcome, StoreRng, combat, game, priority, step, turn,
};
use gx_core::legal::{self, Sink};
use gx_encode::facts::CardFacts;
use gx_prog::format::FormatId;
use gx_state::event::emit::{combat_at, emit};
use gx_state::event::verify::{self, Damaged};
use gx_state::event::{EmitDerived, EmitStore, Event, EventKind, counter, facet, mana};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d04_control_stack::{FrameGame, FrameHeader, FramePriority, FrameTurn};
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Program};
use gx_view::sba_cand::counter as ctr;

use crate::sbagent::msg::{Choose, ObjRec, Observation, PermanentRec, Player};
use crate::shadow::{ShadowProgram, ShadowSession, build_facts, splitmix64};

const TYPES: &str = "artifact battle conspiracy creature dungeon enchantment instant kindred land phenomenon plane planeswalker scheme sorcery vanguard";
const KWS: &str = "flying reach first_strike double_strike deathtouch lifelink trample vigilance haste menace defender indestructible hexproof shroud flash infect wither ward protection landwalk fear intimidate shadow horsemanship skulk flanking banding hexproof_from toxic split_second phasing decayed changeling devoid prowess exalted morph disguise kicker convoke affinity suspend cumulative_upkeep unearth madness foretell cascade flashback";

pub struct StagedState {
    pub buf: Box<(n4::Store, n4::Derived, Scratch)>,
    pub prog: ShadowProgram,
    pub facts: Arc<CardFacts>,
    pub decision: Decision,
    pub codes: Vec<u32>,
    pub v2_to_obj: BTreeMap<String, ObjRef>,
    pub obj_to_v2: BTreeMap<u16, String>,
    pub lossy_reasons: Vec<String>,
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
    buf: Box<(n4::Store, n4::Derived, Scratch)>,
    prog: ShadowProgram,
    dyn_stubs: bool,
    v2_to_obj: BTreeMap<String, ObjRef>,
    obj_to_v2: BTreeMap<u16, String>,
    lossy: Vec<String>,
    vis: [BTreeMap<u16, u32>; 2],
    attaches: Vec<(ObjRef, String)>,
    attackers: Vec<(ObjRef, u8)>,
}

impl<'a> Stager<'a> {
    fn new(sess: &'a ShadowSession, seed: u64) -> Self {
        let mut buf = Box::new((n4::Store::EMPTY, n4::Derived::ZERO, Scratch::ZERO));
        buf.0.set_rng(&Xoshiro256::from_seed(seed));
        let r = buf.0.regions();
        r.header.seat_fields[0] = 2;
        r.header.seat_fields[6] = FormatId::Pauper as u8;
        r.header.seat_fields[offset_of!(SeatHeader, flags)] |= verify::AUTOPAY;
        for s in 0..2 {
            (r.seats[s].life, r.seat_facts[s].start_life) = (20, 20);
        }
        Self {
            sess,
            buf,
            prog: (*sess.prog).clone(),
            dyn_stubs: false,
            v2_to_obj: BTreeMap::new(),
            obj_to_v2: BTreeMap::new(),
            lossy: Vec::new(),
            vis: [BTreeMap::new(), BTreeMap::new()],
            attaches: Vec::new(),
            attackers: Vec::new(),
        }
    }
    fn emit(&mut self, ev: Event) -> Result<ObjRef, String> {
        emit::<NoJournal, (), n4::Store>(&mut self.buf.0, &mut self.buf.1, &mut (), &ev, &[])
            .map_err(|e| format!("{e:?}"))
    }
    fn create(&mut self, ow: u8, to: u8, card: u16) -> Result<ObjRef, String> {
        let slot = {
            let r = self.buf.0.regions();
            (0..r.slots.len()).find(|&i| zone::bit(r.free, i))
        }
        .ok_or("no_free_slot")?;
        let ev = Event::zone_move(0, slot as u32, pack_dest(to, Pos::Bottom), Cause::Create);
        self.emit(ev.with_b(u32::from(card) | (u32::from(ow) << 24)))
    }
    fn bind(&mut self, id: &str, obj: ObjRef) {
        if !id.is_empty() {
            self.v2_to_obj.insert(id.to_owned(), obj);
            self.obj_to_v2.insert(obj.slot, id.to_owned());
        }
    }
    fn resolve(&mut self, rec: &ObjRec) -> u16 {
        let id = rec
            .card_name
            .as_deref()
            .and_then(|nm| self.sess.name_to_card.get(nm).copied());
        if let Some(id) = id {
            if id >= self.prog.stub_base() {
                self.prog.set_stub(id, face_from_rec(rec));
                self.dyn_stubs = true;
            }
            return id;
        }
        self.dyn_stubs = true;
        self.prog.push_stub(face_from_rec(rec))
    }
    fn stage_player(&mut self, p: &Player) {
        let s = seat_idx(&p.seat);
        let st = &mut self.buf.0.regions().seats[s];
        (st.life, st.lands_played) = (p.life, p.lands_played.min(255) as u8);
        if p.poison > 0 {
            let c = u32::from(counter::POISON) | (p.poison.min(0xffff) << 8);
            let _ = self.emit(
                Event::new(EventKind::AddCounters, 0)
                    .with_seat(s as u8)
                    .with_c(c),
            );
        }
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
            (&p.hand, zone::hand(s)),
            (&p.graveyard, zone::graveyard(s)),
            (&p.exile, zone::exile(n4::N)),
        ];
        for (recs, z) in zs {
            for rec in recs {
                let (ow, card) = (seat_idx_or(&rec.owner_seat, s), self.resolve(rec));
                let zn = if z == zone::hand(s) {
                    zone::hand(ow)
                } else {
                    z
                };
                if let Ok(obj) = self.create(ow as u8, zn, card) {
                    self.bind(&rec.object_id, obj);
                    *self.vis[ow].entry(card).or_default() += 1;
                }
            }
        }
        for perm in &p.battlefield {
            self.stage_perm(s, perm);
        }
    }
    fn stage_perm(&mut self, s: usize, perm: &PermanentRec) {
        let (ow, ctl) = (
            seat_idx_or(&perm.obj.owner_seat, s),
            seat_idx_or(&perm.obj.controller_seat, s) as u8,
        );
        let card = self.resolve(&perm.obj);
        let Ok(obj) = self.create(ow as u8, zone::battlefield(n4::N), card) else {
            return self.lossy.push("slot_full".into());
        };
        self.bind(&perm.obj.object_id, obj);
        *self.vis[ow].entry(card).or_default() += 1;
        {
            let sl = &mut self.buf.0.regions().slots[usize::from(obj.slot)];
            if ctl != ow as u8 {
                sl.set_controller(ctl);
            }
            if perm.summoning_sick {
                sl.status |= status::SICK;
            }
            if perm.damage > 0 {
                sl.damage = perm.damage.min(u32::from(u16::MAX)) as u16;
            }
        }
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
        for st in &obs.stack {
            let ctl = seat_idx(&st.controller_seat) as u8;
            let ow = seat_idx_or(&st.owner_seat, usize::from(ctl)) as u8;
            let card = st
                .card_name
                .as_deref()
                .and_then(|nm| self.sess.name_to_card.get(nm).copied())
                .unwrap_or(self.sess.unknown_card);
            if let Ok(obj) = self.create(ow, zone::stack(n4::N), card) {
                self.bind(&st.object_id, obj);
                let sp = self.prog.spell(card, 0).map(|x| x.routine);
                let sl = &mut self.buf.0.regions().slots[usize::from(obj.slot)];
                sl.set_controller(ctl);
                if let Some(rt) = sp {
                    sl.stack_ability = rt;
                }
                if st.stack_kind == "spell" {
                    *self.vis[usize::from(ow)].entry(card).or_default() += 1;
                }
            }
        }
    }
    fn redeal_hidden(&mut self, obs: &Observation, seed: u64) {
        let viewer = seat_idx(&obs.viewer);
        for p in &obs.players {
            let s = seat_idx(&p.seat);
            let deck = if s == usize::from(self.sess.own_seat) {
                &self.sess.own_deck_counts
            } else {
                &self.sess.opp_deck_counts
            };
            let mut rem: BTreeMap<u16, u32> = deck.iter().copied().collect();
            for (&c, &u) in &self.vis[s] {
                if let Some(v) = rem.get_mut(&c) {
                    *v = v.saturating_sub(u);
                }
            }
            let (mut kh, mut kl) = (Vec::new(), Vec::new());
            for k in obs.known.iter().filter(|k| seat_idx(&k.owner_seat) == s) {
                let cid = self
                    .sess
                    .name_to_card
                    .get(&k.card_name)
                    .copied()
                    .unwrap_or(self.sess.unknown_card);
                if let Some(v) = rem.get_mut(&cid) {
                    *v = v.saturating_sub(1);
                }
                if k.zone == "hand" {
                    kh.push((cid, k.object_id.as_deref()));
                } else if k.zone == "library" {
                    kl.push((cid, k.object_id.as_deref()));
                }
            }
            let mut pool: Vec<u16> = rem
                .into_iter()
                .flat_map(|(c, n)| core::iter::repeat_n(c, n as usize))
                .collect();
            let mut rng = seed ^ (s as u64).wrapping_mul(0x517c_c1b7_2722_0a95);
            for i in (1..pool.len()).rev() {
                rng = splitmix64(rng);
                pool.swap(i, (rng as usize) % (i + 1));
            }
            let mut it = pool.into_iter();
            if s != viewer && p.hand.is_empty() {
                self.deal_zone(s as u8, zone::hand(s), p.hand_count as usize, kh, &mut it);
            }
            self.deal_zone(
                s as u8,
                zone::library(s),
                p.library_count as usize,
                kl,
                &mut it,
            );
        }
    }
    fn deal_zone(
        &mut self,
        s: u8,
        z: u8,
        need: usize,
        known: Vec<(u16, Option<&str>)>,
        it: &mut impl Iterator<Item = u16>,
    ) {
        let fb = self.sess.unknown_card;
        let mut dealt = 0;
        for (cid, oid) in known.into_iter().take(need) {
            if let Ok(obj) = self.create(s, z, cid)
                && let Some(id) = oid
            {
                self.bind(id, obj);
            }
            dealt += 1;
        }
        for _ in dealt..need {
            let _ = self.create(s, z, it.next().unwrap_or(fb));
        }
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
    let mut st = Stager::new(sess, seed);
    for p in &obs.players {
        st.stage_player(p);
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
    {
        let r = st.buf.0.regions();
        (r.turn_plan.turn_no, r.turn_plan.active, r.turn_plan.cursor) =
            (obs.turn.max(1), active, step_id);
        (
            r.header.seat_fields[1],
            r.header.seat_fields[2],
            r.header.seat_fields[3],
        ) = (active, active, prio);
        if step_id >= step::id::BEGIN_COMBAT {
            r.combat[combat_at::PHASE_IX] = 1;
        }
    }
    if kind == "declare_block" {
        for (obj, ctl) in core::mem::take(&mut st.attackers) {
            let ev = Event::new(EventKind::DeclareAttacker, 0)
                .with_seat(ctl)
                .with_a(obj.to_u32());
            let _ = st.emit(ev.with_b(u32::from(1 - (ctl & 1))));
        }
    }
    st.buf.1.regions().bump(facet::ALL);

    let (decision, codes) = if step {
        enter_and_step(&mut st.buf, &st.prog, obs, kind, step_id, active)?
    } else {
        let d = Decision {
            tag: 0,
            frame: 0,
            seat: sess.own_seat,
            answerer: sess.own_seat,
            kind: gx_core::control::DecisionKind::Priority,
            topic: gx_core::control::Topic::Plain,
            count: 0,
        };
        (d, Vec::new())
    };
    let _ = gx_view::chars::pull(&st.buf.0, &mut st.buf.1, &st.prog, &mut st.buf.2);
    let facts = if st.dyn_stubs {
        Arc::new(build_facts(&st.prog, &sess.oracle_keys))
    } else {
        Arc::clone(&sess.facts)
    };
    Ok(StagedState {
        buf: st.buf,
        prog: st.prog,
        facts,
        decision,
        codes,
        v2_to_obj: st.v2_to_obj,
        obj_to_v2: st.obj_to_v2,
        lossy_reasons: st.lossy,
        seat: sess.own_seat,
        ordinal: req.decision.seat_step as u32,
        seed,
    })
}

fn enter_and_step(
    buf: &mut (n4::Store, n4::Derived, Scratch),
    prog: &ShadowProgram,
    obs: &Observation,
    kind: &str,
    step_id: u8,
    active: u8,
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

fn face_from_rec(rec: &ObjRec) -> Face {
    let types = rec
        .types
        .iter()
        .filter_map(|t| TYPES.split(' ').position(|w| w.eq_ignore_ascii_case(t)))
        .fold(0u16, |m, i| m | (1u16 << i));
    let kw = |k: &String| {
        KWS.split(' ')
            .position(|w| w == k.to_ascii_lowercase().replace([' ', '-'], "_"))
    };
    let keywords = rec
        .keywords
        .iter()
        .filter_map(kw)
        .fold(0u64, |m, i| m | (1u64 << i));
    let cl = |v: Option<i32>| {
        v.unwrap_or(0)
            .clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16
    };
    Face {
        types,
        keywords,
        power: cl(rec.power),
        toughness: cl(rec.toughness),
        mana_value: rec.mana_value.min(255) as u8,
        ..Face::default()
    }
}

fn seat_idx(s: &str) -> usize {
    usize::from(s == "p1")
}
fn seat_idx_or(s: &str, fb: usize) -> usize {
    match s {
        "p0" => 0,
        "p1" => 1,
        _ => fb,
    }
}
fn mana_type(k: &str) -> Option<u8> {
    (k.len() == 1)
        .then(|| {
            "WUBRGC"
                .find(k.to_ascii_uppercase().as_str())
                .map(|i| i as u8)
        })
        .flatten()
}
fn counter_id(k: &str) -> Option<u8> {
    match k.to_ascii_lowercase().as_str() {
        "+1/+1" | "p1p1" => Some(ctr::PLUS_ONE),
        "-1/-1" | "m1m1" => Some(ctr::MINUS_ONE),
        "loyalty" => Some(ctr::LOYALTY),
        "defense" => Some(ctr::DEFENSE),
        "stun" => Some(ctr::STUN),
        "shield" => Some(ctr::SHIELD),
        "finality" => Some(ctr::FINALITY),
        "lore" => Some(ctr::LORE),
        "level" => Some(ctr::LEVEL),
        "charge" => Some(ctr::CHARGE),
        "time" => Some(ctr::TIME),
        _ => None,
    }
}
fn step_id_of(s: &str) -> u8 {
    match s.to_ascii_lowercase().as_str() {
        "untap" | "upkeep" => step::id::UPKEEP,
        "draw" => step::id::DRAW,
        "begin_combat" | "beginning_of_combat" => step::id::BEGIN_COMBAT,
        "declare_attackers" => step::id::ATTACKERS,
        "declare_blockers" => step::id::BLOCKERS,
        "combat_damage" | "first_strike_damage" | "end_combat" | "end_of_combat" => {
            step::id::END_COMBAT
        }
        "main_2" | "main2" | "postcombat_main" => step::id::MAIN2,
        "end" | "end_step" | "cleanup" => step::id::END,
        _ => step::id::MAIN1,
    }
}
