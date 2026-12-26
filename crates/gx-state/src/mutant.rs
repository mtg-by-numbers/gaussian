//! Test-only engine break switch (docs/hld/16-scenarios.md, "Engine points";
//! design: `design-mutants-engine-1204.md` section 3B).
//!
//! A one-line wrong branch in gx-state, gx-view or gx-core sits behind
//! `mutant::on("name")`, and a registered gx-scenario mutant turns it on, for
//! one engine call at a time, through [`with`]. Only gx-scenario's
//! `CoreEngine` calls [`with`]; the real engine never does.
//!
//! Live only with debug assertions (owner decision D-MUT1, no Cargo feature).
//! In an optimised build [`on`] is a constant `false` that compiles away, [`with`]
//! just runs `f`, and nothing here names `std`, so production core code stays
//! `no_std` (the `no-std` static step builds with debug assertions off). With
//! debug assertions the switch is a `const`-initialised thread-local that
//! neither allocates nor registers a destructor; it is scoped by [`with`], so
//! parallel tests never see each other's switch. This is the one core file
//! that names `std` (`tools/static/no_alloc.sh` exempts it by path).

/// Whether engine points are compiled in (a debug build).
pub const LIVE: bool = cfg!(debug_assertions);

/// The name a harness turns on for a wrong engine that has no engine point of
/// its own (it breaks the store from outside, between engine calls): no
/// [`on`] site matches it, and [`any`] reads it.
pub const WRONG_ENGINE: &str = "wrong-engine";

/// Whether a wrong engine runs on this thread (any name [`with`] turned on).
/// The real engine's debug-only checks of its callers' contracts stand down
/// there: a wrong engine breaks the store on purpose. Always `false` in an
/// optimised build.
#[inline(always)]
pub fn any() -> bool {
    #[cfg(debug_assertions)]
    {
        live::ON.get().is_some()
    }
    #[cfg(not(debug_assertions))]
    {
        false
    }
}

#[cfg(debug_assertions)]
mod live {
    extern crate std;
    std::thread_local! {
        pub(super) static ON: core::cell::Cell<Option<&'static str>> =
            const { core::cell::Cell::new(None) };
        pub(super) static COMPARED: core::cell::Cell<bool> = const { core::cell::Cell::new(false) };
    }
}

/// Whether the named engine point is on for this thread (always `false`
/// without debug assertions).
#[inline(always)]
pub fn on(name: &'static str) -> bool {
    #[cfg(debug_assertions)]
    {
        live::ON.get() == Some(name)
    }
    #[cfg(not(debug_assertions))]
    {
        let _ = name;
        false
    }
}

/// Whether one of the named engine points is on for this thread: for code that would repair what
/// they break, which stands down so that their scenarios show it.
#[inline(always)]
pub fn one_of(names: &[&'static str]) -> bool {
    #[cfg(debug_assertions)]
    {
        live::ON.get().is_some_and(|on| names.contains(&on))
    }
    #[cfg(not(debug_assertions))]
    {
        let _ = names;
        false
    }
}

/// Whether an engine point is on for this thread whose name begins with `group`: [`one_of`] for all
/// the points of one part of the code.
#[inline(always)]
pub fn in_group(group: &str) -> bool {
    #[cfg(debug_assertions)]
    {
        live::ON.get().is_some_and(|on| on.starts_with(group))
    }
    #[cfg(not(debug_assertions))]
    {
        let _ = group;
        false
    }
}

/// Runs `f` with engine point `name` on (`None`: none), restoring the
/// previous value afterwards, also when `f` panics (a drop guard).
#[inline(always)]
pub fn with<R>(name: Option<&'static str>, f: impl FnOnce() -> R) -> R {
    #[cfg(debug_assertions)]
    {
        struct Restore(Option<&'static str>);
        impl Drop for Restore {
            fn drop(&mut self) {
                live::ON.set(self.0);
            }
        }
        let _restore = Restore(live::ON.replace(name));
        f()
    }
    #[cfg(not(debug_assertions))]
    {
        let _ = name;
        f()
    }
}

/// Whether the engine compares each count that answers for a search with that search: always `false`
/// without debug assertions, and with them only inside [`compared`], for it costs many times the play.
#[inline(always)]
pub fn compares() -> bool {
    #[cfg(debug_assertions)]
    {
        live::COMPARED.get()
    }
    #[cfg(not(debug_assertions))]
    {
        false
    }
}

/// Runs `f` with [`compares`] on for this thread, restoring the previous value afterwards, also when
/// `f` panics.
#[inline(always)]
pub fn compared<R>(f: impl FnOnce() -> R) -> R {
    #[cfg(debug_assertions)]
    {
        struct Restore(bool);
        impl Drop for Restore {
            fn drop(&mut self) {
                live::COMPARED.set(self.0);
            }
        }
        let _restore = Restore(live::COMPARED.replace(true));
        f()
    }
    #[cfg(not(debug_assertions))]
    {
        f()
    }
}

/// The invariant monitor's switch, memory and findings (`gx-core`'s
/// `control::monitor`; docs/hld/00-invariants.md, "Rules monitors"). Test-only,
/// like the engine points above: live only with debug assertions, and with them
/// off [`armed`] is a constant 0, so the hook in `step` and `apply` compiles away.
/// Each thread has its own switch: a harness arms it for the games it plays
/// and takes what they broke.
pub mod monitor {
    /// Invariant ids a mask can hold (bit `id`), and the size of the findings table.
    pub const IDS: usize = 32;
    /// Words of memory the transition checks keep between two checks.
    pub const MEM: usize = 12;

    /// One broken invariant: the first time its id was seen since [`arm`].
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub struct Broken {
        /// The invariant (`control::monitor::Id` as a number; 0 is none).
        pub id: u8,
        /// Which clause of it.
        pub what: u8,
        /// The check it was seen at, counted from 1 since [`arm`]: with the
        /// game's seed, the replayable address.
        pub at: u32,
        /// A slot, seat, row or error code.
        pub detail: u32,
        /// Times the id was seen since [`arm`].
        pub count: u32,
    }

    impl Broken {
        const NONE: Self = Self {
            id: 0,
            what: 0,
            at: 0,
            detail: 0,
            count: 0,
        };
    }

    #[cfg(debug_assertions)]
    mod live {
        extern crate std;
        use super::{Broken, IDS, MEM};
        use core::cell::Cell;
        std::thread_local! {
            pub(super) static MASK: Cell<u32> = const { Cell::new(0) };
            pub(super) static AT: Cell<u32> = const { Cell::new(0) };
            pub(super) static MEMORY: Cell<[u32; MEM]> = const { Cell::new([0; MEM]) };
            pub(super) static FOUND: Cell<[Broken; IDS]> = const { Cell::new([Broken::NONE; IDS]) };
        }
    }

    /// The ids this thread checks, bit `id` each; 0 (always, without debug
    /// assertions) is off.
    #[inline(always)]
    pub fn armed() -> u32 {
        #[cfg(debug_assertions)]
        {
            live::MASK.get()
        }
        #[cfg(not(debug_assertions))]
        {
            0
        }
    }

    /// Arms this thread for the ids in `mask` and forgets its count, memory
    /// and findings: called where a game starts (0 turns it off).
    pub fn arm(mask: u32) {
        #[cfg(debug_assertions)]
        {
            live::MASK.set(mask);
            live::AT.set(0);
            live::MEMORY.set([0; MEM]);
            live::FOUND.set([Broken::NONE; IDS]);
        }
        #[cfg(not(debug_assertions))]
        {
            let _ = mask;
        }
    }

    /// Counts one check and returns its number, from 1.
    pub fn tick() -> u32 {
        #[cfg(debug_assertions)]
        {
            let n = live::AT.get().wrapping_add(1);
            live::AT.set(n);
            n
        }
        #[cfg(not(debug_assertions))]
        {
            0
        }
    }

    /// The transition checks' memory.
    pub fn memory() -> [u32; MEM] {
        #[cfg(debug_assertions)]
        {
            live::MEMORY.get()
        }
        #[cfg(not(debug_assertions))]
        {
            [0; MEM]
        }
    }

    /// Replaces the transition checks' memory.
    pub fn remember(m: [u32; MEM]) {
        #[cfg(debug_assertions)]
        {
            live::MEMORY.set(m);
        }
        #[cfg(not(debug_assertions))]
        {
            let _ = m;
        }
    }

    /// Notes that invariant `id` (clause `what`) is broken at the current
    /// check: the first sighting of an id is kept, later ones counted.
    pub fn note(id: u8, what: u8, detail: u32) {
        #[cfg(debug_assertions)]
        {
            let mut f = live::FOUND.get();
            if let Some(b) = f.get_mut(usize::from(id)) {
                if b.count == 0 {
                    *b = Broken {
                        id,
                        what,
                        at: live::AT.get(),
                        detail,
                        count: 0,
                    };
                }
                b.count = b.count.saturating_add(1);
                live::FOUND.set(f);
            }
        }
        #[cfg(not(debug_assertions))]
        {
            let _ = (id, what, detail);
        }
    }

    /// What was broken since [`arm`], one entry per id (`count` 0: not seen),
    /// and forgets it; the switch stays as it is.
    pub fn take() -> [Broken; IDS] {
        #[cfg(debug_assertions)]
        {
            live::FOUND.replace([Broken::NONE; IDS])
        }
        #[cfg(not(debug_assertions))]
        {
            [Broken::NONE; IDS]
        }
    }
}

/// The engine's own limits, counted when one changes an answer: what a list leaves
/// out, or a search gives up on, because an array or a budget is full. Live only with
/// debug assertions, as the engine points are: without them [`hit`](limit::hit)
/// compiles away and [`take`](limit::take) is all zero. Each thread counts its own.
pub mod limit {
    /// A limit that can change what a player is offered or how a cost is paid.
    #[repr(u8)]
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum Limit {
        /// No object slot is free: a listing left out the activated abilities.
        ObjectSlot,
        /// The undo buffer keeps its last room for the rest of a payment: a window left
        /// out a mana ability that nothing but mana limits.
        UndoRoom,
        /// Abilities with a tap cost kept for a second look (`potential::legs`).
        Starved,
        /// Sources that sacrifice themselves, kept with who took them (`potential::legs`).
        Sackers,
        /// Permanents tried both as mana and as a tap cost (`potential::one_pay`).
        Tried,
        /// Whole bundles of one source compared (`potential::coupled`).
        Bundles,
        /// Sets of permanents a cost may take, each walked (`afford::kept`, `tap_cost`).
        Sets,
        /// Abilities of one cost judged together (`tap_cost::another`).
        Peers,
        /// Walks where another tap cost can choose otherwise (`tap_cost::another`).
        Walks,
        /// Tap costs read for the bound (`tap_cost::more`).
        Costs,
        /// Mana creatures a cost may tap, told apart (`tap_cost::more`).
        Helpers,
        /// Choices of how often each cost is used, and their walks (`tap_cost::more`).
        Ways,
        /// Sources automatic payment plans over (`cast::autopay::plan`).
        Cands,
        /// Search nodes of one plan (`cast::autopay::plan`).
        Nodes,
        /// Plans kept (`cast::autopay::plan`).
        Plans,
        /// Plain sources and filters the filter step looks at (`activate::filter`).
        FilterCands,
        /// Units floated to pay one filter's cost (`activate::filter`).
        Floats,
        /// Sets of left-out sources a sparing plan searches (`plan::sparing`).
        Tries,
    }

    impl Limit {
        /// Every limit.
        pub const ALL: [Self; COUNT] = [
            Self::ObjectSlot,
            Self::UndoRoom,
            Self::Starved,
            Self::Sackers,
            Self::Tried,
            Self::Bundles,
            Self::Sets,
            Self::Peers,
            Self::Walks,
            Self::Costs,
            Self::Helpers,
            Self::Ways,
            Self::Cands,
            Self::Nodes,
            Self::Plans,
            Self::FilterCands,
            Self::Floats,
            Self::Tries,
        ];
    }

    /// How many limits there are.
    pub const COUNT: usize = 18;

    #[cfg(debug_assertions)]
    mod live {
        extern crate std;
        std::thread_local! {
            pub(super) static HITS: core::cell::Cell<[u32; super::COUNT]> =
                const { core::cell::Cell::new([0; super::COUNT]) };
        }
    }

    /// Counts one time `l` was reached.
    #[inline(always)]
    pub fn hit(l: Limit) {
        #[cfg(debug_assertions)]
        {
            let mut h = live::HITS.get();
            if let Some(n) = h.get_mut(l as usize) {
                *n = n.saturating_add(1);
            }
            live::HITS.set(h);
        }
        #[cfg(not(debug_assertions))]
        {
            let _ = l;
        }
    }

    /// `reached`, counted as one [`hit`] of `l` when true.
    #[inline(always)]
    pub fn over(l: Limit, reached: bool) -> bool {
        if reached {
            hit(l);
        }
        reached
    }

    /// How often each limit was reached since the last call, in [`Limit::ALL`]'s order.
    pub fn take() -> [u32; COUNT] {
        #[cfg(debug_assertions)]
        {
            live::HITS.replace([0; COUNT])
        }
        #[cfg(not(debug_assertions))]
        {
            [0; COUNT]
        }
    }
}

/// The switch and the counts of the real-step probe (`gx-core`'s `control::real::probe`): while it
/// is on, a listing makes real steps and takes them back at the places where a payment question may
/// ask for one, and has to come out the same. Test-only, live with debug assertions, by thread.
pub mod trial {
    /// Places of the counts.
    pub const COUNTS: usize = 13;

    #[cfg(debug_assertions)]
    mod live {
        extern crate std;
        use super::COUNTS;
        use core::cell::Cell;
        std::thread_local! {
            pub(super) static ON: Cell<bool> = const { Cell::new(false) };
            pub(super) static PLACE: Cell<u32> = const { Cell::new(0) };
            pub(super) static SEEN: Cell<[u64; COUNTS]> = const { Cell::new([0; COUNTS]) };
            pub(super) static WRONG: Cell<Option<super::Wrong>> = const { Cell::new(None) };
            pub(super) static HELD: Cell<[u64; COUNTS]> = const { Cell::new([0; COUNTS]) };
            pub(super) static FORGETS: Cell<Option<super::Forgets>> = const { Cell::new(None) };
            pub(super) static COUNTING: Cell<bool> = const { Cell::new(false) };
            pub(super) static ASKED: Cell<Option<[u32; super::ASKED]>> = const { Cell::new(None) };
            pub(super) static APART: Cell<Option<super::Apart>> = const { Cell::new(None) };
        }
    }

    /// A wrong way to take a trial back, by which a test shows that its checks see one.
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum Wrong {
        /// The `CONTROL` generation stays where the trial left it.
        KeepsControl,
        /// Every generation goes back, those that key a view too.
        RestoresAll,
        /// Nothing is taken back.
        KeepsAll,
    }

    /// The wrong way this thread's trials are taken back; `None`, a constant, without debug
    /// assertions.
    #[inline(always)]
    pub fn wrong() -> Option<Wrong> {
        #[cfg(debug_assertions)]
        {
            live::WRONG.get()
        }
        #[cfg(not(debug_assertions))]
        {
            None
        }
    }

    /// Sets it.
    pub fn go_wrong(how: Option<Wrong>) {
        #[cfg(debug_assertions)]
        live::WRONG.set(how);
        #[cfg(not(debug_assertions))]
        let _ = how;
    }

    /// Whether this thread's listings make trials; `false`, a constant, without debug assertions.
    #[inline(always)]
    pub fn armed() -> bool {
        #[cfg(debug_assertions)]
        {
            live::ON.get()
        }
        #[cfg(not(debug_assertions))]
        {
            false
        }
    }

    /// Whether trials are made at the place a listing has come to: at its first eight and then at each
    /// whose number is a power of two. A listing that asks about one payment after another comes to
    /// thousands, and one board is looked at at all of them.
    pub fn here() -> bool {
        #[cfg(debug_assertions)]
        {
            let n = live::PLACE.get() + 1;
            live::PLACE.set(n);
            n <= 8 || n.is_power_of_two()
        }
        #[cfg(not(debug_assertions))]
        {
            false
        }
    }

    /// Begins to count the places of [`here`] anew: another listing.
    pub fn listing() {
        #[cfg(debug_assertions)]
        live::PLACE.set(0);
    }

    /// Turns it on or off and says what it was.
    pub fn arm(on: bool) -> bool {
        #[cfg(debug_assertions)]
        {
            live::ON.replace(on)
        }
        #[cfg(not(debug_assertions))]
        {
            let _ = on;
            false
        }
    }

    /// Counts one more at `place`.
    pub fn count(place: usize) {
        #[cfg(debug_assertions)]
        {
            let mut seen = live::SEEN.get();
            if let Some(n) = seen.get_mut(place) {
                *n += 1;
                live::SEEN.set(seen);
            }
        }
        #[cfg(not(debug_assertions))]
        {
            let _ = place;
        }
    }

    /// Plays of [`asked`] that are kept.
    pub const ASKED: usize = 64;

    /// The payment of the play `code` is asked about: kept if [`take_asked`] began that.
    pub fn asked(code: u32) {
        #[cfg(debug_assertions)]
        if let Some(mut all) = live::ASKED.get()
            && !all.contains(&code)
            && let Some(to) = all.iter_mut().find(|c| **c == 0)
        {
            *to = code;
            live::ASKED.set(Some(all));
        }
        #[cfg(not(debug_assertions))]
        let _ = code;
    }

    /// The plays asked about since the last call, 0 for none; and with `on` keeps those to come.
    pub fn take_asked(on: bool) -> [u32; ASKED] {
        let none = [0; ASKED];
        #[cfg(debug_assertions)]
        {
            live::ASKED.replace(on.then_some(none)).unwrap_or(none)
        }
        #[cfg(not(debug_assertions))]
        {
            let _ = on;
            none
        }
    }

    /// Places of [`held`]: boards whose packed rows were held against the rules code.
    pub const BOARDS: usize = 0;
    /// Boards with too much for a table.
    pub const FULL: usize = 1;
    /// Closed steps made both ways, the same.
    pub const CLOSED: usize = 2;
    /// Second closed steps among them.
    pub const PAIRS: usize = 3;
    /// Open steps.
    pub const OPEN: usize = 4;
    /// Steps whose mana cost the pool does not pay.
    pub const SHORT: usize = 5;
    /// Steps that neither allows.
    pub const CANNOT: usize = 6;
    /// Steps and picks that a payment around them keeps from being made.
    pub const KEPT: usize = 7;
    /// Payment questions counted ([`counting`]).
    pub const QUESTIONS: usize = 8;
    /// Those in which nothing but plain mana can be used.
    pub const PLAIN: usize = 9;

    /// Trials that asked for something nobody could answer.
    pub const LOST: usize = 10;
    /// Cards whose way to the stack changes no row, held against the rows there.
    pub const NEAR: usize = 11;
    /// Cards whose way there could change one.
    pub const ASIDE: usize = 12;

    /// What a builder of packed rows that is wrong on purpose forgets.
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum Forgets {
        /// What an object gives to others while it is there.
        Givers,
        /// The life a cost takes.
        Life,
        /// That a condition reads what is there.
        Leaving,
        /// That a condition reads what lands could produce.
        Lands,
        /// That an amount counts what is there.
        CountedLeaving,
        /// That an amount counts counters.
        CountedCounters,
        /// That an amount counts what left this turn.
        CountedHistory,
        /// The mana of a triggered mana ability.
        Heard,
        /// That the source of a triggered mana ability can leave.
        HearerLeaves,
        /// That a condition can read what the walk over the board has no name for.
        Unnamed,
        /// That a card on its way to the stack can change what the rows hang on.
        Moved,
    }

    impl Forgets {
        /// Those that a scenario shows. [`Self::Unnamed`] is shown by a test of `gx-core`: no card
        /// that compiles has such a condition on anything a payment reads.
        pub const ALL: [Self; 10] = [
            Self::Givers,
            Self::Life,
            Self::Leaving,
            Self::Lands,
            Self::CountedLeaving,
            Self::CountedCounters,
            Self::CountedHistory,
            Self::Heard,
            Self::HearerLeaves,
            Self::Moved,
        ];
    }

    /// Makes the builder of this thread forget `what`; `None`: nothing.
    pub fn forget(what: Option<Forgets>) {
        #[cfg(debug_assertions)]
        live::FORGETS.set(what);
        #[cfg(not(debug_assertions))]
        let _ = what;
    }

    /// Whether it forgets `what`.
    #[inline(always)]
    pub fn forgets(what: Forgets) -> bool {
        #[cfg(debug_assertions)]
        {
            live::FORGETS.get() == Some(what)
        }
        #[cfg(not(debug_assertions))]
        {
            let _ = what;
            false
        }
    }

    /// Whether payment questions are counted on this thread; `set` says so first.
    pub fn counting(set: Option<bool>) -> bool {
        #[cfg(debug_assertions)]
        {
            if let Some(on) = set {
                live::COUNTING.set(on);
            }
            live::COUNTING.get()
        }
        #[cfg(not(debug_assertions))]
        {
            let _ = set;
            false
        }
    }

    /// Counts one more packed step at `place`.
    pub fn held(place: usize) {
        #[cfg(debug_assertions)]
        {
            let mut seen = live::HELD.get();
            if let Some(n) = seen.get_mut(place) {
                *n += 1;
                live::HELD.set(seen);
            }
        }
        #[cfg(not(debug_assertions))]
        {
            let _ = place;
        }
    }

    /// The counts of [`held`] since the last call.
    pub fn take_held() -> [u64; COUNTS] {
        #[cfg(debug_assertions)]
        {
            live::HELD.replace([0; COUNTS])
        }
        #[cfg(not(debug_assertions))]
        {
            [0; COUNTS]
        }
    }

    /// A packed step and the rules code that came apart.
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub struct Apart {
        /// In what.
        pub what: &'static str,
        /// The slot and the ability.
        pub step: (u16, u8),
        /// Those of the step made before it.
        pub before: Option<(u16, u8)>,
        /// What the records say.
        pub a: u32,
        /// What is there.
        pub b: u32,
    }

    /// Keeps `x`, the first since the last [`take_apart`].
    pub fn apart(x: Apart) {
        #[cfg(debug_assertions)]
        if live::APART.get().is_none() {
            live::APART.set(Some(x));
        }
        #[cfg(not(debug_assertions))]
        let _ = x;
    }

    /// Takes it.
    pub fn take_apart() -> Option<Apart> {
        #[cfg(debug_assertions)]
        {
            live::APART.take()
        }
        #[cfg(not(debug_assertions))]
        {
            None
        }
    }

    /// The counts since the last call.
    pub fn take() -> [u64; COUNTS] {
        #[cfg(debug_assertions)]
        {
            live::SEEN.replace([0; COUNTS])
        }
        #[cfg(not(debug_assertions))]
        {
            [0; COUNTS]
        }
    }
}
