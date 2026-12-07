//! `gx-scenario::run::engine::mutant::cr2_objects`: the wrong engines of the
//! wave-2 `objects` lane: the `play` verb and the lists around it
//! (CR 116.2a, 116.3, 305.1 to 305.3, 701.18), and the filter words that name
//! a zone (CR 109.2a). Only this group's hooks run while one of its
//! mutations is active.

use super::super::{Bound, Game, Layout};
use super::Before;
use crate::dsl::{Action, Arg, Expect, Verb};
use crate::run::{Observed, Refusal};
use gx_prog::op::Opcode;
use gx_prog::spell::Timing;
use gx_prog::subtype_kinds::ty::{INSTANT, SORCERY};
use gx_state::store::ObjRef;
use gx_state::zone::{self, ZoneKind, status};
use gx_view::ce::part::Face;
use gx_view::sba_cand::ty::LEGENDARY;
use std::any::Any;

group! {
    Cr2Objects;
    /// Playing a land is a plain move: it is never counted as the turn's land (CR 305.2a).
    PlayIsMove,
    /// After a land is played priority passes at once (CR 116.3).
    PlayThenPass,
    /// The list offers a land from hand at any time, stack or count (CR 305.1 to 305.3).
    PlayableAnyTime,
    /// `play` of a card is always playing it as a land, never casting it (CR 701.18b).
    PlayAlwaysLand,
    /// A face-down creature may be turned face up only with an empty stack (CR 116.2b).
    TurnUpNeedsEmptyStack,
    /// A filter's zone word is ignored: the routine's own zone is read (CR 109.2a).
    FilterZoneWordIgnored,
    /// A filter with no zone word reads every zone, not the battlefield (CR 403.2).
    UnzonedFilterAnyZone,
    /// A permanent enters tapped (CR 110.5b).
    EntersTapped,
    /// A moved object keeps its tapped status in any zone (CR 110.5d, 110.5b).
    StatusKept,
    /// A moved object keeps its reference: the old handle still resolves (CR 403.4, 406.7).
    IncarnationKept,
    /// A land an effect puts onto the battlefield counts as the turn's land (CR 305.4).
    ForcedLandCounted,
    /// A moved object keeps its counters (CR 122.2).
    MovedKeepsCounters,
    /// An object off the battlefield and the stack keeps a controller that is
    /// not its owner (CR 108.4, 108.4a).
    GraveyardControllerNotOwner,
    /// Live LKI rows and source-LKI snapshots drop their captured `attached`
    /// host after the batch (CR 113.7a, 603.10c, 608.2h).
    LkiHostForgotten,
    /// `triggered unattached` is compiled as plain `On::Leave`, firing even
    /// when the leaving permanent was unattached (CR 603.10c).
    UnattachedIsLeave,
    /// Legendary instants and sorceries lose the legendary supertype, so
    /// they can be cast without controlling a legendary creature or
    /// planeswalker (CR 205.4e).
    LegendarySpellsUnrestricted,
    /// Resolution `CAST` with `MAY` poses its yes/no choice before checking
    /// whether the controller holds a legendary creature or planeswalker
    /// (CR 205.4e, 608.2g).
    LegendCheckSkippedBeforeMay,
    /// "Not the source's card" compares the whole object reference, so the
    /// card the source became in its new zone (a new incarnation, CR 400.7e,
    /// 603.6c) is not it and can be named as another card.
    SourceCardComparesIncarnation,
    /// Resolution `CAST` clears the `FREE` bit (bit 0) of its flags operand so
    /// the cast is charged its mana cost (CR 608.2g, 118.9).
    FreeCastCharges,
    /// A permanent's owner is read as its controller, so a "you own" filter
    /// finds a permanent another seat owns (CR 108.3).
    OwnerFollowsController,
    /// A graveyard is a secret zone: only its owner may look at its cards
    /// (CR 404.2, 400.2).
    GraveyardKeptSecret,
    /// Every seat may look at every other seat's hand (CR 402.3, 400.2).
    HandShownToAll,
    /// A face-down exiled card is known to every seat (CR 406.3).
    ExileFaceDownVisible,
    /// A library is no face-down pile: every seat may look at its cards
    /// (CR 401.2, 400.2).
    LibraryShownToAll,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::PlayIsMove, &["305.2", "305.2a", "305.2b", "701.18a"]),
    (M::PlayThenPass, &["116.3"]),
    (M::PlayableAnyTime, &["305.1", "305.3", "116.2a", "505.6b"]),
    (M::PlayAlwaysLand, &["701.18b"]),
    (M::TurnUpNeedsEmptyStack, &["116.2b", "117.1c"]),
    (M::FilterZoneWordIgnored, &["109.2a", "109.2b"]),
    (M::UnzonedFilterAnyZone, &["403.2"]),
    (M::EntersTapped, &["110.5b"]),
    (M::StatusKept, &["110.5d"]),
    (M::IncarnationKept, &["403.4", "406.7"]),
    (M::ForcedLandCounted, &["305.4"]),
    (M::MovedKeepsCounters, &["122.2"]),
    (M::GraveyardControllerNotOwner, &["108.4", "108.4a"]),
    (M::UnattachedIsLeave, &["603.10c"]),
    (M::LegendarySpellsUnrestricted, &["205.4e"]),
    (M::OwnerFollowsController, &["108.3", "108.3b", "110.2"]),
    (M::GraveyardKeptSecret, &["400.2", "404.2"]),
    (M::HandShownToAll, &["400.2", "402.3"]),
    (M::ExileFaceDownVisible, &["406.3"]),
    (M::LibraryShownToAll, &["401.2"]),
];

/// This group's claim-scoped wrong engines, each with its CR ids and the
/// scenario file stems it must kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::LkiHostForgotten,
        &["603.10c", "608.2h"],
        &[
            "an-equipment-that-leaves-reads-its-host-by-look-back",
            "attached-to-routine-get-read",
        ],
    ),
    (
        M::LegendCheckSkippedBeforeMay,
        &["205.4e", "608.2g"],
        &["a-may-cast-of-a-legendary-spell-asks-nothing-without-a-legend"],
    ),
    (
        M::SourceCardComparesIncarnation,
        &["400.7"],
        &["a-dies-trigger-cannot-target-its-own-card"],
    ),
    (
        M::FreeCastCharges,
        &["608.2g", "118.9"],
        &["a-resolution-casts-a-card-without-paying"],
    ),
];

/// The module each declared wrong engine breaks (`Mutation::homes`).
pub const HOMES: &[(M, &str)] = &[
    (M::LkiHostForgotten, "gx-core::trigger"),
    (M::LkiHostForgotten, "gx-core::exec"),
    (M::UnattachedIsLeave, "gx-core::trigger"),
    (M::LegendarySpellsUnrestricted, "gx-core::control::cast"),
    (M::LegendCheckSkippedBeforeMay, "gx-core::exec"),
    (M::FreeCastCharges, "gx-core::exec"),
];

/// Counters a moved object had, by handle: `(handle, kind, count)`.
type Counters = Vec<(String, String, u32)>;

/// Clears the `FREE` bit (bit 0) of every `CAST` op's flags operand in routine
/// assembly text `t` so a free cast during resolution is charged its mana cost
/// (CR 608.2g, 118.9).
pub(super) fn clear_cast_free(t: &str) -> Option<String> {
    let ops: Vec<&str> = t
        .split(';')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let mut out = Vec::with_capacity(ops.len());
    let mut changed = false;
    for op in ops {
        if let Some(rest) = op.strip_prefix("CAST ") {
            let mut parts = rest.split(',').map(str::trim);
            if let (Some(set), Some(flags_s), Some(cap), None) =
                (parts.next(), parts.next(), parts.next(), parts.next())
                && let Some(raw) = flags_s.strip_prefix('#')
                && let Ok(flags) = raw.parse::<u16>()
                && flags & 1 != 0
            {
                out.push(format!("CAST {set}, #{}, {cap}", flags & !1));
                changed = true;
                continue;
            }
        }
        out.push(op.to_string());
    }
    changed.then(|| out.join("; "))
}

impl super::hooks::Hooks for M {
    /// [`M::LegendarySpellsUnrestricted`]: clears the legendary supertype on
    /// instant and sorcery faces (CR 205.4e).
    fn row(self, _ctx: &super::hooks::FaceCtx<'_>, face: &mut Face, _timing: &mut Timing) {
        if self == M::LegendarySpellsUnrestricted && face.types & (INSTANT | SORCERY) != 0 {
            face.supertypes &= !LEGENDARY;
        }
    }

    /// [`M::LegendCheckSkippedBeforeMay`]: rewrites a `CAST` op whose flags
    /// include `MAY` (bit 1) so `CHOOSE_MAY` runs before `CAST` checks
    /// CR 205.4e (CR 205.4e, 608.2g).
    /// [`M::FreeCastCharges`]: clears the `FREE` bit (bit 0) of every `CAST`
    /// op's flags operand so the cast is charged its mana cost (CR 608.2g,
    /// 118.9).
    fn text(self, t: &str) -> Option<String> {
        if self == M::FreeCastCharges {
            return clear_cast_free(t);
        }
        if self != M::LegendCheckSkippedBeforeMay {
            return None;
        }
        let ops: Vec<&str> = t
            .split(';')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        let mut out = Vec::with_capacity(ops.len() + 2);
        let mut changed = false;
        for op in ops {
            if let Some(rest) = op.strip_prefix("CAST ") {
                let mut parts = rest.split(',').map(str::trim);
                if let (Some(set), Some(flags_s), Some(cap), None) =
                    (parts.next(), parts.next(), parts.next(), parts.next())
                    && let Some(raw) = flags_s.strip_prefix('#')
                    && let Ok(flags) = raw.parse::<u16>()
                    && flags & 2 != 0
                {
                    let skip = out.len() + 3;
                    out.push("CHOOSE_MAY r7, ctx.controller".to_string());
                    out.push(format!("JUMP_IF_NOT r7, #{skip}"));
                    out.push(format!("CAST {set}, #{}, {cap}", flags & !2));
                    changed = true;
                    continue;
                }
            }
            out.push(op.to_string());
        }
        changed.then(|| out.join("; "))
    }

    /// [`M::PlayIsMove`]: the land goes to the battlefield by a move.
    fn decide<G: Layout>(self, g: &mut Game<G>, a: &Action) -> Option<u32> {
        if self != M::PlayIsMove || a.verb != Verb::Play {
            return None;
        }
        let [Arg::Handle(_)] = a.args.as_slice() else {
            return None;
        };
        let mut args = vec![Arg::Word("MOVE".into()), a.args[0].clone()];
        args.push(Arg::Word("battlefield".into()));
        g.op(&Action {
            verb: Verb::Op,
            args,
            ..a.clone()
        })
        .ok()
    }

    /// [`M::MovedKeepsCounters`]: the counters each handle's object holds before a move.
    fn before<G: Layout>(
        self,
        g: &mut Game<G>,
        code: Option<Opcode>,
        _regs: &[u32; 8],
    ) -> Option<Box<dyn Any>> {
        if self != M::MovedKeepsCounters || !matches!(code, Some(Opcode::Move | Opcode::Exile)) {
            return None;
        }
        let handles: Vec<String> = g.handles.keys().cloned().collect();
        let kinds: Vec<String> = g.counters.keys().cloned().collect();
        let mut seen: Counters = Vec::new();
        for h in handles.iter().filter(|h| !h.starts_with("now#")) {
            for k in &kinds {
                let n = (1..=4u32).find(|&n| {
                    let k = k.clone();
                    g.now(h, |g, t| g.observe(&Expect::Counter(t, k, n))) == Observed::Holds
                });
                seen.extend(n.map(|n| (h.clone(), k.clone(), n)));
            }
        }
        Some(Box::new(seen))
    }

    /// The wrong engines that break the store after an action: a moved
    /// object (its incarnation changed) is handled by [`moved`].
    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        b: &Before,
        saved: Option<&dyn Any>,
    ) -> Result<(), Refusal> {
        if self == M::LkiHostForgotten {
            let r = g.g.regions();
            for (i, row) in r.lki.iter_mut().enumerate() {
                if !zone::bit(r.lki_free, i) {
                    row.attached = 0;
                }
            }
            return Ok(());
        }
        let n = g.n();
        g.zone_edit(self, b);
        for si in moved(g, b) {
            let old = b.slots[si];
            match self {
                M::EntersTapped => {
                    if g.g.regions().slots[si].zone == zone::battlefield(n) {
                        g.write_slot(si, |x| x.status |= status::TAPPED);
                    }
                }
                M::ForcedLandCounted => {
                    let now = g.g.regions().slots[si];
                    if now.zone == zone::battlefield(n) && old.zone != now.zone {
                        let owner = usize::from(now.owner());
                        if let Some(x) = g.g.regions().seats.get_mut(owner) {
                            x.lands_played += 1;
                        }
                    }
                }
                M::StatusKept => g.write_slot(si, |x| x.status |= old.status & status::TAPPED),
                M::GraveyardControllerNotOwner => {
                    let z = g.g.regions().slots[si].zone;
                    if z != zone::battlefield(n) && z != zone::stack(n) {
                        let other = ((usize::from(g.g.regions().slots[si].owner()) + 1) % n) as u8;
                        g.write_slot(si, |x| x.set_controller(other));
                    }
                }
                M::IncarnationKept => g.write_slot(si, |x| x.incarnation = old.incarnation),
                _ => {}
            }
        }
        let Some(seen) = saved.and_then(|s| s.downcast_ref::<Counters>()) else {
            return Ok(());
        };
        for (h, kind, count) in seen {
            let Some(si) = g.follow(h) else { continue };
            if !moved(g, b).contains(&si) {
                continue;
            }
            let obj = ObjRef {
                slot: si as u16,
                incarnation: g.g.regions().slots[si].incarnation,
            };
            let card = g.g.regions().slots[si].card;
            g.handles.insert("kept#".into(), Bound { obj, card });
            let r = g.op(&Action {
                seat: crate::dsl::Seat(0),
                verb: Verb::Op,
                args: vec![
                    Arg::Word("ADD_COUNTERS".into()),
                    Arg::Handle("kept#".into()),
                    Arg::Word(kind.clone()),
                    Arg::Int(i64::from(*count)),
                ],
            });
            g.handles.remove("kept#");
            r?;
        }
        Ok(())
    }
}

impl<G: Layout> Game<G> {
    /// The zone-wide edits `m` makes to the whole store after the action `b`:
    /// who owns a permanent, and which zone keeps its cards to itself
    /// (CR 108.3, 400.2, 401.2, 402.3, 404.2, 406.3).
    fn zone_edit(&mut self, m: M, b: &Before) {
        let n = self.n();
        let bf = zone::battlefield(n);
        for si in 0..b.slots.len() {
            let s = self.g.regions().slots[si];
            let kind = zone::kind(s.zone, n);
            match m {
                M::OwnerFollowsController if s.zone == bf => {
                    let ctl = s.controller();
                    self.write_slot(si, |x| x.set_owner(ctl));
                }
                M::GraveyardKeptSecret if kind == ZoneKind::Graveyard => {
                    let own = s.owner();
                    self.write_slot(si, |x| x.known = 1 << own);
                }
                M::HandShownToAll if kind == ZoneKind::Hand => {
                    self.write_slot(si, |x| x.known = 0xFF);
                }
                M::LibraryShownToAll if kind == ZoneKind::Library => {
                    self.write_slot(si, |x| x.known = 0xFF);
                }
                M::ExileFaceDownVisible
                    if kind == ZoneKind::Exile && s.status & status::FACE_DOWN != 0 =>
                {
                    self.write_slot(si, |x| x.known = 0xFF);
                }
                _ => {}
            }
        }
    }
}

/// The slots whose object changed (a new incarnation) in the action `b` saw.
fn moved<G: Layout>(g: &mut Game<G>, b: &Before) -> Vec<usize> {
    let r = g.g.regions();
    (0..r.slots.len().min(b.slots.len()))
        .filter(|&i| r.slots[i].incarnation != b.slots[i].incarnation)
        .collect()
}
