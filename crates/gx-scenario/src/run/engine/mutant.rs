//! `gx-scenario::run::engine::mutant`: deliberately wrong engines for the
//! mutation check (AUDIT-w3 W3-7). A scenario
//! that passes must prove each rule it cites: each [`Mutation`] breaks what
//! its CR ids say, the corpus test asserts that every passing scenario citing
//! one of them fails on it, and the ledger counts a passing scenario toward
//! `follows` only for the ids a mutation it fails on names ([`super::super::prove`]).
//!
//! A mutation edits the action's operands or setup before `exec` or
//! `control` runs, or the store after it, outside `emit`: the wrong engine
//! is a test fixture, never a game. The rule-group mutations of `rules`
//! (603, 704, 601, the priority checks of 500 to 514) emulate a wrong
//! engine the same way: a fact hidden from one decision verb and restored
//! after it, a card table read wrongly, or the turn left in another step.
//!
//! Groups (scen-split, B40): each file under `mutant/` owns its `enum M`
//! (made by [`group!`]), its `ALL` rows (and optional `SCOPED` rows) and the
//! hooks that match on its variants. A new mutant is a variant and a row in
//! one group file; a new group is a new file with a `// group: Variant + MARK`
//! line, which the generated [`groups!`] list (tools/gen/mutant_groups.py) picks up
//! after the frozen ones in `mutant/ORDER`, by file name. Every variant is also an associated const of [`Mutation`] under its
//! bare name (`Mutation::NoHaste`), so call sites and patterns read as before.
//!
//! M1 lanes (SEAM-M1): each queued M1 brief has its own stub group
//! `m1_<brief>` (an empty `enum M`, empty tables, its `plan` and its
//! [`hooks::Hooks`] impl), already listed in `mutant/ORDER`, in
//! `HookPlan::of` and in `ext`'s table, so a lane edits only its own file.

use std::fmt;

/// One group's `enum M`, and an associated const of [`Mutation`] per
/// variant under its bare name, usable in `==` and in patterns.
macro_rules! group {
    ($var:ident; $($(#[$doc:meta])* $v:ident,)*) => {
        /// One wrong engine of this group.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum M {
            $($(#[$doc])* $v,)*
        }

        /// Every variant declared above, whether or not an `ALL` row names
        /// it (`Mutation::variants`; `tests/groups.rs` compares the two).
        pub const VARIANTS: &[M] = &[$(M::$v,)*];

        #[allow(non_upper_case_globals)]
        impl super::Mutation {
            $($(#[$doc])* pub const $v: super::Mutation = super::Mutation::$var(M::$v);)*
        }
    };
}

/// Expands optional `+ HOMES`, `+ SCOPED`, `+ POINTS` and `+ PLAN` markers
/// on a [`groups!`] entry.
macro_rules! group_opt {
    (@check) => {};
    (@check PLAN $($rest:ident)*) => {
        group_opt!(@check $($rest)*);
    };
    (@plan $file:ident $m:ident) => {
        None
    };
    (@plan $file:ident $m:ident PLAN $($rest:ident)*) => {
        Some($file::plan($m))
    };
    (@plan $file:ident $m:ident $other:ident $($rest:ident)*) => {
        group_opt!(@plan $file $m $($rest)*)
    };
    (@check HOMES $($rest:ident)*) => {
        group_opt!(@check $($rest)*);
    };
    (@check SCOPED $($rest:ident)*) => {
        group_opt!(@check $($rest)*);
    };
    (@check POINTS $($rest:ident)*) => {
        group_opt!(@check $($rest)*);
    };
    (@points $file:ident $m:ident) => {
        None
    };
    (@points $file:ident $m:ident POINTS $($rest:ident)*) => {
        $file::POINTS.iter().find(|&&(v, _)| v == $m).map(|&(_, n)| n)
    };
    (@points $file:ident $m:ident $other:ident $($rest:ident)*) => {
        group_opt!(@points $file $m $($rest)*)
    };
    (@homes $var:ident $file:ident) => {
        std::iter::empty::<(Mutation, &'static str)>()
    };
    (@homes $var:ident $file:ident HOMES $($rest:ident)*) => {
        $file::HOMES.iter().map(|&(m, h)| (Mutation::$var(m), h))
    };
    (@homes $var:ident $file:ident $other:ident $($rest:ident)*) => {
        group_opt!(@homes $var $file $($rest)*)
    };
    (@scoped $var:ident $file:ident) => {
        std::iter::empty::<(Mutation, &'static [&'static str], &'static [&'static str])>()
    };
    (@scoped $var:ident $file:ident SCOPED $($rest:ident)*) => {
        $file::SCOPED
            .iter()
            .map(|&(m, ids, stems)| (Mutation::$var(m), ids, stems))
    };
    (@scoped $var:ident $file:ident $other:ident $($rest:ident)*) => {
        group_opt!(@scoped $var $file $($rest)*)
    };
}

/// The rows of every group, each added by a function of its own. One function with a step for each group
/// grows with every group, and at 745 of them the optimiser of the compiler ran out of stack on it.
fn gathered<T>(groups: &[fn(&mut Vec<T>)]) -> std::vec::IntoIter<T> {
    let mut v = Vec::new();
    for add in groups {
        add(&mut v);
    }
    v.into_iter()
}

/// The group files, [`Mutation`] with one variant each, its name, parse,
/// [`Mutation::all`] and [`Mutation::scoped`] (rows in this order, each
/// group's in its own). The row lists are collected, not chained: a chain
/// of every group's iterator is a type too deep for the compiler (tooling,
/// so it allocates).
macro_rules! groups {
    ($($path:literal $file:ident :: $var:ident $(+ $opt:ident)*),* $(,)?) => {
        $(group_opt!(@check $($opt)*);)*
        $(#[path = $path] pub mod $file;)*

        /// One way to break `CoreEngine`: the real engine, or one group's.
        #[derive(Clone, Copy, Default, PartialEq, Eq)]
        pub enum Mutation {
            /// The real engine.
            #[default]
            None,
            $(#[doc = concat!("A wrong engine of `mutant::", stringify!($file), "`.")] $var($file::M),)*
        }

        impl Mutation {
            /// Every rule-wide wrong engine, with the CR ids whose scenarios must fail on it.
            pub fn all() -> impl Iterator<Item = (Mutation, &'static [&'static str])> {
                gathered(&[$(|v| {
                    v.extend($file::ALL.iter().map(|&(m, ids)| (Mutation::$var(m), ids)));
                },)*])
            }

            /// The claim-scoped wrong engines whose group file declares a
            /// `SCOPED` table (the `+ SCOPED` mark below): each row names
            /// its CR ids and the scenario file stems it must kill on an
            /// `[expect]` fact.
            pub fn scoped() -> impl Iterator<
                Item = (Mutation, &'static [&'static str], &'static [&'static str]),
            > {
                gathered(&[$(|v| v.extend(group_opt!(@scoped $var $file $($opt)*)),)*])
            }

            /// The wrong engines whose group file declares a `HOMES` row
            /// (the `+ HOMES` mark below): the module of the rule-map `Home`
            /// column, or the `Mechanism` where the row names no module, that
            /// the mutation breaks. `corpus/cite_homes.rs` checks the rule-map
            /// rows of the ids its scenarios cite against it.
            pub fn homes() -> impl Iterator<Item = (Mutation, &'static str)> {
                gathered(&[$(|v| v.extend(group_opt!(@homes $var $file $($opt)*)),)*])
            }

            /// Every wrong engine a group file declares, in each file's
            /// declaration order, whether or not an `ALL` row names it.
            pub fn variants() -> impl Iterator<Item = Mutation> {
                gathered(&[$(|v| v.extend($file::VARIANTS.iter().map(|&m| Mutation::$var(m))),)*])
            }

            /// The group files, in [`Mutation::all`] order.
            pub fn group_names() -> &'static [&'static str] {
                &[$(stringify!($file),)*]
            }

            /// The hook plan a `+ PLAN` group declares in its own file
            /// (its `plan`), else `None`: [`HookPlan::of`] decides the rest.
            pub(super) const fn own_plan(self) -> Option<HookPlan> {
                match self {
                    Mutation::None => None,
                    $(Mutation::$var(_m) => group_opt!(@plan $file _m $($opt)*),)*
                }
            }

            /// The gx-core engine point this wrong engine turns on for each
            /// engine call (`gx_state::mutant::with`), named by its group's
            /// `POINTS` table (the `+ POINTS` mark); `None` for the real
            /// engine and for a group without engine points.
            pub fn engine_point(self) -> Option<&'static str> {
                match self {
                    Mutation::None => None,
                    $(Mutation::$var(_m) => group_opt!(@points $file _m $($opt)*),)*
                }
            }

            /// The group file that owns this wrong engine (`none` for the real one).
            pub fn group(self) -> &'static str {
                match self {
                    Mutation::None => "none",
                    $(Mutation::$var(_) => stringify!($file),)*
                }
            }
        }

        /// The bare variant name (`NoHaste`), unique across groups.
        impl fmt::Display for Mutation {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                match self {
                    Mutation::None => f.write_str("None"),
                    $(Mutation::$var(m) => fmt::Debug::fmt(m, f),)*
                }
            }
        }
    };
}

// The registered groups, generated from the group files and `mutant/ORDER`
// (tools/gen/mutant_groups.py); never committed.
include!(env!("GX_GEN_MUTANT_GROUPS"));

mod ext;
mod hooks;

pub(super) use hooks::FaceCtx;

impl fmt::Debug for Mutation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl Mutation {
    /// The wrong engine of that bare name (`"NoHaste"`, `"None"`): any declared variant, a
    /// template's own included (one with no ledger row, `template::SPECS`).
    pub fn by_name(name: &str) -> Option<Mutation> {
        if name == "None" {
            return Some(Mutation::None);
        }
        Mutation::variants().find(|m| m.to_string() == name)
    }
}

pub(super) use rules::Hidden;

use super::verbs::Kind;
use super::{Game, Layout};
use crate::dsl::{Action, Verb};
use crate::run::Refusal;
use gx_prog::op::Opcode;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone;

/// Snapshot and hook plan for the active [`Mutation`], decided once per
/// [`Game`]. Program-only groups return [`HookPlan::NONE`] so `before` skips
/// every snapshot and returns `None`.
#[derive(Clone, Copy, Default)]
pub(super) struct HookPlan {
    /// Active group runs a `before` or `after` hook.
    pub(super) active: bool,
    /// Needs `Before::slots`.
    pub(super) slots: bool,
    /// Needs `Before::lives`.
    pub(super) lives: bool,
    /// Needs `Before::library` on `Opcode::Draw`.
    pub(super) library: bool,
    /// Active group uses wave-2 `ext` hooks (`ext_before`/`ext_after`).
    pub(super) ext: bool,
    /// Wave-2 `ext` group overrides `Hooks::before`.
    pub(super) ext_before: bool,
}

impl HookPlan {
    const NONE: Self = Self {
        active: false,
        slots: false,
        lives: false,
        library: false,
        ext: false,
        ext_before: false,
    };

    /// An M1 lane stub's default (SEAM-M1): every snapshot and both `ext`
    /// hooks, until the lane narrows its group's `plan`.
    const LANE: Self = Self::ext(true, true, true);

    const fn w1(slots: bool, lives: bool, library: bool) -> Self {
        Self {
            active: true,
            slots,
            lives,
            library,
            ext: false,
            ext_before: false,
        }
    }

    const fn ext(slots: bool, lives: bool, ext_before: bool) -> Self {
        Self {
            active: true,
            slots,
            lives,
            library: false,
            ext: true,
            ext_before,
        }
    }

    /// Computes the snapshot and hook plan for `m` once at game creation:
    /// a `+ PLAN` group's own `plan`, else the arms below, which list every
    /// other group so a new group must declare its snapshot needs here or
    /// in its file.
    pub(super) const fn of(m: Mutation) -> Self {
        if let Some(p) = m.own_plan() {
            return p;
        }
        match m {
            Mutation::Cr60(cr_60::M::SpellIsManaAbility)
            | Mutation::TrigFaces(trig_faces::M::AdventureCopyUsesCreature) => {
                Self::w1(false, false, false)
            }
            // Program-, setup-, op- or choice-only groups: no before/after hooks.
            Mutation::None
            | Mutation::Start(_)
            | Mutation::Cast(_)
            | Mutation::TrigFaces(_)
            | Mutation::Statics(_)
            | Mutation::Tokens(_)
            | Mutation::Flow(_)
            | Mutation::Cr23(_)
            | Mutation::Cr60(_)
            | Mutation::Cr61(_)
            | Mutation::Cr613(_)
            | Mutation::Cr8903(_)
            | Mutation::Cr609Impossible(_)
            | Mutation::Cr701Scry(_)
            | Mutation::Cr701Surveil(_)
            | Mutation::Cr701Search(
                cr_701_search::M::SearchIgnored
                | cr_701_search::M::SearchFilterIgnored
                | cr_701_search::M::SearchMustFind,
            )
            | Mutation::Cr401Order(_)
            | Mutation::Cr402Players(_)
            | Mutation::Cr2Layers(_)
            | Mutation::Cr2Damage(_)
            | Mutation::Life(life::M::DepartedLifeReadsZero)
            | Mutation::Attach(
                attach::M::AttachIgnored
                | attach::M::EquipAnyTime
                | attach::M::AuraNotAura
                | attach::M::EquipmentAsAura
                | attach::M::AuraUntargeted
                | attach::M::EnchantOpponentTargetsSelf
                | attach::M::EquipExcludesSource
                | attach::M::AuraHostControllerIgnored,
            ) => Self::NONE,

            // Wave-1 groups with before/after hooks, by snapshot need.
            Mutation::Replace(
                replace::M::RegenStaysUntapped
                | replace::M::RegenKeepsDamage
                | replace::M::RegenStaysInCombat,
            ) => Self::w1(true, false, false),
            Mutation::Rules(_)
            | Mutation::Replace(_)
            | Mutation::Leave(_)
            | Mutation::Keyword(_)
            | Mutation::Commander(_)
            | Mutation::Effects(_)
            | Mutation::Mana(_)
            | Mutation::Cr1a(_)
            | Mutation::Attach(attach::M::RolePerHostOnly) => Self::w1(false, false, false),
            Mutation::Cr702a(_) | Mutation::Cr702b(_) => Self::NONE,
            Mutation::Life(_) => Self::w1(false, true, false),
            Mutation::Moves(_) => Self::w1(true, false, true),
            Mutation::Copies(_)
            | Mutation::Attach(_)
            | Mutation::Control(_)
            | Mutation::Words(words::M::PaidToExile)
            | Mutation::Cr701(_) => Self::w1(true, false, false),
            Mutation::Words(_) => Self::NONE,
            Mutation::Combat(_)
            | Mutation::Owed(_)
            | Mutation::Cr1b(_)
            | Mutation::Cr45(_)
            | Mutation::Cr7037(_) => Self::w1(true, true, false),

            // Wave-2 `ext` groups with before/after hooks.
            Mutation::Cr2Combat(_) => Self::ext(false, false, false),
            Mutation::Cr2Turns(_)
            | Mutation::Cr2Choose(_)
            | Mutation::Cr2Delayed(_)
            | Mutation::Cr2Queries(_) => Self::ext(false, false, true),
            Mutation::Cr2Game(_) => Self::ext(false, true, true),
            Mutation::Cr608CopyToken(_)
            | Mutation::Cr608TargetLki(_)
            | Mutation::Cr2Pwbattle(_)
            | Mutation::Cr2Costs(_)
            | Mutation::Cr2Tokens(_)
            | Mutation::Cr2Layouts(_)
            | Mutation::Cr701Search(cr_701_search::M::SearchLooksAtMatchesOnly) => {
                Self::ext(true, false, false)
            }
            Mutation::Cr2Status(_) | Mutation::Cr2Objects(_) => Self::ext(true, false, true),
            Mutation::Cr2Keywords(_) => Self::ext(true, true, true),

            // `+ PLAN` groups (the M1 lane stubs of SEAM-M1) answered from
            // their own file above.
            _ => Self::NONE,
        }
    }
}

/// What a mutation saw before an action ran.
#[derive(Default)]
pub(super) struct Before {
    slots: Vec<Slot>,
    lives: Vec<i32>,
    /// The drawing seat's library, top first.
    library: Vec<u16>,
    /// The action was a decision verb (`control`), not an `op`.
    decided: bool,
    /// Facts hidden from this verb, restored after it.
    hidden: Hidden,
    /// Turns begun before the action.
    turns: u32,
    /// `ShieldUse` events logged before the action (CR 701.19a mutants).
    shield_uses: u32,
    /// The turn's step (`dsl::STEPS` index) before the action.
    cursor: u8,
    /// The turn plan's step counter (`turn_plan.step_no`) before the action.
    step_no: u8,
    /// Each seat's `mana_pool` before the action (`PoolKeptBetweenSteps` only).
    mana_pools: Vec<[u8; 64]>,
    /// Commander markers hidden from the action (903.9b broken).
    cmdr_hid: Vec<(usize, u8)>,
    /// What the scen-owed mutations hid or saw.
    owed: owed::Owed,
    /// What the `cr_1b` mutations saw.
    cr: cr_1b::Saved,
    /// What the CR 400 to 514 lane saw.
    cr45: cr_4_5::Saved,
    /// What the attachment/Role mutations changed before the action.
    attach: attach::Saved,
    /// What the active wave-2 group saved (`hooks::Hooks::before`).
    ext: Option<Box<dyn std::any::Any>>,
}

impl Mutation {
    /// The name every engine call of this wrong engine turns on
    /// (`gx_state::mutant::with`): its engine point, else
    /// `gx_state::mutant::WRONG_ENGINE`, so the real engine's debug checks of
    /// its callers stand down while hooks break the store from outside
    /// (`gx_state::mutant::any`); `None` for the real engine.
    pub fn switch(self) -> Option<&'static str> {
        if self == Mutation::None {
            return None;
        }
        self.engine_point().or(Some(gx_state::mutant::WRONG_ENGINE))
    }
}

impl<G: Layout> Game<G> {
    /// A decision verb the mutation answers itself: `Some` when it did.
    pub(super) fn mutate_decide(&mut self, a: &Action) -> Option<u32> {
        let ignored = match self.mutation {
            Mutation::PassIgnored => a.verb == Verb::Pass,
            Mutation::ConcedeIgnored => a.verb == Verb::Concede,
            _ => false,
        };
        if ignored {
            return Some(1);
        }
        self.wrong_seat_answers(a)
    }

    /// The legal index answered for the chosen `index` of `dec`: a
    /// replacement choice (CR 616.1, `replace`), a target, an announcement
    /// or a share, as the mutation misreads it.
    pub(super) fn mutate_choice(
        &mut self,
        dec: &gx_core::control::Decision,
        index: u32,
        replace: bool,
        kind: Kind,
    ) -> u32 {
        let count = u32::from(dec.count);
        let kind = match (kind, self.mutation) {
            (Kind::Verb, Mutation::ShareShifted)
                if matches!(
                    gx_core::control::cast::asked(&mut *self.g, &self.prog, dec.frame),
                    Some(gx_core::control::cast::Asked::Share)
                ) =>
            {
                Kind::Share
            }
            // CR 601.2b: the way that a choice of costs is paid is announced, and so is
            // the value of X.
            (Kind::Verb, Mutation::AnnounceIgnored)
                if self.cast_choice_pending().unwrap_or(false)
                    || matches!(
                        gx_core::control::cast::asked(&mut *self.g, &self.prog, dec.frame),
                        Some(gx_core::control::cast::Asked::X)
                    ) =>
            {
                Kind::Announce
            }
            _ => kind,
        };
        if let Some(i) = self.mutation.ext_choice(index, count, kind) {
            return i;
        }
        let m = match kind {
            _ if replace
                || dec.topic == gx_core::control::Topic::Replacement
                || self.mutation == Mutation::ReplaceChoiceIgnored && self.asks_mana_type(dec) =>
            {
                Mutation::ReplaceChoiceIgnored
            }
            Kind::Target => Mutation::TargetIgnored,
            Kind::Announce => Mutation::AnnounceIgnored,
            Kind::Block => Mutation::BlockChoiceIgnored,
            Kind::Cost => Mutation::CostChoiceIgnored,
            Kind::Share if self.mutation == Mutation::ShareShifted => {
                return index.saturating_sub(1);
            }
            _ => return index,
        };
        if self.mutation == m && count > 1 {
            (index + 1) % count
        } else {
            index
        }
    }

    /// The store as the mutation needs it, before an action.
    pub(super) fn before(&mut self, code: Option<Opcode>, regs: &[u32; 8]) -> Option<Before> {
        let plan = self.hooks;
        if !plan.active {
            return None;
        }
        let decided = code.is_none();
        let mut b = Before {
            decided,
            turns: self.log.of(gx_state::event::EventKind::TurnBegin as u8),
            shield_uses: self.log.of(gx_state::event::EventKind::ShieldUse as u8),
            ..Before::default()
        };
        let seat = regs[0] as usize;
        if plan.library && code == Some(Opcode::Draw) && seat < self.seats as usize {
            let zn = zone::library(seat);
            let r = self.g.regions();
            b.library = zone::segment(r.order, r.zones, r.index, zn).to_vec();
        }
        if plan.ext {
            if plan.ext_before {
                b.ext = self.ext_before(code, regs);
            }
        } else {
            self.before_w1(code, regs, decided, &mut b)?;
        }
        let r = self.g.regions();
        if plan.slots {
            b.slots = r.slots.to_vec();
        }
        if plan.lives {
            b.lives = r.seats.iter().map(|s| s.life).collect();
        }
        b.cursor = r.turn_plan.cursor;
        b.step_no = r.turn_plan.step_no;
        Some(b)
    }

    fn before_w1(
        &mut self,
        code: Option<Opcode>,
        regs: &[u32; 8],
        decided: bool,
        b: &mut Before,
    ) -> Option<()> {
        match self.mutation {
            Mutation::Replace(replace::M::RegenTapsTapped) => self.regen_untap_tapped(),
            Mutation::Replace(_) if decided => {
                // A refusal here shows as the verb's own refusal.
                self.skip_restart().ok()?;
            }
            Mutation::Rules(_) if decided => b.hidden = self.hide(),
            Mutation::Commander(_) => b.cmdr_hid = self.commander_before(),
            Mutation::Owed(_) => b.owed = self.owed_before(code, regs),
            Mutation::Cr1b(_) => b.cr = self.cr_1b_before(code),
            Mutation::Cr45(_) => b.cr45 = self.cr45_before(decided),
            Mutation::Attach(_) => b.attach = self.attach_before(),
            Mutation::Mana(_) => b.mana_pools = self.mana_before(),
            _ => {}
        }
        Some(())
    }

    /// Breaks the store after an action: only the active group's hook runs.
    pub(super) fn after(&mut self, b: Option<Before>) -> Result<(), Refusal> {
        let Some(b) = b else { return Ok(()) };
        if self.hooks.ext {
            return self.ext_after(&b);
        }
        self.after_w1(&b)
    }

    fn after_w1(&mut self, b: &Before) -> Result<(), Refusal> {
        match self.mutation {
            Mutation::Rules(_) => {
                self.unhide(&b.hidden);
                self.turn_mutation(b.turns);
            }
            Mutation::Replace(_) => self.replace_after(b)?,
            Mutation::Life(_) => self.life_after(b),
            Mutation::Moves(_) => self.moves_after(b)?,
            Mutation::Leave(_) => {}
            Mutation::Combat(_) => self.combat_after(b),
            Mutation::Keyword(_) => self.keyword_after(),
            Mutation::Copies(_) => self.copies_after(b),
            Mutation::Commander(_) => self.commander_after(&b.cmdr_hid),
            Mutation::Attach(_) => self.attach_after(b)?,
            _ => return self.after_w1_tail(b),
        }
        Ok(())
    }

    fn after_w1_tail(&mut self, b: &Before) -> Result<(), Refusal> {
        match self.mutation {
            Mutation::Owed(_) => self.owed_after(b)?,
            Mutation::Control(_) => self.control_after(b),
            Mutation::Words(_) => self.words_after(b)?,
            Mutation::Effects(_) => self.effects_after(),
            Mutation::Mana(_) => self.mana_after(b),
            Mutation::Cr1a(_) => self.cr_1a_after(b)?,
            Mutation::Cr1b(_) => self.cr_1b_after(b)?,
            Mutation::Cr45(_) => self.cr45_after(b),
            Mutation::Cr60(_) => self.cr_60_after()?,
            Mutation::TrigFaces(_) => self.trig_faces_after(),
            Mutation::Cr701(_) => self.cr_701_after(b)?,
            Mutation::Cr7037(_) => self.cr_703_7_after(b)?,
            _ => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod hook_plan_tests;
