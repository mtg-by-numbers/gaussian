//! A declined commander return in cleanup, the autopay option and a seat that
//! concedes at its commander offer (CR 514.3a, 704.3, 903.9a): the tail of
//! `commander_rules.rs`, sharing its harness.

use super::*;

/// CR 514.3a, 704.3, 903.9a: a cleanup whose
/// 514.3a check offers a commander's return, declined, performed no
/// state-based action: no priority in that cleanup and no second cleanup.
/// The commander leaves during the cleanup discard, so the first check that
/// sees it is the cleanup's.
#[test]
fn a_declined_return_in_cleanup_gives_no_priority() {
    let (mut w, d) = W::new(10);
    let o = w.apply(&d, 0);
    let armed = gx_alloc::check::arm();
    // Pass to the first cleanup discard (a hand of eight after a draw).
    let o = w.until(o, |w, d| {
        d.kind == DecisionKind::Choose
            && w.g.turn_plan.cursor == step::id::CLEANUP
            && w.posing(d) == Some(FrameKind::Choose)
    });
    let dis = decision(o);
    armed.disarm();
    let c = w.commander(dis.seat, zone::battlefield(n4::N), 0);
    let gone = w.move_to(c, zone::exile(n4::N), Cause::Exile);
    let armed = gx_alloc::check::arm();
    let offer = decision(w.apply(&dis, 0));
    assert_eq!(w.posing(&offer), Some(FrameKind::Sba), "the 903.9a offer");
    let turn = w.g.turn_plan.turn_no;
    let next = decision(w.apply(&offer, 0));
    assert_eq!(armed.disarm(), 0);
    assert!(
        w.g.turn_plan.turn_no != turn || w.g.turn_plan.cursor != step::id::CLEANUP,
        "{:?} in the same cleanup",
        next.kind
    );
    assert_eq!(w.g.slots[gone.slot as usize].zone, zone::exile(n4::N));
}

/// 05 "Automatic payment": the game option holds
/// in a Commander game too; `start_with` passes it to `GameSetup`.
#[test]
fn commander_game_keeps_the_autopay_option() {
    for on in [false, true] {
        let mut w = W {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Box::new(Log {
                ev: [Event::ZERO; 8192],
                n: 0,
            }),
            next: 500,
        };
        let decks: [&[u16]; 4] = [&DECK; 4];
        let cmdrs: [&[u16]; 4] = [&[401], &[402], &[404], &[405]];
        w.with(|cx| {
            let setup = Setup {
                decks: &decks,
                life: 40,
                format: 0,
            };
            let opt = gx_core::control::game::Options { autopay: on };
            gx_core::control::commander::start_with(cx, &setup, &cmdrs, opt).unwrap()
        });
        assert_eq!(
            gx_core::control::cast::autopay::autopay_on(&mut *w.g),
            on,
            "autopay {on}"
        );
    }
}

/// CR 800.4a, 800.4d, 903.9a (fx-turn3 "Not done" 5, fx-turn4 item 7): the
/// seat that owns a commander offered its return at the next check concedes
/// while the `Sba` frame holds that `Choose`. The offer is withdrawn: the
/// departed seat is asked nothing more, its commander (an object it owns)
/// ceases to exist rather than going to the command zone, no `ZoneMove` to
/// the command zone is logged, and the game goes on with the seats left.
#[test]
fn a_seat_that_concedes_at_its_commander_offer_is_asked_nothing() {
    let (mut w, _) = W::new(8);
    let c = w.commander(1, zone::battlefield(n4::N), 0);
    w.em(Event::new(K::MarkDamage, 0).with_a(c.to_u32()).with_c(2));
    let offer = w.next_sba_choice().expect("the 903.9a offer");
    assert_eq!((offer.kind, offer.seat), (DecisionKind::Choose, 1));
    assert_eq!(w.posing(&offer), Some(FrameKind::Sba));
    let from = w.log.n;
    let armed = gx_alloc::check::arm();
    let alive = w.with(|cx| game::leave(cx, 1 << 1).unwrap());
    assert!(alive, "three seats are left");
    assert_eq!(w.left() & 0b10, 0b10, "seat 1 has left");
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &BOOK, &mut *w.x);
    let o = step::<Full, Log, St, StoreRng>(&mut w.g, &mut w.d, &mut *w.log, &mut env);
    assert_eq!(armed.disarm(), 0);
    let next = decision(o.expect("the game goes on after the departure"));
    assert_ne!(next.answerer, 1, "the departed seat is asked nothing");
    assert_ne!(next.seat, 1);
    assert_ne!(
        w.posing(&next),
        Some(FrameKind::Sba),
        "the withdrawn offer is not posed again"
    );
    let to_command = w.log.ev[from..w.log.n.min(8192)].iter().any(|e| {
        e.event_kind() == Some(K::ZoneMove) && e.c() & 0xFF == u32::from(zone::command(n4::N))
    });
    assert!(
        !to_command,
        "no move to the command zone after the departure"
    );
    assert_ne!(
        w.g.slots[c.slot as usize].zone,
        zone::command(n4::N),
        "its commander did not return"
    );
    assert!(
        gx_state::store::resolve(w.g.regions().slots, c).is_none(),
        "an object the departed seat owns has ceased to exist"
    );
}
