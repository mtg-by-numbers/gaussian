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
        let mut cx = Ctx::<Full, Log, St, StoreRng>::new(&mut w.g, &mut w.d, &mut *w.log, &mut env);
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
        let o = step::<Full, Log, St, StoreRng>(&mut self.g, &mut self.d, &mut *self.log, &mut env)
            .unwrap();
        assert_eq!(armed.disarm(), 0, "step allocated");
        o
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, self.prog, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let o = apply::<Full, Log, St, StoreRng>(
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
        let r = emit::<Full, Log, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap();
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
            let mut cx = Ctx::<Full, Log, St, StoreRng>::new(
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
        act::act::<Full, Log, St>(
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

fn next(seat: u8) -> u8 {
    (seat + 1) % 4
}

/// CR 702.14a, 702.14c, 613.1f: granted islandwalk makes an attacker
/// unblockable even when `Program::has_landwalk()` is false.
#[test]
fn granted_basic_landwalk_works_without_printed_landwalk() {
    let prog = Cards {
        has_printed_lw: false,
    };
    let mut w = W::new(&prog, 1);
    let a = w.active();
    let def = next(a);
    let atk = w.create(BEAR, a);
    let blk = w.create(BEAR, def);
    let _isl = w.create(BASIC_ISLAND, def);
    w.add_effect(atk, RT_GRANT_ISLANDWALK, a);
    assert!(
        !w.can_block(atk, def, blk),
        "granted islandwalk should prevent blocking when defender controls an Island"
    );

    let mut w2 = W::new(&prog, 2);
    let a2 = w2.active();
    let def2 = next(a2);
    let atk2 = w2.create(BEAR, a2);
    let blk2 = w2.create(BEAR, def2);
    let _for = w2.create(BASIC_FOREST, def2);
    w2.add_effect(atk2, RT_GRANT_ISLANDWALK, a2);
    assert!(
        w2.can_block(atk2, def2, blk2),
        "granted islandwalk must not prevent blocking without an Island"
    );
}

/// CR 613.1f, 613.7, 113.10b-c: layer-6 timestamp order between RemoveAll,
/// RemoveKeywords, and granted landwalk.
#[test]
fn granted_landwalk_respects_layer6_timestamps() {
    let prog = Cards {
        has_printed_lw: false,
    };
    // Grant BEFORE RemoveAll -> revoked -> blockable.
    let mut w = W::new(&prog, 3);
    let a = w.active();
    let def = next(a);
    let atk = w.create(BEAR, a);
    let blk = w.create(BEAR, def);
    let _isl = w.create(BASIC_ISLAND, def);
    w.add_effect(atk, RT_GRANT_ISLANDWALK, a);
    w.add_effect(atk, RT_REMOVE_ALL, a);
    assert!(
        w.can_block(atk, def, blk),
        "RemoveAll after grant must revoke granted landwalk"
    );

    // Grant AFTER RemoveAll -> survives LOST_ALL -> unblockable (CR 113.10c).
    let mut w2 = W::new(&prog, 4);
    let a2 = w2.active();
    let def2 = next(a2);
    let atk2 = w2.create(BEAR, a2);
    let blk2 = w2.create(BEAR, def2);
    let _isl2 = w2.create(BASIC_ISLAND, def2);
    w2.add_effect(atk2, RT_REMOVE_ALL, a2);
    w2.add_effect(atk2, RT_GRANT_ISLANDWALK, a2);
    assert!(
        !w2.can_block(atk2, def2, blk2),
        "landwalk granted after RemoveAll must remain active"
    );

    // RemoveKeywords(LANDWALK) after grant -> revoked -> blockable.
    let mut w3 = W::new(&prog, 5);
    let a3 = w3.active();
    let def3 = next(a3);
    let atk3 = w3.create(BEAR, a3);
    let blk3 = w3.create(BEAR, def3);
    let _isl3 = w3.create(BASIC_ISLAND, def3);
    w3.add_effect(atk3, RT_GRANT_ISLANDWALK, a3);
    w3.add_effect(atk3, RT_REMOVE_LANDWALK, a3);
    assert!(
        w3.can_block(atk3, def3, blk3),
        "RemoveKeywords(LANDWALK) after grant must revoke it"
    );
}

/// CR 702.14b: every non-basic landwalk variant (nonbasic, legendary, snow,
/// Desert, snow forest, snow swamp, artifact) blocks only when the defender
/// controls a matching land.
#[test]
fn nonbasic_landwalk_variants_match_only_their_lands() {
    let prog = Cards {
        has_printed_lw: true,
    };
    let cases = [
        ("nonbasic", W_NONBASIC, NONBASIC_LAND, BASIC_ISLAND),
        ("legendary", W_LEGENDARY, LEGEND_LAND, NONBASIC_LAND),
        ("snow", W_SNOW, SNOW_LAND, BASIC_ISLAND),
        ("desert", W_DESERT, DESERT_LAND, NONBASIC_LAND),
        ("snow-forest", W_SNOW_FOREST, SNOW_FOREST_LAND, BASIC_FOREST),
        (
            "snow-forest-wrong-basic",
            W_SNOW_FOREST,
            SNOW_FOREST_LAND,
            SNOW_SWAMP_LAND,
        ),
        (
            "snow-swamp",
            W_SNOW_SWAMP,
            SNOW_SWAMP_LAND,
            SNOW_FOREST_LAND,
        ),
        ("artifact", W_ARTIFACT, TIN_LAND, TIN_RELIC),
    ];
    for (i, (label, walker, matching, nonmatching)) in cases.into_iter().enumerate() {
        let mut w_hit = W::new(&prog, 10 + i as u64 * 2);
        let a = w_hit.active();
        let def = next(a);
        let atk = w_hit.create(walker, a);
        let blk = w_hit.create(BEAR, def);
        let _land = w_hit.create(matching, def);
        assert!(
            !w_hit.can_block(atk, def, blk),
            "{label}: should be unblockable with matching land"
        );

        let mut w_miss = W::new(&prog, 11 + i as u64 * 2);
        let a2 = w_miss.active();
        let def2 = next(a2);
        let atk2 = w_miss.create(walker, a2);
        let blk2 = w_miss.create(BEAR, def2);
        let _other = w_miss.create(nonmatching, def2);
        assert!(
            w_miss.can_block(atk2, def2, blk2),
            "{label}: should be blockable without matching land"
        );
    }

    // Granted non-basic landwalk (artifact landwalk) also works without printed landwalk.
    let prog_grant = Cards {
        has_printed_lw: false,
    };
    let mut w = W::new(&prog_grant, 99);
    let a = w.active();
    let def = next(a);
    let atk = w.create(BEAR, a);
    let blk = w.create(BEAR, def);
    let _art_land = w.create(TIN_LAND, def);
    w.add_effect(atk, RT_GRANT_ARTIFACT_LW, a);
    assert!(
        !w.can_block(atk, def, blk),
        "granted artifact landwalk must prevent blocking when defender controls an artifact land"
    );
}
