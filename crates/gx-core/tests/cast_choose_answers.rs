//! REVIEW-main-1b83484 F23 for `choose`: a yes/no choice (CR 101.4, 608.2d)
//! lists only `CHOOSE` 0 and 1, so `resume` refuses `DONE` and any larger
//! value with the frame unchanged. Armed: zero allocations.

gx_alloc::install!();

use gx_core::control::choose;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, DecisionKind, Env, Outcome, StepError, StoreRng, apply, step};
use gx_core::legal::{class, code};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_view::derive::NoProgram;

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;
type Cx<'a, 'b> = Ctx<'a, 'b, J, (), St, StoreRng>;

const DECK: [u16; 20] = [1; 20];

#[test]
fn cast_choose_yes_no_refuses_done_and_values_past_one() {
    let (mut g, mut d, mut x) = (
        Box::new(St::EMPTY),
        Box::new(Dv::ZERO),
        Box::new(Scratch::ZERO),
    );
    g.set_rng(&Xoshiro256::from_seed(5));
    let decks: [&[u16]; 4] = [&DECK; 4];
    let run = |g: &mut St, d: &mut Dv, x: &mut Scratch, f: &mut dyn FnMut(&mut Cx<'_, '_>)| {
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &NoProgram, x);
        let mut cx = Ctx::<J, (), St, StoreRng>::new(g, d, &mut log, &mut env);
        f(&mut cx);
    };
    run(&mut g, &mut d, &mut x, &mut |cx| {
        let setup = Setup {
            decks: &decks,
            life: 20,
            format: 0,
        };
        game::start(cx, &setup).unwrap();
    });
    let mut o = step::<J, (), St, StoreRng>(
        &mut g,
        &mut d,
        &mut (),
        &mut Env::new(&mut StoreRng, &NoProgram, &mut *x),
    )
    .unwrap();
    let first = loop {
        let Outcome::Decision(dec) = o else {
            panic!("{o:?}")
        };
        if dec.kind == DecisionKind::Priority {
            break dec;
        }
        o = apply::<J, (), St, StoreRng>(
            &mut g,
            &mut d,
            &mut (),
            &mut Env::new(&mut StoreRng, &NoProgram, &mut *x),
            dec.tag,
            0,
        )
        .unwrap();
    };
    let s = first.seat;
    run(&mut g, &mut d, &mut x, &mut |cx| {
        let dest = cx.frame(first.frame).unwrap().below;
        cx.answer(first.frame, 0).unwrap();
        let spec = choose::Spec {
            kind: choose::kind::YES_NO,
            seat: s,
            min: 1,
            max: 1,
            apnap: false,
            dest,
            reg: 0,
        };
        choose::push(cx, &spec).unwrap();
    });
    let o = step::<J, (), St, StoreRng>(
        &mut g,
        &mut d,
        &mut (),
        &mut Env::new(&mut StoreRng, &NoProgram, &mut *x),
    )
    .unwrap();
    let Outcome::Decision(dec) = o else {
        panic!("{o:?}")
    };
    assert_eq!(
        (dec.kind, dec.count),
        (DecisionKind::Choose, 2),
        "yes and no"
    );
    let armed = gx_alloc::check::arm();
    let mut got = [Ok(()), Ok(())];
    run(&mut g, &mut d, &mut x, &mut |cx| {
        let f = cx.frame(dec.frame).unwrap();
        got[0] = choose::resume(cx, f, dec, code(class::DONE, 0));
        got[1] = choose::resume(cx, f, dec, code(class::CHOOSE, 2));
    });
    assert_eq!(armed.disarm(), 0);
    assert_eq!(
        got,
        [Err(StepError::OutOfRange), Err(StepError::OutOfRange)]
    );
}
