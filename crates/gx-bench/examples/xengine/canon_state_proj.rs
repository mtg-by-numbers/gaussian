//! `ProjBuffers`: the canonical sync-point projection captured from the
//! store (`canon_state.rs`), with the game-over rule of CR 800.4a: a
//! departure that ends the game keeps the leavers' objects in the store (#468,
//! D-TC2-468), but no projection list names an object a left seat owns.

use core::mem::offset_of;

use gx_bench::transition::n4::St;
use gx_core::control::GAME_OVER_FLAG;
use gx_oracle::canon::{
    BattlefieldEntry, MAX_SEATS, Projection, REF_NONE, SeatProjection, fnv1a64, seat_ref,
};
use gx_oracle::trace::PermChars;
use gx_state::event::EmitStore;
use gx_state::event::emit::{commander as cmdr, host_seat};
use gx_state::store::ObjRef;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::zone::{self, status};
use gx_view::sba_cand::counter;

use super::{RefTable, canon_step};

#[derive(Clone, Copy)]
struct SeatMeta {
    life: i32,
    lost: u8,
    poison: u8,
    hand_count: u16,
    library_count: u16,
    commander_tax: u8,
}

struct RawBfEntry {
    slot: u16,
    controller: u8,
    tapped: u8,
    damage: u16,
    plus_one: u16,
    minus_one: u16,
    loyalty: u16,
    attached: ObjRef,
}

/// Reusable buffers holding a captured canonical projection and the sorted
/// battlefield slot ids parallel to `battlefield`.
#[derive(Default)]
pub struct ProjBuffers {
    pub turn: u16,
    pub step: u8,
    pub active: u8,
    pub priority: u8,
    seat_meta: Vec<SeatMeta>,
    cmd_dmg: Vec<u16>,
    pub graveyard: Vec<u16>,
    pub exile: Vec<u16>,
    pub command: Vec<u16>,
    pub battlefield: Vec<BattlefieldEntry>,
    pub bf_slots: Vec<u16>,
    /// Layer results parallel to `battlefield`, filled by `overlay_controllers`.
    pub bf_chars: Vec<PermChars>,
    pub stack: Vec<u16>,
    gy_slots: Vec<u16>,
    ex_slots: Vec<u16>,
    cm_slots: Vec<u16>,
    raw_bf: Vec<RawBfEntry>,
    bf_pairs: Vec<(BattlefieldEntry, u16)>,
    st_slots: Vec<u16>,
}

impl ProjBuffers {
    /// Captures the store's canonical projection into `self`, optionally
    /// overriding `priority` with the answering seat (as `BotView` requires).
    pub fn capture(
        &mut self,
        g: &mut St,
        refs: &mut RefTable,
        n_seats: usize,
        priority_override: Option<u8>,
    ) {
        refs.sync_created(g);
        self.read_raw(g, n_seats, priority_override);
        self.graveyard.clear();
        for &sl in &self.gy_slots {
            if let Some(r) = refs.ref_of(g, sl) {
                self.graveyard.push(r);
            }
        }
        self.graveyard.sort_unstable();
        self.exile.clear();
        for &sl in &self.ex_slots {
            if let Some(r) = refs.ref_of(g, sl) {
                self.exile.push(r);
            }
        }
        self.exile.sort_unstable();
        self.command.clear();
        for &sl in &self.cm_slots {
            self.command.push(refs.ref_of(g, sl).unwrap_or(REF_NONE));
        }
        self.command.sort_unstable();
        self.bf_pairs.clear();
        for i in 0..self.raw_bf.len() {
            let slot = self.raw_bf[i].slot;
            let attached = self.raw_bf[i].attached;
            let Some(obj_ref) = refs.ref_of(g, slot) else {
                continue;
            };
            let attached_to = host_seat(attached.to_u32())
                .filter(|&s| usize::from(s) < n_seats)
                .map(seat_ref)
                .or_else(|| refs.ref_of_objref(g, attached))
                .unwrap_or(REF_NONE);
            let e = &self.raw_bf[i];
            self.bf_pairs.push((
                BattlefieldEntry {
                    obj_ref,
                    controller: e.controller,
                    tapped: e.tapped,
                    damage: e.damage,
                    plus_one: e.plus_one,
                    minus_one: e.minus_one,
                    loyalty: e.loyalty,
                    attached_to,
                },
                slot,
            ));
        }
        self.bf_pairs.sort_unstable_by_key(|(e, _)| e.obj_ref);
        self.battlefield.clear();
        self.bf_slots.clear();
        for &(entry, slot) in &self.bf_pairs {
            self.battlefield.push(entry);
            self.bf_slots.push(slot);
        }
        self.stack.clear();
        for &sl in &self.st_slots {
            if let Some(r) = refs.ref_of(g, sl) {
                self.stack.push(r);
            }
        }
    }

    fn read_raw(&mut self, g: &mut St, n_seats: usize, priority_override: Option<u8>) {
        let r = EmitStore::regions(g);
        let left = r.header.seat_fields[offset_of!(SeatHeader, left)];
        let flags = r.header.seat_fields[offset_of!(SeatHeader, flags)];
        // CR 800.4a, 104.2a: a departure that ends the game is `GameOver`
        // alone and the final store keeps the leavers' objects (#468,
        // D-TC2-468). The canonical projection follows the rule anyway: no
        // list names an object a left seat owns, and its hand and library
        // counts are 0. Outside game over nothing is filtered.
        let left_objs = if flags & GAME_OVER_FLAG != 0 { left } else { 0 };
        let left_owns = |slot: u16| -> bool {
            r.slots
                .get(usize::from(slot))
                .is_some_and(|sl| left_objs & (1 << sl.owner()) != 0)
        };
        // A card (not a token or a copy) no left seat owns.
        let kept = |slot: &u16| {
            r.slots[usize::from(*slot)].status & (status::TOKEN | status::COPY) == 0
                && !left_owns(*slot)
        };
        self.seat_meta.clear();
        self.cmd_dmg.clear();
        self.gy_slots.clear();
        for s in 0..n_seats {
            let seat = &r.seats[s];
            for q in 0..n_seats {
                let base = s * 2 * r.n + 2 * q;
                let d0 = r.cmd_damage.get(base).copied().unwrap_or(0);
                let d1 = r.cmd_damage.get(base + 1).copied().unwrap_or(0);
                self.cmd_dmg.push(u16::from(d0) + u16::from(d1));
            }
            let gone = left_objs & (1 << s) != 0;
            self.seat_meta.push(SeatMeta {
                life: seat.life,
                lost: u8::from(left & (1 << s) != 0),
                poison: seat.poison.min(u16::from(u8::MAX)) as u8,
                hand_count: if gone {
                    0
                } else {
                    zone::segment(r.order, r.zones, r.index, zone::hand(s)).len() as u16
                },
                library_count: if gone {
                    0
                } else {
                    zone::segment(r.order, r.zones, r.index, zone::library(s)).len() as u16
                },
                commander_tax: cmdr::casts(seat, 0).saturating_add(cmdr::casts(seat, 1)),
            });
            let gy = zone::segment(r.order, r.zones, r.index, zone::graveyard(s));
            self.gy_slots.extend(gy.iter().copied().filter(kept));
        }
        self.ex_slots.clear();
        let ex = zone::segment(r.order, r.zones, r.index, zone::exile(r.n));
        self.ex_slots.extend(ex.iter().copied().filter(kept));
        self.cm_slots.clear();
        let cm = zone::segment(r.order, r.zones, r.index, zone::command(r.n));
        self.cm_slots.extend(cm.iter().copied().filter(kept));
        self.raw_bf.clear();
        for &slot in zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n)) {
            if left_owns(slot) {
                continue;
            }
            let sl = r.slots[usize::from(slot)];
            // CR 702.26b: a phased-out permanent is treated as though it does
            // not exist, so the projection omits it (partner B does the same).
            if sl.status & status::PHASED_OUT != 0 {
                continue;
            }
            self.raw_bf.push(RawBfEntry {
                slot,
                controller: sl.controller(),
                tapped: u8::from(sl.status & status::TAPPED != 0),
                damage: sl.damage,
                plus_one: counter::counters_in(r.counter_spill, &sl, counter::PLUS_ONE)
                    .min(u32::from(u16::MAX)) as u16,
                minus_one: counter::counters_in(r.counter_spill, &sl, counter::MINUS_ONE)
                    .min(u32::from(u16::MAX)) as u16,
                loyalty: counter::counters_in(r.counter_spill, &sl, counter::LOYALTY)
                    .min(u32::from(u16::MAX)) as u16,
                attached: ObjRef::from_u32(sl.attached),
            });
        }
        self.st_slots.clear();
        for &sl in zone::segment(r.order, r.zones, r.index, zone::stack(r.n)) {
            if !left_owns(sl) {
                self.st_slots.push(sl);
            }
        }
        self.turn = r.turn_plan.turn_no.min(u32::from(u16::MAX)) as u16;
        self.step = canon_step(r.turn_plan.cursor);
        self.active = r.header.seat_fields[2];
        // At game over nobody holds priority (CR 104.2a, 104.3a): the
        // projection names the active seat, whatever seat the engine last
        // handed priority to (gx-oracle `canon` contract, "Projection").
        let game_over = flags & GAME_OVER_FLAG != 0;
        self.priority = priority_override.unwrap_or(if game_over {
            self.active
        } else {
            r.header.seat_fields[3]
        });
    }

    /// Populates `seats` with `SeatProjection` slices borrowing from `self` and
    /// returns the count written.
    pub fn seat_projs<'a>(&'a self, out: &mut [SeatProjection<'a>; MAX_SEATS]) -> usize {
        let n = self.seat_meta.len().min(MAX_SEATS);
        for (s, dst) in out.iter_mut().enumerate().take(n) {
            let m = self.seat_meta[s];
            let dmg_start = s * n;
            *dst = SeatProjection {
                life: m.life,
                lost: m.lost,
                poison: m.poison,
                hand_count: m.hand_count,
                library_count: m.library_count,
                commander_tax: m.commander_tax,
                commander_damage: &self.cmd_dmg[dmg_start..dmg_start + n],
            };
        }
        n
    }

    /// Builds a [`Projection`] borrowing from `self` and `seats`.
    pub fn as_projection<'a>(&'a self, seats: &'a [SeatProjection<'a>]) -> Projection<'a> {
        Projection {
            turn: self.turn,
            step: self.step,
            active: self.active,
            priority: self.priority,
            seats,
            graveyard: &self.graveyard,
            exile: &self.exile,
            command: &self.command,
            battlefield: &self.battlefield,
            stack: &self.stack,
        }
    }

    /// Sets synthetic seat rows directly (used by unit tests).
    #[cfg(test)]
    pub fn set_seats_for_test(&mut self, seats: &[SeatProjection<'_>]) {
        self.seat_meta.clear();
        self.cmd_dmg.clear();
        for s in seats {
            self.seat_meta.push(SeatMeta {
                life: s.life,
                lost: s.lost,
                poison: s.poison,
                hand_count: s.hand_count,
                library_count: s.library_count,
                commander_tax: s.commander_tax,
            });
            self.cmd_dmg.extend_from_slice(s.commander_damage);
        }
    }
    /// Hashes this captured projection, optionally filling `pbuf` with its raw
    /// bytes when `want_bytes` is true.
    pub fn hash_with(&self, want_bytes: bool, pbuf: &mut Vec<u8>) -> u64 {
        let mut seats = [SeatProjection {
            life: 0,
            lost: 0,
            poison: 0,
            hand_count: 0,
            library_count: 0,
            commander_tax: 0,
            commander_damage: &[],
        }; MAX_SEATS];
        let n = self.seat_projs(&mut seats);
        let proj = self.as_projection(&seats[..n]);
        if want_bytes {
            pbuf.resize(proj.byte_len(), 0);
            let written = proj.bytes(pbuf);
            pbuf.truncate(written);
            fnv1a64(pbuf)
        } else {
            proj.hash()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gx_bench::transition::n4::Dv;
    use gx_oracle::canon::seat_ref;
    use gx_state::event::emit::player_host;
    use gx_state::event::{Event, EventKind as K, emit};
    use gx_state::journal::NoJournal;
    use gx_state::zone::{Cause, Pos, pack_dest};

    fn em(g: &mut St, d: &mut Dv, ev: Event) -> ObjRef {
        emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[]).unwrap()
    }

    /// CR 701.3a, 303.4b (design-1215 #3247): a permanent attached to a player
    /// host exports `attached_to == seat_ref(seat)`, an object-hosted permanent
    /// exports its host's canonical ref, an unattached permanent exports
    /// `REF_NONE`, and an out-of-range player seat exports `REF_NONE`.
    #[test]
    fn player_host_exports_seat_ref_in_battlefield_projection() {
        let mut g = Box::new(St::EMPTY);
        let mut d = Box::new(Dv::ZERO);
        let setup = Event::new(K::GameSetup, 0).with_seat(0).with_c(4);
        em(&mut g, &mut d, setup);

        let bf = zone::battlefield(4);
        let mut objs = Vec::new();
        for i in 0..4u32 {
            let ev = Event::zone_move(0, i, pack_dest(bf, Pos::Top), Cause::Create).with_b(10 + i);
            objs.push(em(&mut g, &mut d, ev));
        }
        // Slot 0: unattached host permanent.
        // Slot 1: attached to player seat 2.
        em(
            &mut g,
            &mut d,
            Event::new(K::Attach, 0)
                .with_a(objs[1].to_u32())
                .with_b(player_host(2).to_u32()),
        );
        // Slot 2: attached to permanent slot 0.
        em(
            &mut g,
            &mut d,
            Event::new(K::Attach, 0)
                .with_a(objs[2].to_u32())
                .with_b(objs[0].to_u32()),
        );
        // Slot 3: out-of-range player host (seat 5 in a 4-seat game).
        g.slots[3].attached = player_host(5).to_u32();

        let mut refs = RefTable::new(g.slots.len());
        let mut proj = ProjBuffers::default();
        proj.capture(&mut g, &mut refs, 4, None);

        let by_slot = |sl: u16| {
            let pos = proj
                .bf_slots
                .iter()
                .position(|&s| s == sl)
                .expect("slot on battlefield");
            proj.battlefield[pos]
        };
        let host_ref = by_slot(0).obj_ref;
        assert_eq!(by_slot(0).attached_to, REF_NONE, "unattached permanent");
        assert_eq!(
            by_slot(1).attached_to,
            seat_ref(2),
            "player-hosted permanent exports seat_ref(2)"
        );
        assert_eq!(
            by_slot(2).attached_to,
            host_ref,
            "object-hosted permanent exports host's canonical ref"
        );
        assert_eq!(
            by_slot(3).attached_to,
            REF_NONE,
            "out-of-range player host exports REF_NONE"
        );
    }

    /// CR 702.26b: a phased-out permanent is treated as though it does not
    /// exist, so the sync-point projection omits it while keeping a phased-in
    /// permanent beside it, and lists it again once it phases in.
    #[test]
    fn phased_out_permanent_is_omitted_from_battlefield_projection() {
        let mut g = Box::new(St::EMPTY);
        let mut d = Box::new(Dv::ZERO);
        em(
            &mut g,
            &mut d,
            Event::new(K::GameSetup, 0).with_seat(0).with_c(4),
        );

        let bf = zone::battlefield(4);
        let phased = em(
            &mut g,
            &mut d,
            Event::zone_move(0, 1, pack_dest(bf, Pos::Top), Cause::Create).with_b(10),
        );
        let kept = em(
            &mut g,
            &mut d,
            Event::zone_move(0, 2, pack_dest(bf, Pos::Top), Cause::Create).with_b(11),
        );

        let mut refs = RefTable::new(g.slots.len());
        let mut proj = ProjBuffers::default();
        proj.capture(&mut g, &mut refs, 4, None);
        assert_eq!(
            proj.battlefield.len(),
            2,
            "both phased-in permanents listed"
        );
        let kept_ref = refs.ref_of(&mut g, kept.slot).expect("kept ref");

        em(
            &mut g,
            &mut d,
            Event::new(K::PhaseOut, 3).with_a(phased.to_u32()),
        );
        proj.capture(&mut g, &mut refs, 4, None);
        assert_eq!(
            proj.bf_slots,
            vec![kept.slot],
            "phased-out permanent must be omitted from projection (CR 702.26b)"
        );
        assert_eq!(proj.battlefield.len(), 1);
        assert_eq!(proj.battlefield[0].obj_ref, kept_ref);

        em(
            &mut g,
            &mut d,
            Event::new(K::PhaseIn, 4).with_a(phased.to_u32()),
        );
        proj.capture(&mut g, &mut refs, 4, None);
        assert_eq!(proj.battlefield.len(), 2, "phased-in permanent returns");
    }
}
