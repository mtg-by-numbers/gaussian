//! "Can't be blocked by ..." (CR 509.1b) is a combat check, not a `chars`
//! rule bit: the declare-blockers frame collects it from the battlefield once
//! per declaration, so a source that is not on the battlefield, or is phased
//! out (CR 702.26b), restricts nothing. Four seats; every engine call runs
//! armed with zero allocations.

gx_alloc::install!();

mod combat_support;
use combat_support::*;
use gx_state::zone::status;

/// CR 509.1b: a source's check forbids the small blocker and leaves the big
/// one, and a source phased out at the declaration forbids nothing.
#[test]
fn a_phased_out_source_forbids_no_block() {
    let mut w = W::new(71);
    let a = w.active();
    let def = next_seat(a);
    let veil = w.create(VEIL, a);
    let beast = w.create(BEAR, a);
    let small = w.create(BEAR, def);
    let big = w.create(TOWERING_OX, def);
    // CR 702.26b: a phased-out permanent is treated as though it does not
    // exist, so its static is not collected at all.
    w.g.slots[usize::from(veil.slot)].status |= status::PHASED_OUT;
    let o = w.declare_attackers(&[(beast, def)]);
    let Outcome::Decision(d) = w.until(o, |_, d| d.kind == DecisionKind::DeclareBlockers) else {
        panic!("expected declare blockers");
    };
    let codes = w.codes(&d);
    assert!(codes.contains(&w.block_code(small, beast)));
    assert!(codes.contains(&w.block_code(big, beast)));
}

/// CR 509.1b: with the source phased in, the 2/2 blocker is not offered and
/// the 3/3 is.
#[test]
fn a_phased_in_source_forbids_the_blockers_it_names() {
    let mut w = W::new(72);
    let a = w.active();
    let def = next_seat(a);
    let _veil = w.create(VEIL, a);
    let beast = w.create(BEAR, a);
    let small = w.create(BEAR, def);
    let big = w.create(TOWERING_OX, def);
    let o = w.declare_attackers(&[(beast, def)]);
    let Outcome::Decision(d) = w.until(o, |_, d| d.kind == DecisionKind::DeclareBlockers) else {
        panic!("expected declare blockers");
    };
    let codes = w.codes(&d);
    assert!(!codes.contains(&w.block_code(small, beast)));
    assert!(codes.contains(&w.block_code(big, beast)));
}

/// CR 509.1b, 303.4, 301.5, 700.9: a blocker is read with what is attached to it.
/// "Enchanted" forbids the one with an Aura, "equipped" the one with an
/// Equipment, "modified" both (each is its controller's); a bare one may block.
#[test]
fn a_check_on_blockers_reads_what_is_attached_to_them() {
    for (veil, aura_blocks, blade_blocks) in [
        (VEIL_ENCHANTED, false, true),
        (VEIL_EQUIPPED, true, false),
        (VEIL_MODIFIED, false, false),
    ] {
        let mut w = W::new(73);
        let a = w.active();
        let def = next_seat(a);
        w.create(veil, a);
        let beast = w.create(BEAR, a);
        let hosts = [(); 3].map(|()| w.create(BEAR, def));
        for (card, host) in [(PLAIN_AURA, hosts[0]), (PLAIN_BLADE, hosts[1])] {
            let x = w.create(card, def);
            w.attach(x, host);
        }
        let o = w.declare_attackers(&[(beast, def)]);
        let Outcome::Decision(d) = w.until(o, |_, d| d.kind == DecisionKind::DeclareBlockers)
        else {
            panic!("expected declare blockers");
        };
        let codes = w.codes(&d);
        let may = hosts.map(|h| codes.contains(&w.block_code(h, beast)));
        assert_eq!(may, [aura_blocks, blade_blocks, true], "check source {veil}");
    }
}
