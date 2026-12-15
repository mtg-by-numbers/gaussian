//! `PlayMode` presets, zero-alloc `filter_codes` and `auto_decision` over real decisions.

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, INSTANT, LAND};
use gx_core::control::{Ctx, Decision, DecisionKind as DK, Env, Outcome, StoreRng, Topic};
use gx_core::control::{apply, game, step};
use gx_core::legal::{self, class::*, class_of, code};
use gx_policy::{AutoDecision as AD, CombatDamageMode, ElideCounts, ElideReason as ER};
use gx_policy::{ManaMode as MM, PlayMode as PM, PriorityPass as PP};
use gx_prog::op::{assemble, d02_ir_program_filters::Op};
use gx_prog::spell::{Ability, Spell, Timing, mana_bit};
use gx_state::event::{Event, emit, mana};
use gx_state::zone::{self, Cause, Pos, status};
use gx_state::{journal::NoJournal as J, rng::Xoshiro256, scratch::n2::Scratch, store::n2};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::chars::kw;

type St = n2::Store;
const G1: [u32; 1] = [mana::word(mana::key(0, 4, mana::GENERIC), 1)];
const CARDS: [(u16, i16, i16, u64); 5] = [
    (LAND, 0, 0, 0),
    (INSTANT, 0, 0, 0),
    (CREATURE, 2, 2, 0),
    (CREATURE, 5, 5, 0),
    (CREATURE, 6, 6, kw::TRAMPLE),
];

struct Book([Op; 3], [Op; 1]);
impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        let mut f = Face::default();
        if let Some(&(t, p, h, k)) = c.checked_sub(1).and_then(|i| CARDS.get(usize::from(i))) {
            (f.types, f.power, f.toughness, f.keywords, f.name) = (t, p, h, k, u32::from(c));
        }
        f
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn ability(&self, c: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        let mut effect = Spell::EMPTY;
        (effect.ops, effect.consts, effect.routine) = (&self.0, &G1, 10);
        (c == 1 && i == 0).then_some(Ability {
            any_player: false,
            cost: [0; 8],
            tap: true,
            mana: mana_bit(false, true, false, false),
            effect,
            costs: &[],
            identity: 0,
            zone: 0,
        })
    }
    fn spell(&self, c: u16, _: u8) -> Option<Spell<'_>> {
        let mut s = Spell::EMPTY;
        (s.cost[4], s.timing, s.ops, s.regs, s.routine) = (1, Timing::Instant, &self.1, 1, 20);
        (c == 2).then_some(s)
    }
}

struct W(Book, Box<St>, Box<n2::Derived>, Box<Scratch>, u16);
impl W {
    fn start(autopay: bool) -> (Self, Decision) {
        let (mut a, mut r) = ([Op::ZERO; 3], [Op::ZERO; 1]);
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut a).unwrap();
        assemble("RET", &mut r).unwrap();
        let (g, d) = (Box::new(St::EMPTY), Box::new(n2::Derived::ZERO));
        let mut w = Self(Book(a, r), g, d, Box::new(Scratch::ZERO), 40);
        w.1.set_rng(&Xoshiro256::from_seed(9));
        let (dk, mut src, mut log) = ([3u16; 10], StoreRng, ());
        let s = game::Setup {
            decks: &[&dk[..]; 2],
            life: 40,
            format: 0,
        };
        let mut env = Env::new(&mut src, &w.0, &mut *w.3);
        let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut w.1, &mut w.2, &mut log, &mut env);
        game::start_with(&mut cx, &s, game::Options { autopay }).unwrap();
        let o = step::<J, (), St, StoreRng>(&mut w.1, &mut w.2, &mut (), &mut env).unwrap();
        let d0 = w.until(o, |d| d.kind == DK::Priority);
        (w, d0)
    }
    fn put(&mut self, seat: u8, card: u16, z: u8) {
        self.4 += 1;
        let dst = zone::pack_dest(z, Pos::Bottom);
        let ev = Event::zone_move(0, u32::from(self.4), dst, Cause::Create)
            .with_b(u32::from(card) | (u32::from(seat) << 24));
        let r = emit::<J, (), St>(&mut self.1, &mut self.2, &mut (), &ev, &[]).unwrap();
        let sl = &mut self.1.slots[usize::from(r.slot)];
        sl.set_controller(seat);
        sl.status &= !status::SICK;
    }
    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let (mut src, g, dv) = (StoreRng, &mut *self.1, &mut *self.2);
        let mut env = Env::new(&mut src, &self.0, &mut *self.3);
        apply::<J, (), St, StoreRng>(g, dv, &mut (), &mut env, d.tag, i).unwrap()
    }
    fn check(&mut self, mode: PM, d: Decision, c: &[u32]) -> (usize, AD) {
        let (mut vis, mut src, mut log) = ([0u16; 64], StoreRng, ());
        let mut env = Env::new(&mut src, &self.0, &mut *self.3);
        let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut self.1, &mut self.2, &mut log, &mut env);
        let armed = gx_alloc::check::arm();
        let n = mode.filter_codes(d.kind, c, &mut vis);
        let res = mode.auto_decision(&mut cx, d, c, n, vis[0]);
        assert_eq!(armed.disarm(), 0);
        (n, res)
    }
    fn until(&mut self, mut o: Outcome, stop: impl Fn(&Decision) -> bool) -> Decision {
        while let Outcome::Decision(d) = o {
            if stop(&d) {
                return d;
            }
            o = self.apply(&d, 0);
        }
        panic!("ended")
    }
    fn codes(&self, d: &Decision) -> Vec<u32> {
        legal::posed(&*self.3, &*self.1, d).unwrap().to_vec()
    }
}

#[test]
fn presets_mana_and_combat_damage_zero_alloc() {
    let ans = |index, reason| AD::Answer { index, reason };
    let mana_n = |c: &[u32]| c.iter().filter(|&&x| class_of(x) == MANA).count();
    let (m, r, s) = (PM::MANUAL, PM::RL_AUTOPAY, PM::SPELLBENCH_V2);
    assert_eq!(PM::default(), m);
    assert!(!m.engine_autopay() && r.engine_autopay() && s.engine_autopay());
    assert_eq!(s.combat_damage, CombatDamageMode::DefaultLethal);
    for mm in [MM::Manual, MM::AutopayNoFloat, MM::CanonicalAutopay] {
        assert_eq!(MM::parse(mm.name()), Some(mm));
    }
    assert_eq!(MM::parse("nope"), None);
    let mut ec = ElideCounts::default();
    ec.record(ER::ForcedSingle);
    ec.record(ER::PassOnlyPriority);
    ec.record(ER::DefaultCombatDamage);
    assert_eq!(ec.total(), 3);

    let (mut canon, mut po) = (r, m);
    canon.mana = MM::CanonicalAutopay;
    (po.priority_pass, po.elide_forced) = (PP::PassOnlyElide, false);
    let prio = [code(PASS, 0), code(MANA, 1), code(CAST, 2)];
    let mut out = [0u16; 8];
    let armed = gx_alloc::check::arm();
    assert_eq!(canon.filter_codes(DK::Priority, &prio, &mut out), 2);
    assert_eq!(&out[..2], &[0, 2]);
    assert_eq!(canon.filter_codes(DK::Priority, &[prio[1]], &mut out), 1);
    assert_eq!(armed.disarm(), 0);

    let (mut w, d0) = W::start(false);
    let mut ch = d0;
    (ch.kind, ch.topic, ch.count) = (DK::Choose, Topic::YesNo, 1);
    let one = [code(CHOOSE, 1)];
    assert!(w.check(po, ch, &one).1 == AD::Ask && w.check(m, ch, &one).1 == AD::Ask);
    assert_eq!(w.check(r, ch, &one).1, ans(0, ER::ForcedSingle));

    let (seat, bf) = (d0.seat, zone::battlefield(2));
    w.put(seat, 1, bf);
    w.put(seat, 1, bf);
    let o = w.apply(&d0, 0);
    let d = w.until(o, |d| d.kind == DK::Priority && d.seat == seat);
    let c = w.codes(&d);
    assert_eq!((mana_n(&c), w.check(m, d, &c)), (2, (3, AD::Ask)));
    assert_eq!(w.check(r, d, &c), (1, ans(0, ER::PassOnlyPriority)));
    w.put(seat, 2, zone::hand(usize::from(seat)));
    let o = w.apply(&d, 0);
    let d = w.until(o, |d| d.kind == DK::Priority && d.seat == seat);
    let c2 = w.codes(&d);
    let ci = c2.iter().position(|&x| class_of(x) == CAST).unwrap() as u16;
    let o = w.apply(&d, ci);
    let win = w.until(o, |_| true);
    assert_eq!((win.kind, win.topic), (DK::Choose, Topic::Mana));
    let wc = w.codes(&win);
    assert_eq!((mana_n(&wc), w.check(r, win, &wc)), (2, (2, AD::Ask)));

    for (att_c, blks, wi) in [(5, &[3][..], 0u16), (4, &[3, 3][..], 2)] {
        let (mut w, d) = W::start(true);
        let (a_s, d_s) = (d.seat, 1 - d.seat);
        w.put(a_s, att_c, bf);
        for &b in blks {
            w.put(d_s, b, bf);
        }
        let o = Outcome::Decision(d);
        let dmg = w.until(o, |d| d.kind == DK::Choose && d.topic == Topic::Plain);
        let c = w.codes(&dmg);
        assert!(w.check(m, dmg, &c).1 == AD::Ask && w.check(r, dmg, &c).1 == AD::Ask);
        assert_eq!(w.check(s, dmg, &c).1, ans(wi, ER::DefaultCombatDamage));
        assert_eq!(c[usize::from(wi)], code(CHOOSE, 2));
        if wi == 0 {
            let _ = w.apply(&dmg, 0);
            assert_eq!(w.1.seats[usize::from(d_s)].life, 36);
        }
    }
}
