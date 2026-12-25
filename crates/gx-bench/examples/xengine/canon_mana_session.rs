//! The test session of the mana window tests (`canon_mana_tests.rs` holds the book).

use super::*;

pub(super) fn build_session<'a, P: Program>(
    g: &'a mut St,
    d: &'a mut Dv,
    x: &'a mut Scratch,
    book: &'a P,
    record_trace: bool,
    start: StartGame,
    refs: RefTable,
) -> CanonSession<'a, P> {
    let pols = (0..4)
        .map(|s| SeatPolicy::new(CanonKind::Fixed, 42, s as u8))
        .collect();
    CanonSession {
        g,
        d,
        x,
        book,
        rng: CountingRng::new(42),
        policy: CanonKind::Fixed,
        seats: 4,
        seed: 42,
        pols,
        refs,
        start,
        facts: None,
        mulligans: [0; MAX_SEATS],
        views: ViewBuffers::default(),
        sync_proj: ProjBuffers::default(),
        cands: Vec::new(),
        atk_rows: Vec::new(),
        atk_chosen: Vec::new(),
        blk_rows: Vec::new(),
        divide_plan: Vec::new(),
        shield_plan: Vec::new(),
        combat_plans: Vec::new(),
        trig_rows: Vec::new(),
        kick: Default::default(),
        gave: Default::default(),
        alt: Default::default(),
        commanders: [0; MAX_SEATS],
        k: 0,
        canon: 0,
        native: 0,
        elided: 0,
        lands: 0,
        casts: 0,
        attackers: 0,
        stopped: false,
        stalled: false,
        chance_noted: false,
        rng_seen: [0; 32],
        used_mana: Vec::new(),
        mana_plan: ManaPlan::empty(),
        pay: PayLog::new(false),
        last_answer: None,
        fallback_answer: None,
        follow: FollowLog::new(false, PayScript::default()),
        ls: LsLog::new(false, Script::default()),
        opts: Vec::new(),
        out: TraceOut::new(0, record_trace, false),
        kinds: None,
    }
}

mod plan_offset_tests {
    use super::super::super::plan_offset;
    use gx_core::control::FrameKind;

    #[test]
    fn plan_offset_covers_every_mana_window_frame() {
        for k in [
            FrameKind::Cast,
            FrameKind::Activate,
            FrameKind::DeclareAttackers,
            FrameKind::DeclareBlockers,
        ] {
            assert!(plan_offset(k).is_some(), "{k:?}");
        }
        assert_eq!(plan_offset(FrameKind::Choose), None);
    }
}
