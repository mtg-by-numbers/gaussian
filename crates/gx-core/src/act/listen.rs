//! The no-listener tests of `act` (03 "No listener"; P6): whether no
//! replacement or trigger entry can hear a batch, known from the indexes as
//! they stand, without a refresh.

use gx_state::event::Event;
use gx_state::event::emit::kind_of;
use gx_view::derive::{Buffer, Source, ViewId};

/// Whether no replacement entry can hear `rows`, known without a refresh:
/// no row writes a facet a listener or combatant reads ([`Event::may_write`]
/// is empty or `SEAT_MARKS`, which only `sba_cand` reads, so a batch of casts
/// or of the state-based pass's bookkeeping qualifies, and one that moves
/// permanents, damages or changes a step does not, and pays one test), and
/// [`gx_view::repl_index::may_hear`] holds none of their kinds. `false`
/// means only "ask the index".
#[inline(always)]
pub(super) fn unlistened<G: Source + ?Sized, D: Buffer + ?Sized>(
    g: &G,
    d: &mut D,
    prog: &dyn gx_view::derive::Program,
    rows: &[Event],
) -> bool {
    if rows
        .iter()
        .any(|e| e.may_write() & !gx_state::event::facet::SEAT_MARKS != 0)
    {
        return false;
    }
    gx_view::repl_index::may_hear(g, d, prog).is_some_and(|k| {
        rows.iter()
            .all(|e| kind_of(e.kind).is_none_or(|e| k & e.mask() == 0))
    })
}

/// Store facets `trig_index` reads through its closure (`ce`, `chars`, the
/// index itself): an event that writes none of them leaves a fresh index
/// fresh (06 "Incremental behaviour").
const TRIG_READS: gx_state::event::facet::FacetSet =
    ViewId::Ce.spec().inputs() | ViewId::Chars.spec().inputs() | ViewId::TrigIndex.spec().inputs();

// The closure `TRIG_READS` names is the whole of `trig_index`'s (D4 order).
const _: () = assert!(
    gx_view::derive::closure(ViewId::TrigIndex)
        == ViewId::Ce.bit() | ViewId::Chars.bit() | ViewId::TrigIndex.bit()
);

/// Whether no trigger entry can hear `rows` (03 "Event batches", "No
/// listener"; P6): either no row writes a facet the index reads (`TRIG_READS`)
/// and [`gx_view::trig_index::may_hear`] holds none of their kinds (so phase 2
/// matches nothing and after phase 3 the index keeps the same mask), or the
/// only `TRIG_READS` facets any row writes are in [`STATUS`] (`Tap`, `Untap`,
/// combat/stack status) while the full `trig_index` closure (`ce`, `chars`,
/// `trig_index`) is fresh by mask (so `ce` is current with no live dynamic
/// static condition `DYN` and `chars` has no unconsumed change), `ce` has no
/// status-scoped static (`!ce::status_scoped`), `!prog.has_ascend()`, and the
/// current `trig_index` kind mask holds none of the rows' kinds (mirroring
/// [`after_unheard`]'s proof: phase 3 leaves `ce` unchanged, `chars` would only
/// patch status without moving any ability/grant/copy field, and `trig_index`
/// would stay quiet with the same kind mask). Replacements were settled in
/// phase 1.
pub(super) fn unheard<G: Source + ?Sized, D: Buffer + ?Sized>(
    g: &G,
    d: &mut D,
    prog: &dyn gx_view::derive::Program,
    rows: &[Event],
) -> bool {
    let writes = rows.iter().fold(0, |m, e| m | e.may_write());
    if writes & TRIG_READS != 0 {
        if writes & TRIG_READS & !STATUS != 0
            || prog.has_ascend()
            || !gx_view::derive::fresh_by_mask(&*d, ViewId::TrigIndex)
            || gx_view::ce::status_scoped(&d.view())
        {
            return false;
        }
        let Ok(idx) = gx_view::trig_index::read(&*d) else {
            return false;
        };
        let kinds = idx.kinds();
        return rows
            .iter()
            .all(|e| kind_of(e.kind).is_some_and(|k| kinds & k.mask() == 0));
    }
    let Some(kinds) = gx_view::trig_index::may_hear(g, d, prog) else {
        return false;
    };
    rows.iter()
        .all(|e| kind_of(e.kind).is_some_and(|k| kinds & k.mask() == 0))
}

/// Slot facets `chars` refreshes by a status patch alone, never a walk (no
/// layer, `ce` filter or other slot reads them; gx-view `chars::patch`'s
/// `STATUS_ONLY`), unless `ce` says a static reads them (`STATUS_SCOPE`).
const STATUS: gx_state::event::facet::FacetSet = gx_state::event::facet::TAPPED
    | gx_state::event::facet::COMBAT
    | gx_state::event::facet::CONTROL_SINCE
    | gx_state::event::facet::STACK;

// Neither `ce` nor `trig_index` stamps any `STATUS` facet directly, so a
// `STATUS`-only batch with `!DYN` and `!status_scoped` leaves both quiet.
const _: () = assert!(ViewId::Ce.spec().inputs() & STATUS == 0);
const _: () = assert!(ViewId::TrigIndex.spec().inputs() & STATUS == 0);

/// Whether phase 4 matches nothing with no pull (03 "No listener"; owner
/// decision 12-05): a pull now would leave `trig_index`'s bytes as phase 2
/// pulled them, and their kind mask holds no row's kind.
///
/// `fresh`: phase 2's pull left the index and its closure (`ce`, `chars`)
/// fresh by the mask, so no dynamic static condition is live; nothing but
/// the rows has been written since (the caller's test: no LKI snapshot, no
/// phase-2 match pended, no ascend grant). Then if no row writes a facet of
/// the closure outside [`STATUS`] and `ce` (still fresh: it reads none of
/// them) has no status-scoped static, a refresh finds `ce` unchanged, patches
/// the status of each written `chars` slot (no ability, grant or copy field
/// moves, so no slot is owed to the index) and the index refresh is quiet:
/// no delayed record moved and no slot input is dirty or owed. `collect`
/// would then see the same kind mask and find no candidate for any row.
pub(super) fn after_unheard<D: Buffer + ?Sized>(d: &D, rows: &[Event], fresh: bool) -> bool {
    if !fresh
        || rows
            .iter()
            .any(|e| e.may_write() & TRIG_READS & !STATUS != 0)
    {
        return false;
    }
    if gx_view::ce::status_scoped(&d.view()) {
        return false;
    }
    let Ok(idx) = gx_view::trig_index::read(d) else {
        return false;
    };
    let kinds = idx.kinds();
    rows.iter()
        .all(|e| kind_of(e.kind).is_none_or(|k| kinds & k.mask() == 0))
}

#[cfg(test)]
mod tests {
    use super::super::observe::{NoObserve, Observe, Recorder};
    use super::super::{act, tally};
    use super::*;
    use gx_prog::filter::{Clause, Filter, patch, sig, status as fstatus};
    use gx_prog::op::d02_ir_program_filters::Op as Instr;
    use gx_prog::spell::{On, Spell, Trigger, seat};
    use gx_state::event::{EmitStore, Event, EventKind as K, emit};
    use gx_state::journal::NoJournal;
    use gx_state::scratch::n2::Scratch;
    use gx_state::store::{ObjRef, n2};
    use gx_state::zone::{self, Cause, Pos, pack_dest, status};
    use gx_view::ce::part::features::Features;
    use gx_view::ce::part::{
        Face, Filter as PartFilter, Op, Part, Program, Static, layer, static_cond,
    };
    use gx_view::derive::{PullCx, Work};

    const CARD_LAND: u16 = 10;
    const CARD_TAP_WATCHER: u16 = 11;
    const CARD_STATUS_GRANT: u16 = 12;
    const CARD_DYN_UNTAPPED: u16 = 13;

    const ROUTINE_WATCH_TAP: u16 = 20;
    const ROUTINE_GRANT_TAP: u16 = 21;
    const ROUTINE_STATUS_STATIC: u16 = 22;
    const ROUTINE_DYN_STATIC: u16 = 23;

    const RET_OPS: [Instr; 1] = [Instr::ZERO];

    const STATUS_STATIC: [Static; 1] = [Static {
        routine: ROUTINE_STATUS_STATIC,
        parts: 1,
        zones: 0,
    }];

    const DYN_STATIC: [Static; 1] = [Static {
        routine: ROUTINE_DYN_STATIC,
        parts: 1,
        zones: 0,
    }];

    fn tapped_filter() -> Filter {
        let bit = 1u128 << (sig::STATUS + fstatus::TAPPED);
        let mut f = Filter::ANY;
        f.clauses[0] = Clause {
            mask: bit,
            want: bit,
            patch: patch::NONE,
        };
        f.n = 1;
        f.with_reads()
    }

    fn tap_trigger(routine: u16) -> Trigger<'static> {
        Trigger {
            on: On::Tapped,
            seat: seat::ANY,
            this: 0,
            filter: Filter::ANY,
            effect: Spell {
                routine,
                ops: &RET_OPS,
                ..Spell::EMPTY
            },
        }
    }

    struct TestProg {
        tapped: Filter,
        watch: Trigger<'static>,
        granted: Trigger<'static>,
    }

    impl TestProg {
        fn new() -> Self {
            Self {
                tapped: tapped_filter(),
                watch: tap_trigger(ROUTINE_WATCH_TAP),
                granted: tap_trigger(ROUTINE_GRANT_TAP),
            }
        }
    }

    impl Program for TestProg {
        fn features(&self) -> Features {
            Features {
                triggers: true,
                ..Features::NONE
            }
        }
        fn face(&self, card: u16, _face: u8) -> Face {
            let types = if card == CARD_LAND {
                gx_prog::subtype_kinds::ty::LAND
            } else {
                gx_prog::subtype_kinds::ty::ENCHANTMENT
            };
            Face {
                types,
                ..Face::default()
            }
        }
        fn statics(&self, card: u16, _face: u8) -> &[Static] {
            match card {
                CARD_STATUS_GRANT => &STATUS_STATIC,
                CARD_DYN_UNTAPPED => &DYN_STATIC,
                _ => &[],
            }
        }
        fn static_cond(&self, card: u16, _face: u8, _idx: u8) -> u8 {
            if card == CARD_DYN_UNTAPPED {
                static_cond::SOURCE_UNTAPPED
            } else {
                static_cond::NONE
            }
        }
        fn has_static_conds(&self) -> bool {
            true
        }
        fn has_part_filters(&self) -> bool {
            true
        }
        fn part(&self, routine: u16, part: u8) -> Option<Part> {
            if part != 0 {
                return None;
            }
            match routine {
                ROUTINE_STATUS_STATIC => Some(Part {
                    layer: layer::L6,
                    op: Op::GrantTrigger,
                    arg: u64::from(ROUTINE_GRANT_TAP),
                    ext: 0,
                    p: 0,
                    t: 0,
                    from_regs: false,
                    cda: false,
                    filter: PartFilter::default(),
                }),
                ROUTINE_DYN_STATIC => Some(Part {
                    layer: layer::L6,
                    op: Op::AddKeywords,
                    arg: gx_view::chars::kw::HASTE,
                    ext: 0,
                    p: 0,
                    t: 0,
                    from_regs: false,
                    cda: false,
                    filter: PartFilter::default(),
                }),
                _ => None,
            }
        }
        fn part_filter(&self, routine: u16, part: u8) -> Option<&Filter> {
            (routine == ROUTINE_STATUS_STATIC && part == 0).then_some(&self.tapped)
        }
        fn trigger(&self, card: u16, _face: u8, idx: u8) -> Option<Trigger<'_>> {
            (card == CARD_TAP_WATCHER && idx == 0).then_some(self.watch)
        }
        fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
            match routine {
                ROUTINE_WATCH_TAP => Some(self.watch),
                ROUTINE_GRANT_TAP => Some(self.granted),
                _ => None,
            }
        }
    }

    fn put_on_battlefield(g: &mut n2::Store, d: &mut n2::Derived, card: u16, seat: u8) -> ObjRef {
        let slot = g.alloc_slot().expect("slot");
        let obj = ObjRef {
            slot,
            incarnation: 0,
        };
        let bf = zone::battlefield(2);
        let ev = Event::zone_move(1, obj.to_u32(), pack_dest(bf, Pos::Bottom), Cause::Create)
            .with_seat(seat)
            .with_b(u32::from(card));
        emit::<NoJournal, (), n2::Store>(g, d, &mut (), &ev, &[]).expect("enter");
        let inc = g.regions().slots[usize::from(slot)].incarnation;
        ObjRef {
            slot,
            incarnation: inc,
        }
    }

    fn live_pending(g: &mut n2::Store) -> usize {
        let r = g.regions();
        (0..r.pending.len())
            .filter(|&i| r.pending_free[i / 32] & (1 << (i % 32)) == 0)
            .count()
    }

    #[test]
    fn plain_land_tap_takes_unheard_quiet_path() {
        let prog = TestProg::new();
        let mut g = n2::Store::EMPTY;
        let mut d = n2::Derived::ZERO;
        let mut sc = Scratch::ZERO;
        let land1 = put_on_battlefield(&mut g, &mut d, CARD_LAND, 0);
        let land2 = put_on_battlefield(&mut g, &mut d, CARD_LAND, 0);

        let mut pcx = PullCx {
            prog: &prog,
            work: Work::work(&mut sc),
        };
        pcx.pull(&g, &mut d, ViewId::TrigIndex).expect("pull");
        let trig_gen_before = gx_view::derive::view_generation(&d, ViewId::TrigIndex);

        let tap1 = [Event::tap(0, land1.to_u32())];
        assert!(
            unheard(&g, &mut d, &prog, &tap1),
            "plain land tap must take the unheard quiet fast path"
        );
        act::<NoJournal, (), n2::Store>(&mut g, &mut d, &mut (), &mut pcx, &tap1, &[], &[])
            .expect("tap1");
        assert_ne!(
            g.regions().slots[usize::from(land1.slot)].status & status::TAPPED,
            0
        );
        assert_eq!(live_pending(&mut g), 0);
        assert_eq!(
            gx_view::derive::view_generation(&d, ViewId::TrigIndex),
            trig_gen_before,
            "quiet path must not pull or rebuild TrigIndex"
        );

        // Consecutive tap after `activate::pay`'s `Chars` pull still takes the fast path.
        pcx.pull(&g, &mut d, ViewId::Chars).expect("pull chars");
        let tap2 = [Event::tap(0, land2.to_u32())];
        assert!(
            unheard(&g, &mut d, &prog, &tap2),
            "second land tap after Chars pull must also take unheard quiet path"
        );
        act::<NoJournal, (), n2::Store>(&mut g, &mut d, &mut (), &mut pcx, &tap2, &[], &[])
            .expect("tap2");
        assert_ne!(
            g.regions().slots[usize::from(land2.slot)].status & status::TAPPED,
            0
        );
        assert_eq!(live_pending(&mut g), 0);
    }

    #[test]
    fn tap_trigger_disables_unheard_and_fires() {
        let prog = TestProg::new();
        let mut g = n2::Store::EMPTY;
        let mut d = n2::Derived::ZERO;
        let mut sc = Scratch::ZERO;
        let land = put_on_battlefield(&mut g, &mut d, CARD_LAND, 0);
        let _watcher = put_on_battlefield(&mut g, &mut d, CARD_TAP_WATCHER, 0);

        let mut pcx = PullCx {
            prog: &prog,
            work: Work::work(&mut sc),
        };
        pcx.pull(&g, &mut d, ViewId::TrigIndex).expect("pull");

        let tap = [Event::tap(0, land.to_u32())];
        assert!(
            !unheard(&g, &mut d, &prog, &tap),
            "present tap trigger must disable unheard"
        );
        act::<NoJournal, (), n2::Store>(&mut g, &mut d, &mut (), &mut pcx, &tap, &[], &[])
            .expect("tap");
        assert_eq!(live_pending(&mut g), 1, "tap trigger must pend");
    }

    #[test]
    fn status_scoped_ce_disables_unheard_and_fires_granted_trigger() {
        let prog = TestProg::new();
        let mut g = n2::Store::EMPTY;
        let mut d = n2::Derived::ZERO;
        let mut sc = Scratch::ZERO;
        let land = put_on_battlefield(&mut g, &mut d, CARD_LAND, 0);
        let _grant = put_on_battlefield(&mut g, &mut d, CARD_STATUS_GRANT, 0);

        let mut pcx = PullCx {
            prog: &prog,
            work: Work::work(&mut sc),
        };
        pcx.pull(&g, &mut d, ViewId::TrigIndex).expect("pull");
        assert!(
            gx_view::ce::status_scoped(&d.view()),
            "static filtering on TAPPED must set STATUS_SCOPE"
        );

        let tap = [Event::tap(0, land.to_u32())];
        assert!(
            !unheard(&g, &mut d, &prog, &tap),
            "status-scoped CE must disable unheard"
        );
        act::<NoJournal, (), n2::Store>(&mut g, &mut d, &mut (), &mut pcx, &tap, &[], &[])
            .expect("tap");
        assert_eq!(
            live_pending(&mut g),
            1,
            "granted tap trigger from status-scoped CE must fire in phase 4"
        );
    }

    #[test]
    fn dynamic_source_untapped_disables_unheard() {
        let prog = TestProg::new();
        let mut g = n2::Store::EMPTY;
        let mut d = n2::Derived::ZERO;
        let mut sc = Scratch::ZERO;
        let land = put_on_battlefield(&mut g, &mut d, CARD_LAND, 0);
        let _dyn_perm = put_on_battlefield(&mut g, &mut d, CARD_DYN_UNTAPPED, 0);

        let mut pcx = PullCx {
            prog: &prog,
            work: Work::work(&mut sc),
        };
        pcx.pull(&g, &mut d, ViewId::TrigIndex).expect("pull");
        assert_ne!(
            d.fresh_mask() & gx_view::derive::DYN,
            0,
            "SOURCE_UNTAPPED static must set DYN"
        );

        let tap = [Event::tap(0, land.to_u32())];
        assert!(
            !unheard(&g, &mut d, &prog, &tap),
            "live dynamic static condition must disable unheard"
        );
    }

    #[test]
    fn tally_gate_and_observe_enabled() {
        assert!(!tally::may_tally(&[Event::tap(0, 1)]));
        assert!(!tally::may_tally(&[Event::untap(0, 1)]));
        assert!(!tally::may_tally(&[Event::new(K::AddMana, 0)]));
        assert!(!tally::may_tally(&[Event::new(K::StepBegin, 0)]));
        assert!(!tally::may_tally(&[Event::new(K::GainLife, 0)]));
        assert!(!tally::may_tally(&[Event::new(K::DeclareAttacker, 0)]));

        assert!(tally::may_tally(&[Event::new(K::ZoneMove, 0)]));
        assert!(tally::may_tally(&[Event::new(K::CastCommitted, 0)]));
        assert!(tally::may_tally(&[Event::new(K::LinkSet, 0)]));
        assert!(tally::may_tally(&[Event::new(K::DamageDealt, 0)]));

        assert!(!NoObserve.enabled());
        assert!(Recorder::EMPTY.enabled());
    }
}
