//! A redirected entry puts no counters (w10-enter; docs/hld/07-replacement.md "Algorithms";
//! CR 614.12, 122.6, 614.1c, 111.7; issue #693): a creature or token that an optional replacement
//! exiles instead of letting it enter gets no counters and no counter row. Four seats; every engine
//! call runs armed and allocates nothing.

#![allow(dead_code)]

gx_alloc::install!();

include!("w10_enter_support/world.rs");

// ---- 614.12, 122.6: a redirected entry puts no counters (issue #693) ----

/// "Stub May Exile Entering" (`stub::MAY_EXILE_ENTERING`): "if a creature
/// would enter, exile it instead" (optional; beside `GRUB`'s own entry
/// candidate under CR 616.1e, choice 0 applies exile, 1 applies `GRUB`'s own
/// entry, and 2 declines exile).
fn exile_holder(w: &mut W, d0: &Decision) -> u8 {
    let holder = (d0.seat + 2) % 4;
    w.put(stub::MAY_EXILE_ENTERING, holder, zone::battlefield(n4::N));
    holder
}

/// The count of +1/+1 counters on the object in `slot`.
fn plus_ones(w: &W, slot: u16) -> u32 {
    gx_view::sba_cand::counters_in(
        &w.g.counter_spill,
        &w.g.slots[usize::from(slot)],
        counter::PLUS_ONE,
    )
}

/// Casts "Stub Banded Grub" with the exile replacement in play, answers
/// its choice with `pick`, resolves, and returns (world, the grub, the log
/// position before the cast).
fn cast_grub_under_exile(pick: u16) -> (W, ObjRef, usize) {
    let (mut w, d0) = W::new(3);
    exile_holder(&mut w, &d0);
    for s in 0..4 {
        w.put(GRUB, s, zone::hand(usize::from(s)));
        w.add_mana(s, 2);
    }
    let d = decision(w.apply(&d0, 0));
    let caster = d.seat;
    let grub = w
        .with(|cx| {
            let r = cx.g.regions();
            zone::segment(r.order, r.zones, r.index, zone::hand(usize::from(caster)))
                .iter()
                .copied()
                .find(|&s| r.slots[usize::from(s)].card == GRUB)
        })
        .expect("the caster holds a grub");
    let at = w.log.1;
    let o = cast(&mut w, &d, grub, None);
    let o = w.until(o, |w, d| w.posing(d) == Some(FrameKind::Replace));
    let choice = decision(o);
    let o = w.apply(&choice, pick);
    resolve_fully(&mut w, o);
    let obj = w.g.obj(grub).unwrap();
    (w, obj, at)
}

/// CR 614.12, 122.6, 614.1c: "Stub Banded Grub" would enter with two +1/+1
/// counters, but the chosen replacement exiles it instead: it ends in
/// exile, no `AddCounters` row is applied and no counter is on the card.
#[test]
fn a_creature_exiled_instead_of_entering_gets_no_counters() {
    let (w, grub, at) = cast_grub_under_exile(0);
    assert_eq!(w.g.slots[usize::from(grub.slot)].zone, zone::exile(n4::N));
    assert!(w.counter_rows(at).is_empty(), "no counter row applied");
    assert_eq!(
        plus_ones(&w, grub.slot),
        0,
        "no counters on the exiled card"
    );
}

/// CR 614.12, 122.6: the same cast with the replacement declined enters
/// with its two counters, as before.
#[test]
fn a_declined_exile_leaves_the_entry_counters_alone() {
    let (mut w, grub, at) = cast_grub_under_exile(2);
    assert!(w.on_battlefield(grub.slot));
    assert_eq!(w.counter_rows(at).len(), 1);
    assert_eq!(plus_ones(&w, grub.slot), 2);
    assert_eq!(w.pt(grub.slot), (4, 4));
}

/// CR 614.12, 122.6, 111.7: a token that would enter with counters and is
/// exiled instead is never made, and no counter row is applied; the row is
/// dropped, not held. Rolling the whole batch back restores the store byte
/// for byte (D6).
#[test]
fn a_token_exiled_instead_of_entering_has_no_counter_row() {
    let (mut w, d0) = W::new(17);
    exile_holder(&mut w, &d0);
    let slot = w.next;
    w.next += 1;
    let before = (w.g.slots[usize::from(slot)], w.g.counter_spill);
    let h = open_mark::<Full, Log, St>(&mut w.g, &w.log).unwrap();
    let at = w.log.1;
    let to = pack_dest(zone::battlefield(n4::N), Pos::Top);
    let mv =
        Event::zone_move(0, u32::from(slot), to, Cause::Create).with_b(u32::from(GRUB) | 1 << 24);
    assert!(matches!(w.act(&[mv]), Acted::Suspended { .. }));
    let o = w.step();
    let choice = decision(o);
    w.apply(&choice, 0);
    assert!(w.counter_rows(at).is_empty(), "no counter row applied");
    assert_eq!(plus_ones(&w, slot), 0);
    assert!(!w.on_battlefield(slot), "no token entered");
    let mut keeps = [Event::ZERO; 4];
    let armed = gx_alloc::check::arm();
    rollback::<Full, Log, St>(&mut w.g, &mut w.d, &mut w.log, h, &mut keeps, &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert_eq!((w.g.slots[usize::from(slot)], w.g.counter_spill), before);
}
