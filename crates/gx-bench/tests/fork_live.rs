//! A fork that copies live bytes only (14 "Store slab fork"; P11) equals a
//! whole copy: from midgame sources, with an `Undo` mark open or not, into
//! destinations that held another game (deeper frames, an older mark), a
//! fork and a whole copy followed by the same decisions, marks and
//! rollbacks keep equal live store bytes and equal `derived` after every
//! step, at four and eight seats (D6, D7, D17).

gx_alloc::install!();

macro_rules! check {
    ($m:ident) => {
        mod $m {
            use gx_bench::transition::$m::{St, World};
            use gx_core::control::{Decision, Outcome};
            use gx_state::event::{Event, open_mark, rollback};
            use gx_state::fork::$m::{derived_live_eq, live_eq};
            use gx_state::journal::Undo;

            fn same(a: &World, b: &World, at: &str) {
                if !live_eq(&a.g, &b.g) {
                    let fr = a.g.frames == b.g.frames;
                    let mb = a.g.mark_buffer.live_eq(&b.g.mark_buffer);
                    let (ha, hb) = (a.g.mark_buffer.head(), b.g.mark_buffer.head());
                    let (ua, ub) = (a.g.control.used, b.g.control.used);
                    let first = a.g.frames.iter().zip(b.g.frames.iter()).position(|(x, y)| x != y);
                    panic!("{at}: live store bytes differ: frames {fr} marks {mb} heads {ha} {hb} used {ua} {ub} first {first:?}");
                }
                assert!(derived_live_eq(&a.d, &b.d), "{at}: derived differs");
            }

            fn walk(w: &mut World, mut d: Decision, n: u32, seed: u32) -> Option<Decision> {
                for k in 0..n {
                    let i = ((k * 7 + seed) % u32::from(d.count.max(1))) as u16;
                    match w.apply::<Undo>(&d, i).ok()? {
                        Outcome::Decision(x) => d = x,
                        _ => return None,
                    }
                }
                Some(d)
            }

            /// Source at `at` decisions in, a mark open when `marked`.
            fn source(at: u32, marked: bool) -> (World, Decision) {
                let (mut w, d) = World::at_cast().expect("at cast");
                let mut d = walk(&mut w, d, at, 3).expect("walk");
                if marked {
                    open_mark::<Undo, (), St>(&mut *w.g, &()).expect("mark");
                    d = walk(&mut w, d, 5, 1).expect("under the mark");
                }
                (w, d)
            }

            pub fn run() {
                // A destination that held another game, further on, with a mark.
                let (other, _) = source(120, true);
                for (at, marked) in [(0, false), (40, true), (90, false), (60, true)] {
                    let (src, d0) = source(at, marked);
                    for seed in 0..4u32 {
                        let mut a = World::blank(0, 0).expect("blank");
                        let mut b = World::blank(0, 0).expect("blank");
                        a.copy_from(&other);
                        b.copy_from(&other);
                        let armed = gx_alloc::check::arm();
                        a.copy_from(&src);
                        b.fork_from(&src);
                        assert_eq!(armed.disarm(), 0, "a fork allocates nothing");
                        same(&a, &b, "after the fork");
                        let mut keeps = [Event::ZERO; 4];
                        let (mut da, mut db) = (d0, d0);
                        for step in 0..30u32 {
                            let h = (step % 5 == seed % 5).then(|| {
                                (
                                    open_mark::<Undo, (), St>(&mut *a.g, &()).expect("mark"),
                                    open_mark::<Undo, (), St>(&mut *b.g, &()).expect("mark"),
                                )
                            });
                            let (Some(na), Some(nb)) =
                                (walk(&mut a, da, 1, seed + step), walk(&mut b, db, 1, seed + step))
                            else {
                                same(&a, &b, "at the game's end");
                                break;
                            };
                            same(&a, &b, "after a decision");
                            (da, db) = (na, nb);
                            if let Some((ha, hb)) = h {
                                rollback::<Undo, (), St>(&mut a.g, &mut a.d, &mut (), ha, &mut keeps, &[])
                                    .expect("rollback");
                                rollback::<Undo, (), St>(&mut b.g, &mut b.d, &mut (), hb, &mut keeps, &[])
                                    .expect("rollback");
                                same(&a, &b, "after a rollback");
                                da = match a.step::<Undo>().expect("re-pose") {
                                    Outcome::Decision(x) => x,
                                    _ => break,
                                };
                                db = match b.step::<Undo>().expect("re-pose") {
                                    Outcome::Decision(x) => x,
                                    _ => break,
                                };
                                same(&a, &b, "after a re-pose");
                            }
                        }
                    }
                }
            }
        }
    };
}

check!(n4);
check!(n8);

#[test]
fn a_fork_then_events_equals_a_copy_then_events() {
    n4::run();
    n8::run();
}
