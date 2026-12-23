//! End-to-end tests for `CostPart::RevealHand` (CR 118.3, 118.9, 601.2a-b, 701.16a).

gx_alloc::install!();

use gx_compile::casting::{self, Rows as CastRows};
use gx_compile::filter::Subtypes;
use gx_compile::layout::types::{CREATURE, LAND, SORCERY};
use gx_core::control::{Ctx, Decision, Env, Outcome, StoreRng, apply, cast, step, turn};
use gx_core::legal::{self, Sink, class, code};
use gx_ir::casting::Casting as IrCasting;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::filter::{CardType, Filter as F, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value};
use gx_prog::casting::Casting;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Spell, Timing};
use gx_state::event::{Event, EventKind as K, mana};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4::{Derived as Dv, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Program};

const STUB_LAND: u16 = 2;
const STUB_BEAR: u16 = 3;
const STUB_SCOUT: u16 = 4;
const STUB_OPEN: u16 = 5;
const ALL: u8 = 0b1111;

#[derive(Default)]
struct RevealLog(usize);

impl FullLog for RevealLog {
    fn append(&mut self, ev: &Event) {
        self.0 += usize::from(ev.kind == K::Reveal as u8);
    }
    fn mark(&self) -> FullMark {
        FullMark {
            ring_tail: self.0 as u64,
            chain_hash: 0,
        }
    }
    fn check(&self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, m: FullMark) -> Result<(), FullLogError> {
        self.0 = m.ring_tail as usize;
        Ok(())
    }
}

struct Book([Op; 2], [Casting; 1], [Casting; 1]);

impl Book {
    fn new() -> Self {
        let mut ret = [Op::ZERO; 2];
        gx_prog::op::assemble("RET", &mut ret).unwrap();
        let st = Subtypes::default();
        let no_lands = Cond::Compare(
            Value::Count(Box::new(ObjSet::Zone {
                zone: Zone::Hand,
                players: Some(PlayerSet::One(PlayerRef::You)),
                filter: F::AllOf(vec![F::Card, F::Type(CardType::Land)]),
            })),
            Cmp::Eq,
            Value::Fixed(0),
        );
        let rh = Cost {
            parts: vec![CostPart::RevealHand],
        };
        let (mut r0, mut r1) = (CastRows::default(), CastRows::default());
        let alt = IrCasting::If(
            Box::new(no_lands),
            Box::new(IrCasting::AlternativeCost(Box::new(rh.clone()))),
        );
        casting::row(&alt, &st, &mut r0).unwrap();
        casting::row(&IrCasting::AdditionalCost(Box::new(rh)), &st, &mut r1).unwrap();
        Self(ret, [r0.records[0]], [r1.records[0]])
    }
}

impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        let types = match c {
            STUB_LAND => LAND,
            STUB_BEAR => CREATURE,
            _ => SORCERY,
        };
        Face {
            types,
            name: u32::from(c),
            ..Face::default()
        }
    }
    fn spell(&self, c: u16, _: u8) -> Option<Spell<'_>> {
        let (cost, routine) = match c {
            STUB_SCOUT => ([0, 0, 0, 0, 1, 0, 0, 1], 201),
            STUB_OPEN => ([0, 0, 0, 0, 1, 0, 0, 0], 202),
            _ => return None,
        };
        Some(Spell {
            cost,
            timing: Timing::Sorcery,
            ops: &self.0,
            regs: 1,
            routine,
            ..Spell::EMPTY
        })
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        self.spell(if r == 201 { STUB_SCOUT } else { STUB_OPEN }, 0)
    }
    fn has_casting(&self) -> bool {
        true
    }
    fn casting(&self, c: u16, _: u8) -> &[Casting] {
        if c == STUB_SCOUT {
            &self.1
        } else if c == STUB_OPEN {
            &self.2
        } else {
            &[]
        }
    }
}

type RunCx<'a, 'b> = Ctx<'a, 'b, Full, dyn FullLog, St, StoreRng>;

fn list_dec(
    g: &mut St,
    d: &mut Dv,
    l: &mut RevealLog,
    e: &mut Env<'_, StoreRng>,
    dec: Decision,
    buf: &mut [u32; 32],
) -> usize {
    let mut cx = RunCx::new(g, d, l, e);
    let (f, mut sink) = (cx.frame(dec.frame).unwrap(), Sink::all(buf));
    legal::enumerate(&mut cx, f, dec.kind, &mut sink);
    sink.count() as usize
}

/// Returns `(listed, asked_alt, on_stack, reveals, pool_after, remaining_known)`.
fn run(
    book: &Book,
    card: u16,
    hand: &[u16],
    mana_g_gen: (u8, u8),
    pick: Option<u32>,
) -> (bool, bool, bool, usize, u32, [u8; 2]) {
    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
    let mut x = Box::new(Scratch::ZERO);
    g.set_rng(&Xoshiro256::from_seed(7));
    (g.turn_plan.cursor, g.turn_plan.turn_no) = (gx_core::control::step::id::MAIN1, 1);
    g.header.seat_fields[0] = 4;
    g.seats.iter_mut().for_each(|s| s.life = 20);
    let (mut src, mut log, mut next) = (StoreRng, RevealLog::default(), 100u32);
    let mut env = Env::new(&mut src, book, &mut *x);
    let mut others = [0usize; 4];
    let sp = {
        let mut cx = RunCx::new(&mut *g, &mut *d, &mut log, &mut env);
        let mut put = |c: u16| -> usize {
            let b = cx.batch().unwrap();
            let dest = pack_dest(zone::hand(0), Pos::Bottom);
            let ev = Event::zone_move(b, next, dest, Cause::Create).with_b(u32::from(c));
            next += 1;
            let s = usize::from(cx.emit_with(&ev, &[]).unwrap().slot);
            cx.g.slots[s].set_owner(0);
            cx.g.slots[s].set_controller(0);
            cx.g.slots[s].known = 1;
            s
        };
        let sp = put(card);
        for (i, &c) in hand.iter().enumerate() {
            others[i] = put(c);
        }
        for &(col, n) in &[(4u8, mana_g_gen.0), (5, mana_g_gen.1)] {
            if n > 0 {
                let b = cx.batch().unwrap();
                let w = mana::word(mana::key(0, col, mana::GENERIC), n);
                cx.emit_with(&Event::new(K::AddMana, b).with_seat(0).with_c(w), &[])
                    .unwrap();
            }
        }
        turn::enter(&mut cx, gx_core::control::step::id::MAIN1).unwrap();
        sp
    };

    let _no_alloc = gx_alloc::check::arm();
    let Ok(Outcome::Decision(dec)) = step::<Full, _, _, _>(&mut *g, &mut *d, &mut log, &mut env)
    else {
        panic!("expected priority");
    };
    let mut buf = [0u32; 32];
    let n = list_dec(&mut g, &mut d, &mut log, &mut env, dec, &mut buf);
    let want = code(class::CAST, cast::operand(sp as u16, 0, 0));
    let idx = buf[..n].iter().position(|&c| c == want);
    let mut asked = false;
    if let Some(i) = idx {
        let Ok(Outcome::Decision(d2)) =
            apply::<Full, _, _, _>(&mut *g, &mut *d, &mut log, &mut env, dec.tag, i as u16)
        else {
            panic!("expected decision");
        };
        let n2 = list_dec(&mut g, &mut d, &mut log, &mut env, d2, &mut buf);
        let (c0, c1) = (code(class::CHOOSE, 0), code(class::CHOOSE, 1));
        if buf[..n2].contains(&c0) && buf[..n2].contains(&c1) {
            asked = true;
            let want_pick = code(class::CHOOSE, pick.expect("choice"));
            let pi = buf[..n2].iter().position(|&c| c == want_pick).unwrap();
            let out =
                apply::<Full, _, _, _>(&mut *g, &mut *d, &mut log, &mut env, d2.tag, pi as u16);
            assert!(matches!(out, Ok(Outcome::Decision(_))));
        }
    }
    let mut known = [0u8; 2];
    for (i, &s) in others[..hand.len()].iter().enumerate() {
        known[i] = g.slots[s].known;
    }
    let pool = (0..mana::CELLS)
        .map(|k| u32::from(mana::count(mana::cell(&g.seats[0].mana_pool, k))))
        .sum();
    (
        idx.is_some(),
        asked,
        g.slots[sp].zone == zone::stack(4),
        log.0,
        pool,
        known,
    )
}

#[test]
fn reveal_hand_alternative_and_additional_costs() {
    let b = Book::new();
    let (s, o, l, c, a) = (STUB_SCOUT, STUB_OPEN, STUB_LAND, STUB_BEAR, ALL);
    let ck = |k, h: &[u16], m, p, w| assert_eq!(run(&b, k, h, m, p), w);
    // 0 mana, 0 lands -> free cast legal, remaining cards revealed.
    ck(s, &[c, c], (0, 0), None, (true, false, true, 2, 0, [a, a]));
    // 0 mana, empty remaining hand -> still legal, 0 reveals (CR 118.3).
    ck(s, &[], (0, 0), None, (true, false, true, 0, 0, [0, 0]));
    // 0 mana, land in hand -> free cast illegal (unlisted).
    ck(
        s,
        &[l, c],
        (0, 0),
        None,
        (false, false, false, 0, 0, [1, 1]),
    );
    // {1}{G} with land in hand -> normal cast only, no alt choice, hand hidden.
    ck(s, &[l, c], (1, 1), None, (true, false, true, 0, 0, [1, 1]));
    // {1}{G} with 0 lands -> choice: normal (0) hides hand; alt (1) reveals it.
    ck(s, &[c], (1, 1), Some(0), (true, true, true, 0, 0, [1, 0]));
    ck(s, &[c], (1, 1), Some(1), (true, true, true, 1, 2, [a, 0]));
    // Required additional reveal-hand cost pays mana and reveals hand.
    ck(o, &[l, c], (1, 0), None, (true, false, true, 2, 0, [a, a]));
}
