//! Granted landwalk (CR 702.14a, 613.1f, 613.7, 113.10b-c) and non-basic
//! landwalk variants (CR 702.14b: nonbasic, legendary, snow, Desert, snow
//! forest, snow swamp, artifact). Every engine call runs armed with zero
//! allocations.

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE, LAND};
use gx_core::act;
use gx_core::control::combat::operand;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, code};
use gx_prog::filter::{SUBTYPE_CELLS, Subtypes};
use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, record_to_words};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, layer};
use gx_view::chars::{LANDWALK_ARG, LANDWALK_VARIANT_SHIFT, kw, landwalk_variant as lv};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;

const SUP_BASIC: u8 = 1 << 0;
const SUP_LEGENDARY: u8 = 1 << 1;
const SUP_SNOW: u8 = 1 << 3;

const BEAR: u16 = 100;
const W_NONBASIC: u16 = 101;
const W_LEGENDARY: u16 = 102;
const W_SNOW: u16 = 103;
const W_DESERT: u16 = 104;
const W_SNOW_FOREST: u16 = 105;
const W_SNOW_SWAMP: u16 = 106;
const W_ARTIFACT: u16 = 107;

const BASIC_ISLAND: u16 = 200;
const NONBASIC_LAND: u16 = 201;
const LEGEND_LAND: u16 = 202;
const SNOW_LAND: u16 = 203;
const DESERT_LAND: u16 = 204;
const BASIC_FOREST: u16 = 205;
const SNOW_FOREST_LAND: u16 = 206;
const SNOW_SWAMP_LAND: u16 = 207;
const TIN_LAND: u16 = 208;
const TIN_RELIC: u16 = 209;

const SUB_ISLAND: u16 = 1;
const SUB_SWAMP: u16 = 2;
const SUB_FOREST: u16 = 3;
const SUB_DESERT: u16 = 4;

const RT_GRANT_ISLANDWALK: u16 = 900;
const RT_GRANT_ARTIFACT_LW: u16 = 901;
const RT_REMOVE_ALL: u16 = 902;
const RT_REMOVE_LANDWALK: u16 = 903;

struct Cards {
    has_printed_lw: bool,
}

impl Program for Cards {
    fn face(&self, card: u16, _face: u8) -> Face {
        let mut f = Face {
            name: u32::from(card),
            ..Face::default()
        };
        let walker = |f: &mut Face, code: u8| {
            f.types = CREATURE;
            (f.power, f.toughness) = (2, 2);
            f.keywords = kw::LANDWALK;
            f.landwalk = code << LANDWALK_VARIANT_SHIFT;
        };
        match card {
            BEAR => {
                f.types = CREATURE;
                (f.power, f.toughness) = (2, 2);
            }
            W_NONBASIC => walker(&mut f, lv::NONBASIC),
            W_LEGENDARY => walker(&mut f, lv::LEGENDARY),
            W_SNOW => walker(&mut f, lv::SNOW),
            W_DESERT => walker(&mut f, lv::DESERT),
            W_SNOW_FOREST => walker(&mut f, lv::SNOW_FOREST),
            W_SNOW_SWAMP => walker(&mut f, lv::SNOW_SWAMP),
            W_ARTIFACT => walker(&mut f, lv::ARTIFACT),
            BASIC_ISLAND | BASIC_FOREST => {
                f.types = LAND;
                f.supertypes = SUP_BASIC;
            }
            NONBASIC_LAND | DESERT_LAND => {
                f.types = LAND;
            }
            LEGEND_LAND => {
                f.types = LAND;
                f.supertypes = SUP_LEGENDARY;
            }
            SNOW_LAND | SNOW_FOREST_LAND | SNOW_SWAMP_LAND => {
                f.types = LAND;
                f.supertypes = SUP_BASIC | SUP_SNOW;
            }
            TIN_LAND => {
                f.types = ARTIFACT | LAND;
            }
            TIN_RELIC => {
                f.types = ARTIFACT;
            }
            _ => return Face::default(),
        }
        f
    }

    fn subtypes(&self, card: u16, _face: u8) -> Subtypes {
        let mut s = [0u16; SUBTYPE_CELLS];
        s[0] = match card {
            BASIC_ISLAND => SUB_ISLAND,
            BASIC_FOREST | SNOW_FOREST_LAND => SUB_FOREST,
            SNOW_SWAMP_LAND => SUB_SWAMP,
            DESERT_LAND => SUB_DESERT,
            _ => 0,
        };
        s
    }

    fn subtype_name(&self, id: u16) -> Option<&str> {
        match id {
            SUB_ISLAND => Some("Island"),
            SUB_SWAMP => Some("Swamp"),
            SUB_FOREST => Some("Forest"),
            SUB_DESERT => Some("Desert"),
            _ => None,
        }
    }

    fn has_landwalk(&self) -> bool {
        self.has_printed_lw
    }

    fn basic_land_subtypes(&self) -> [u16; 5] {
        [0, SUB_ISLAND, SUB_SWAMP, 0, SUB_FOREST]
    }

    fn statics(&self, _card: u16, _face: u8) -> &[Static] {
        &[]
    }

    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        if part != 0 {
            return None;
        }
        let mk = |op: Op, arg: u64| Part {
            ext: 0,
            layer: layer::L6,
            op,
            arg,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: Filter::SELF,
        };
        match routine {
            RT_GRANT_ISLANDWALK => Some(mk(
                Op::AddKeywords,
                kw::LANDWALK | (1u64 << 1) << LANDWALK_ARG,
            )),
            RT_GRANT_ARTIFACT_LW => Some(mk(
                Op::AddKeywords,
                kw::LANDWALK | u64::from(lv::ARTIFACT << LANDWALK_VARIANT_SHIFT) << LANDWALK_ARG,
            )),
            RT_REMOVE_ALL => Some(mk(Op::RemoveAll, 0)),
            RT_REMOVE_LANDWALK => Some(mk(Op::RemoveKeywords, kw::LANDWALK)),
            _ => None,
        }
    }
}

struct Log {
    ev: [Event; 8192],
    n: usize,
}

impl FullLog for Log {
    fn append(&mut self, ev: &Event) {
        if let Some(e) = self.ev.get_mut(self.n) {
            *e = *ev;
        }
        self.n += 1;
    }
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _m: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _m: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

struct W<'p> {
    prog: &'p Cards,
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: Box<Log>,
    next: u16,
}

const DECK: [u16; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];

impl<'p> W<'p> {
    fn new(prog: &'p Cards, seed: u64) -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = Self {
            prog,
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Box::new(Log {
                ev: [Event::ZERO; 8192],
                n: 0,
            }),
            next: 500,
        };
        let decks: [&[u16]; 4] = [&DECK; 4];
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, w.prog, &mut *w.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut w.g, &mut w.d, &mut *w.log, &mut env);
        game::start(
            &mut cx,
            &Setup {
                decks: &decks,
                life: 20,
                format: 0,
            },
        )
        .unwrap();
        let o = w.step();
        w.until(o, |_, d| d.kind == DecisionKind::Priority);
        w
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, self.prog, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let o = step::<Full, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut *self.log, &mut env)
            .unwrap();
        assert_eq!(armed.disarm(), 0, "step allocated");
        o
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, self.prog, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let o = apply::<Full, dyn FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut *self.log,
            &mut env,
            d.tag,
            i,
        )
        .unwrap();
        assert_eq!(armed.disarm(), 0, "apply allocated");
        o
    }

    fn until(
        &mut self,
        mut o: Outcome,
        mut stop: impl FnMut(&mut Self, &Decision) -> bool,
    ) -> Outcome {
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else {
                return o;
            };
            if stop(self, &d) {
                return o;
            }
            o = self.apply(&d, 0);
        }
        panic!("no stop");
    }

    fn create(&mut self, card: u16, owner: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(
            0,
            slot as u32,
            pack_dest(zone::battlefield(n4::N), Pos::Bottom),
            Cause::Create,
        )
        .with_b(card as u32 | (owner as u32) << 24);
        let r = emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap();
        self.g.slots[r.slot as usize].set_controller(owner);
        self.g.slots[r.slot as usize].status &= !status::SICK;
        r
    }

    fn active(&mut self) -> u8 {
        gx_core::control::step::active(&mut *self.g)
    }

    fn codes(&mut self, d: &Decision) -> Vec<u32> {
        let mut buf = [0u32; 32];
        let n = usize::from(d.count);
        assert!(n <= buf.len());
        let armed = gx_alloc::check::arm();
        for (i, dst) in buf[..n].iter_mut().enumerate() {
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, self.prog, &mut *self.x);
            let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(
                &mut self.g,
                &mut self.d,
                &mut *self.log,
                &mut env,
            );
            let f = cx.frame(d.frame).unwrap();
            *dst = gx_core::legal::nth(&mut cx, f, d.kind, i as u32).unwrap();
        }
        assert_eq!(armed.disarm(), 0, "legal::nth allocated");
        buf[..n].to_vec()
    }

    fn add_effect(&mut self, o: ObjRef, routine: u16, ctl: u8) {
        let k = (0..self.g.ce.len())
            .find(|&k| self.g.ce_free[k / 32] & (1 << (k % 32)) != 0)
            .expect("a free effect record");
        let mut r = CeRecord {
            src: o.to_u32(),
            scope: o.to_u32(),
            routine,
            dur_kind: dur::END_OF_TURN,
            ..CeRecord::ZERO
        };
        r.set_controller(ctl);
        r.set_flags(ce_flag::LOCKED);
        let mut payload = [0u16; RECORD_WORDS];
        assert!(record_to_words(&r, &mut payload));
        let ev = Event::new(K::CeAdd, 0).with_a(0).with_c(k as u32);
        let mut pcx = PullCx::new(self.prog, &mut *self.x);
        let armed = gx_alloc::check::arm();
        act::act::<Full, dyn FullLog, St>(
            &mut self.g,
            &mut self.d,
            &mut *self.log,
            &mut pcx,
            &[ev],
            &[],
            &payload,
        )
        .unwrap();
        assert_eq!(armed.disarm(), 0, "act allocated");
    }

    fn rows_in_combat(&self) -> usize {
        let h = &self.g.combat;
        u16::from_le_bytes([h[4], h[5]]) as usize
    }

    /// Attacks `def` with `attacker` and returns whether `blocker` is offered
    /// to block `attacker` during Declare Blockers.
    fn can_block(&mut self, attacker: ObjRef, def: u8, blocker: ObjRef) -> bool {
        let o = self.step();
        let Outcome::Decision(d) = self.until(o, |_, d| d.kind == DecisionKind::DeclareAttackers)
        else {
            panic!("no DeclareAttackers");
        };
        let want_atk = code(class::ATTACK, operand(attacker.slot, u32::from(def)));
        let codes = self.codes(&d);
        let idx = codes
            .iter()
            .position(|&c| c == want_atk)
            .expect("attack offered") as u16;
        let Outcome::Decision(d2) = self.apply(&d, idx) else {
            panic!("expected decision after attack");
        };
        let o = if d2.kind == DecisionKind::DeclareAttackers {
            let done_idx = self
                .codes(&d2)
                .iter()
                .position(|&c| c == code(class::DONE, 0))
                .expect("DONE offered") as u16;
            self.apply(&d2, done_idx)
        } else {
            Outcome::Decision(d2)
        };
        let o = self.until(o, |w, d| {
            d.kind == DecisionKind::DeclareBlockers || w.rows_in_combat() == 0
        });
        match o {
            Outcome::Decision(db) if db.kind == DecisionKind::DeclareBlockers => {
                let want = code(class::BLOCK, operand(blocker.slot, 0));
                self.codes(&db).contains(&want)
            }
            _ => false,
        }
    }
}

/// Whether a `BEAR` the defender controls may block `walker` attacking it,
/// after the routines `grants` apply to the attacker in order and the
/// defender controls `land`.
fn blockable(printed: bool, seed: u64, walker: u16, grants: &[u16], land: u16) -> bool {
    let prog = Cards {
        has_printed_lw: printed,
    };
    let mut w = W::new(&prog, seed);
    let a = w.active();
    let def = (a + 1) % 4;
    let atk = w.create(walker, a);
    let blk = w.create(BEAR, def);
    w.create(land, def);
    for &rt in grants {
        w.add_effect(atk, rt, a);
    }
    w.can_block(atk, def, blk)
}

/// CR 702.14a, 702.14c, 613.1f: granted islandwalk makes an attacker
/// unblockable even when `Program::has_landwalk()` is false, and only when
/// the defender controls an Island.
#[test]
fn granted_basic_landwalk_works_without_printed_landwalk() {
    let grant = [RT_GRANT_ISLANDWALK];
    assert!(!blockable(false, 1, BEAR, &grant, BASIC_ISLAND));
    assert!(blockable(false, 2, BEAR, &grant, BASIC_FOREST));
}

/// CR 613.1f, 613.7, 113.10b-c: layer-6 timestamp order between RemoveAll,
/// RemoveKeywords, and granted landwalk.
#[test]
fn granted_landwalk_respects_layer6_timestamps() {
    let (grant, all, lw) = (RT_GRANT_ISLANDWALK, RT_REMOVE_ALL, RT_REMOVE_LANDWALK);
    assert!(
        blockable(false, 3, BEAR, &[grant, all], BASIC_ISLAND),
        "RemoveAll after the grant revokes it"
    );
    assert!(
        !blockable(false, 4, BEAR, &[all, grant], BASIC_ISLAND),
        "a grant after RemoveAll stays"
    );
    assert!(
        blockable(false, 5, BEAR, &[grant, lw], BASIC_ISLAND),
        "RemoveKeywords(LANDWALK) after the grant revokes it"
    );
}

/// CR 702.14b: every non-basic landwalk variant (nonbasic, legendary, snow,
/// Desert, snow forest, snow swamp, artifact) stops blocks only when the
/// defender controls a matching land, printed or granted.
#[test]
fn nonbasic_landwalk_variants_match_only_their_lands() {
    let cases = [
        ("nonbasic", W_NONBASIC, NONBASIC_LAND, BASIC_ISLAND),
        ("legendary", W_LEGENDARY, LEGEND_LAND, NONBASIC_LAND),
        ("snow", W_SNOW, SNOW_LAND, BASIC_ISLAND),
        ("desert", W_DESERT, DESERT_LAND, NONBASIC_LAND),
        ("snow-forest", W_SNOW_FOREST, SNOW_FOREST_LAND, BASIC_FOREST),
        ("snowy", W_SNOW_FOREST, SNOW_FOREST_LAND, SNOW_SWAMP_LAND),
        ("snowy", W_SNOW_SWAMP, SNOW_SWAMP_LAND, SNOW_FOREST_LAND),
        ("artifact", W_ARTIFACT, TIN_LAND, TIN_RELIC),
    ];
    for (i, (label, walker, hit, miss)) in cases.into_iter().enumerate() {
        let seed = 10 + i as u64 * 2;
        assert!(!blockable(true, seed, walker, &[], hit), "{label}: {hit}");
        assert!(blockable(true, seed + 1, walker, &[], miss), "{label}");
    }
    assert!(
        !blockable(false, 99, BEAR, &[RT_GRANT_ARTIFACT_LW], TIN_LAND),
        "granted artifact landwalk stops blocks"
    );
}
