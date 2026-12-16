//! End-to-end tests for `Filter::BlockedBy(ObjRef::Source)` and departed-blocker
//! LKI (CR 506.4, 509.1h, 509.2, 602.2b, 608.2b, 608.2h). Armed: zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_core::control::{Ctx, Decision, DecisionKind as DK, Env, Outcome, StoreRng};
use gx_core::control::{activate, apply, combat, combat::kw, game, game::Setup, step, step::id};
use gx_core::legal::{self, class, code, operand::OBJECT_BASE};
use gx_prog::filter::{Filter, atom, cmp};
use gx_prog::op::{assemble, d02_ir_program_filters::Op as Instr};
use gx_prog::spell::{Ability, Leg, Spell, Target, Timing, leg};
use gx_state::event::{Event, EventKind as K, emit, mana, next_batch};
use gx_state::store::{ObjRef, n4, resolve};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_state::{journal::NoJournal as NJ, rng::Xoshiro256, scratch::n4::Scratch};
use gx_view::ce::part::{Face, Program, Static};

type St = n4::Store;
type Cx<'a, 'b> = Ctx<'a, 'b, NJ, (), St, StoreRng>;
const RED: u32 = mana::word(mana::key(0, 3, mana::GENERIC), 1);
const SAC: [Leg; 1] = [Leg {
    kind: leg::SACRIFICE_SELF,
    n: 0,
    filter: Filter::ANY,
}];
struct Book([Instr; 3], [Target; 1]);
impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        let mut f = Face::default();
        (f.types, f.power, f.toughness, f.keywords) = match c {
            10 => (CREATURE, 0, 3, kw::DEFENDER),
            11 => (CREATURE, 3, 3, kw::HASTE),
            _ => return f,
        };
        f
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn ability(&self, c: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        self.ability_by_routine(u16::from(c == 10 && i == 0))
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        (r == 1).then(|| {
            let mut e = Spell::EMPTY;
            (e.timing, e.routine, e.ops, e.targets) = (Timing::Instant, 1, &self.0, &self.1);
            Ability {
                any_player: false,
                cost: [0, 0, 0, 1, 0, 0, 0, 0],
                tap: false,
                mana: false,
                costs: &SAC,
                identity: 0,
                zone: 0,
                effect: e,
            }
        })
    }
}

struct W<'a>(Box<St>, Box<n4::Derived>, Box<Scratch>, &'a Book);
impl<'a> W<'a> {
    fn new(seed: u64, book: &'a Book) -> Self {
        let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(n4::Derived::ZERO));
        let (mut x, mut r, decks) = (Box::new(Scratch::ZERO), StoreRng, [&[1u16; 20][..]; 4]);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut env = Env::new(&mut r, book, &mut *x);
        let s = Setup {
            decks: &decks,
            life: 20,
            format: 0,
        };
        game::start(&mut Cx::new(&mut *g, &mut *d, &mut (), &mut env), &s).unwrap();
        Self(g, d, x, book)
    }
    fn em(&mut self, ev: Event) -> ObjRef {
        emit::<NJ, (), St>(&mut *self.0, &mut *self.1, &mut (), &ev, &[]).unwrap()
    }
    fn put(&mut self, c: u16, own: u8) -> ObjRef {
        let f = &self.0.free;
        let s = (0..self.0.slots.len()).find(|&i| zone::bit(f, i)).unwrap() as u32;
        let b = next_batch(&mut *self.0).unwrap();
        let dst = pack_dest(zone::battlefield(n4::N), Pos::Top);
        let ev = Event::zone_move(b, s | (c as u32) << 16, dst, Cause::Create);
        self.em(ev.with_b(c as u32 | (own as u32) << 24))
    }
    fn go(&mut self, dec: Option<(Decision, u16)>) -> Decision {
        let (_a, mut r) = (gx_alloc::check::arm(), StoreRng);
        let mut env = Env::new(&mut r, self.3, &mut *self.2);
        let (g, d) = (&mut *self.0, &mut *self.1);
        let o = match dec {
            None => step::<NJ, _, _, _>(g, d, &mut (), &mut env),
            Some((dec, i)) => apply::<NJ, _, _, _>(g, d, &mut (), &mut env, dec.tag, i),
        };
        match o.unwrap() {
            Outcome::Decision(d) => d,
            _ => panic!(),
        }
    }
    fn codes(&mut self, dec: &Decision) -> Vec<u32> {
        let (mut buf, mut r, mut log) = ([0u32; 64], StoreRng, ());
        let mut env = Env::new(&mut r, self.3, &mut *self.2);
        let n = {
            let (_a, mut sink) = (gx_alloc::check::arm(), legal::Sink::all(&mut buf));
            let mut cx = Cx::new(&mut *self.0, &mut *self.1, &mut log, &mut env);
            let f = cx.frame(dec.frame).unwrap();
            legal::enumerate(&mut cx, f, dec.kind, &mut sink);
            (sink.count() as usize).min(buf.len())
        };
        buf[..n].to_vec()
    }
    fn pick(&mut self, dec: Decision, want: u32) -> Decision {
        let i = self.codes(&dec).iter().position(|&c| c == want).unwrap() as u16;
        self.go(Some((dec, i)))
    }
    fn until(&mut self, mut d: Decision, mut p: impl FnMut(&St, &Decision) -> bool) -> Decision {
        for _ in 0..400 {
            if p(&self.0, &d) {
                return d;
            }
            d = match d.kind {
                DK::Priority => self.pick(d, code(class::PASS, 0)),
                DK::DeclareAttackers | DK::DeclareBlockers => self.pick(d, code(class::DONE, 0)),
                _ => self.go(Some((d, 0))),
            };
        }
        panic!()
    }
    fn blk(&mut self, s: Decision, a: &[ObjRef], b: Option<(ObjRef, ObjRef)>, def: u8) -> Decision {
        let mut d = self.until(s, |_, d| d.kind == DK::DeclareAttackers);
        for &x in a {
            d = self.pick(
                d,
                code(class::ATTACK, combat::operand(x.slot, u32::from(def))),
            );
        }
        d = self.until(d, |_, d| d.kind == DK::DeclareBlockers);
        let batch = next_batch(&mut *self.0).unwrap();
        self.em(Event::new(K::AddMana, batch).with_seat(def).with_c(RED));
        if let Some((blk, x)) = b {
            let n = u16::from_le_bytes([self.0.combat[4], self.0.combat[5]]) as usize;
            let cs = &self.0.combatants[..n];
            let r = cs.iter().position(|y| y.obj == x.to_u32()).unwrap();
            d = self.pick(d, code(class::BLOCK, combat::operand(blk.slot, r as u32)));
        }
        self.until(d, |_, d| d.kind == DK::Priority && d.seat == def)
    }
}

#[test]
fn blocked_by_gating_targeting_departed_lki_and_fizzle() {
    let mut ops = [Instr::ZERO; 3];
    assemble("DEAL_DAMAGE ctx.self, r0, #2\nRET", &mut ops).unwrap();
    let mut fl = Filter::ANY;
    let a = &mut fl.atoms[0];
    (a.kind, a.cmp, a.value, a.clauses) = (atom::BLOCKED_BY_SOURCE, cmp::EQ, 1, 0xff);
    fl.atoms_n = 1;
    let mut tgt = Target::plain(1 << 2, CREATURE, false);
    tgt.filter = fl.with_reads();
    let book = Book(ops, [tgt]);
    let act = |o: ObjRef| code(class::ACTIVATE, activate::operand(o.slot, 0));
    let opt = |o: ObjRef| code(class::CHOOSE, OBJECT_BASE + u32::from(o.slot));
    let empty_stk = |g: &St, d: &Decision| {
        let seg = zone::segment(&g.order, &g.zones, &n4::ZONE_HEADER_IDX, zone::stack(n4::N));
        d.kind == DK::Priority && seg.is_empty()
    };
    // 1. Outside combat (Main 1) and in combat unblocked: cannot activate.
    let mut w = W::new(101, &book);
    let atk = w.0.header.seat_fields[2];
    let def = (atk + 1) % 4;
    let (c, t) = (w.put(11, atk), w.put(10, def));
    let b = next_batch(&mut *w.0).unwrap();
    w.em(Event::new(K::AddMana, b).with_seat(def).with_c(RED));
    let s = w.go(None);
    let d = w.until(s, |g, d| {
        g.turn_plan.cursor == id::MAIN1 && d.kind == DK::Priority && d.seat == def
    });
    assert!(!w.codes(&d).contains(&act(t)));
    let d = w.blk(d, &[c], None, def);
    assert!(!w.codes(&d).contains(&act(t)));
    // 2. Blocking A (B unblocked): only A targetable; sacrifice keeps A legal via LKI -> 2 dmg.
    // 3 & 4. Attacker leaving battlefield or removed from combat before resolution fizzles.
    for (seed, mid, want) in [(102, 0u8, 2u16), (104, 1, 0), (105, 2, 0)] {
        let mut w = W::new(seed, &book);
        let (c, sc, t) = (w.put(11, atk), w.put(11, atk), w.put(10, def));
        let s = w.go(None);
        let d = w.blk(s, &[c, sc], Some((t, c)), def);
        let ch = w.pick(d, act(t));
        let opts = w.codes(&ch);
        assert!(opts.contains(&opt(c)) && !opts.contains(&opt(sc)) && !opts.contains(&opt(t)));
        let nx = w.pick(ch, opt(c));
        let da = w.until(nx, |_, d| d.kind == DK::Priority);
        let gy = zone::graveyard(def as usize);
        let t_ok = resolve(&w.0.slots, t).is_none() && w.0.slots[t.slot as usize].zone == gy;
        assert!(t_ok && w.0.lki_spill_pool.used > 0);
        if mid != 0 {
            let b = next_batch(&mut *w.0).unwrap();
            let dst = pack_dest(zone::graveyard(atk as usize), Pos::Top);
            w.em(if mid == 1 {
                Event::zone_move(b, c.to_u32(), dst, Cause::Destroy)
            } else {
                Event::new(K::RemoveFromCombat, b).with_a(c.to_u32())
            });
        }
        w.until(da, empty_stk);
        assert!(w.0.slots[c.slot as usize].damage == want && w.0.lki_spill_pool.used == 0);
    }
}
