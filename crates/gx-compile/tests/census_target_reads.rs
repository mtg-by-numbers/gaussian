//! The target-information census (TLKI-e; CR 608.2b, 608.2h), printed: over every body of the
//! pinned release's pool that `gx_compile::routine` compiles, count the bodies that announce two or
//! more targets (CR 601.2c) and read information about a target: an `Expr::Of(_, Target(i))`
//! (power, toughness or mana value), a `PlayerRef::ControllerOf(Target(i))` or a
//! `PlayerRef::OwnerOf(Target(i))` — the three reads `routine::targets::info_mask` names, walked
//! here over the `gx_ir` body itself because that mask is private, `Modal`, `May`, `If`,
//! `ChooseOne`, `Reflexive` and `ForEachPlayer` included.
//!
//! A target that left before its spell resolved is illegal at resolution (CR 608.2b): the spell
//! still resolves for its other targets, the illegal one is not affected, but the effect may still
//! need information about it. Option A (D-LKI1) captures a target's last known information only
//! when it leaves *during* its resolution, because the `Resolve` frame does not exist before. So
//! any body counted here would need option B of `design-target-lki-1202.md` (a stack-lifetime
//! capture held by the stack object).
//!
//! The count is above zero, so the census prints and does not assert the rule: a body counted is a
//! rule this engine lacks, and the fix is an owner decision (D-LKI2). It asserts only that it still
//! counts something. It prints `census: target-read <kind> <bodies>`; without the release it skips.

gx_alloc::install!();
use gx_compile::filter::Subtypes;
use gx_compile::routine;
use gx_front::{lower, ogram};
use gx_ir::ability::Ability;
use gx_ir::arith::Expr;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::discard::Discard;
use gx_ir::effect::{Body, Effect, Recipient};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation};
use gx_ir::flow::{Cond, Measure};
use gx_ir::library::{Chosen, Library, Pair};
use gx_ir::secret::{Answer, Secret};
use gx_ir::tokens::EnterState;
use gx_ir::value::Value;

#[path = "census_target_reads/asof.rs"]
mod asof;
#[path = "census_target_reads/costs.rs"]
mod costs;
use costs::{cost, library};

/// Which information about a target a body reads (the three kinds printed).
#[derive(Default, Clone, Copy)]
struct Reads {
    /// `Expr::Of(_, Target(i))`: power, toughness or mana value.
    of: bool,
    /// `PlayerRef::ControllerOf(Target(i))`.
    controller: bool,
    /// `PlayerRef::OwnerOf(Target(i))`.
    owner: bool,
}

impl Reads {
    fn any(self) -> bool {
        self.of || self.controller || self.owner
    }
}

/// The reads found in one body.
#[derive(Default)]
struct Seen {
    /// The announced target count (CR 601.2c).
    targets: usize,
    reads: Reads,
    /// Every object reference met, in body order.
    refs: Vec<ObjRef>,
    /// Whether a reflexive trigger's body is left to `inner` instead of walked.
    split: bool,
    /// The reflexive bodies left unwalked.
    inner: Vec<Body>,
}

impl Seen {
    /// Records a read of target `i`: only an announced target counts (a loop member is not one).
    fn note(&mut self, i: u8, kind: fn(&mut Reads)) {
        if usize::from(i) < self.targets {
            kind(&mut self.reads);
        }
    }
}

/// The reads `b` makes of its own targets (CR 608.2h).
fn reads_of(b: &Body) -> Reads {
    let mut seen = Seen {
        targets: b.targets.len(),
        ..Seen::default()
    };
    effects(&b.effects, &mut seen);
    seen.reads
}

fn note_of(r: &mut Reads) {
    r.of = true;
}

fn note_controller(r: &mut Reads) {
    r.controller = true;
}

fn note_owner(r: &mut Reads) {
    r.owner = true;
}

fn obj_ref(o: ObjRef, seen: &mut Seen) {
    seen.refs.push(o);
    match o {
        ObjRef::Target(i) | ObjRef::HostOfTarget(i) | ObjRef::SourceOf(i) => seen.note(i, |_| {}),
        ObjRef::HostOfSourceHost
        | ObjRef::GrantingObject
        | ObjRef::EventOther
        | ObjRef::Bound(_)
        | ObjRef::HostOfBound(_) => {}
        ObjRef::RingBearer => {}
        ObjRef::Paid(_) | ObjRef::Source | ObjRef::AttachedToSource => {}
        ObjRef::SourceCard | ObjRef::AttachedToSourceLki => {}
        // Seam M1-IR2 (M1L-19).
        ObjRef::TargetBecame(i) => seen.note(i, |_| {}),
        ObjRef::SourceBecame
        | ObjRef::EventDestination
        | ObjRef::EventSubject
        | ObjRef::EventSpellSoleTarget
        | ObjRef::Manifested(_)
        | ObjRef::Exiled(_)
        | ObjRef::Returned(_)
        | ObjRef::Moved(_)
        | ObjRef::Picked(_) => {}
    }
}

/// A filter's relation atom: `Relation::TargetPlayer(i)` names player target `i`, not an
/// object; the controller of an object and whom it attacks name that object.
fn relation(r: Relation, seen: &mut Seen) {
    match r {
        Relation::TargetPlayer(i) => seen.note(i, |_| {}),
        Relation::ControllerOf(o) => player_ref(PlayerRef::ControllerOf(o), seen),
        Relation::DefendingPlayerOf(o) => player_ref(PlayerRef::DefendingPlayerOf(o), seen),
        _ => {}
    }
}

fn player_ref(p: PlayerRef, seen: &mut Seen) {
    match p {
        PlayerRef::Target(i) => seen.note(i, |_| {}),
        PlayerRef::ControllerOf(o) => {
            obj_ref(o, seen);
            if let ObjRef::Target(i) = o {
                seen.note(i, note_controller);
            }
        }
        PlayerRef::OwnerOf(o) => {
            obj_ref(o, seen);
            if let ObjRef::Target(i) = o {
                seen.note(i, note_owner);
            }
        }
        PlayerRef::DefendingPlayerOf(o) | PlayerRef::EnchantedBy(o) => obj_ref(o, seen),
        // You, Bound, EventSubject, GiftedPlayer, ActivePlayer, Held.
        _ => {}
    }
}

fn player_set(p: &PlayerSet, seen: &mut Seen) {
    match p {
        PlayerSet::One(x) | PlayerSet::Opponents(x) | PlayerSet::OpponentsExcept(x) => {
            player_ref(*x, seen);
        }
        PlayerSet::All => {}
    }
}

fn obj_set(s: &ObjSet, seen: &mut Seen) {
    match s {
        ObjSet::One(o) => obj_ref(*o, seen),
        ObjSet::Zone {
            players, filter: f, ..
        } => {
            if let Some(p) = players {
                player_set(p, seen);
            }
            filter(f, seen);
        }
        ObjSet::Union(arms) => {
            for a in arms {
                obj_set(a, seen);
            }
        }
        ObjSet::EventGroup
        | ObjSet::Created(_)
        | ObjSet::Moved(_)
        | ObjSet::Found(_)
        | ObjSet::MovedBefore(..)
        | ObjSet::Held
        | ObjSet::RunWord
        | ObjSet::Affected(_)
        | ObjSet::Entering(_) => {}
        ObjSet::MovedWhere(_, f) | ObjSet::EventGroupWhere(f) => filter(f, seen),
        ObjSet::ChosenUpTo(x) => obj_set(&x.set, seen),
        ObjSet::Without(all, those) => {
            obj_set(all, seen);
            obj_set(those, seen);
        }
        ObjSet::CreatedWhere(_, f) => filter(f, seen),
        ObjSet::Top(x) => {
            player_ref(x.player, seen);
            value(&x.n, seen);
        }
    }
}

fn recipient(r: &Recipient, seen: &mut Seen) {
    match r {
        Recipient::Target(i) => seen.note(*i, |_| {}),
        Recipient::Objects(s) | Recipient::Live(s) => obj_set(s, seen),
        Recipient::Players(p) => player_set(p, seen),
        Recipient::AttackedBy(o) => obj_ref(*o, seen),
        Recipient::PlayerOrPlaneswalker(p) => player_ref(*p, seen),
    }
}

fn filter(f: &Filter, seen: &mut Seen) {
    match f {
        Filter::AllOf(v) | Filter::AnyOf(v) => v.iter().for_each(|x| filter(x, seen)),
        Filter::SharesWithSet(_, s) | Filter::SharesWithOther(_, s) => obj_set(s, seen),
        Filter::Not(x)
        | Filter::AttachedToMatching(x)
        | Filter::HasAttached(x)
        | Filter::HasTargetMatching(x)
        | Filter::NthCast(x, _)
        | Filter::AbilityOf(x) => filter(x, seen),
        Filter::SameObject(o)
        | Filter::AttachedTo(o)
        | Filter::BlockedBy(o)
        | Filter::BlockingObject(o)
        | Filter::WasDealtDamageBy(o)
        | Filter::DealtDamageTo(o)
        | Filter::Crewed(_, o)
        | Filter::CrewedBy(_, o)
        | Filter::SharesNameWith(o)
        | Filter::SharesWith(_, o) => {
            obj_ref(*o, seen);
        }
        Filter::Player(q) => {
            if let Some(x) = q.counts() {
                filter(x, seen);
            }
        }
        Filter::CombatHistory(h) => h.with.iter().for_each(|o| obj_ref(*o, seen)),
        Filter::WordPlace(k) | Filter::Alike { first: k, .. } => obj_ref(ObjRef::Target(*k), seen),
        Filter::Compare(_, _, v) | Filter::Counters { value: v, .. } => value(v, seen),
        Filter::Controller(r)
        | Filter::Owner(r)
        | Filter::AttackingPlayer(r)
        | Filter::AttackingPlayerOrWalker(r) => relation(*r, seen),
        Filter::Any
        | Filter::Type(_)
        | Filter::Subtype(_)
        | Filter::Named(_)
        | Filter::Nameless
        | Filter::Supertype(_)
        | Filter::Colour(_)
        | Filter::Colourless
        | Filter::Multicoloured
        | Filter::Zone(_)
        | Filter::Tapped
        | Filter::Attacking
        | Filter::Blocking
        | Filter::Token
        | Filter::Card
        | Filter::Permanent
        | Filter::Keyword(_)
        | Filter::Spell
        | Filter::StackAbility(_)
        | Filter::HasTargetPlayer(_)
        | Filter::SingleTarget
        | Filter::OneSameTarget
        | Filter::Commander
        | Filter::ChosenType
        | Filter::ChosenColour
        | Filter::ChosenName
        | Filter::ChosenQuality(_)
        | Filter::Parity(..)
        | Filter::CounterParity(_)
        | Filter::ExiledWith { .. }
        | Filter::AttackedControllerThisCombat
        | Filter::DealtDamageToControllerBySource
        | Filter::ConvokedSource
        | Filter::SharesColourAmong(_)
        | Filter::Transformed
        | Filter::FaceDown
        | Filter::Unblocked
        | Filter::HadToAttack
        | Filter::Blocked
        | Filter::Goaded
        | Filter::Alone
        | Filter::Designated(_)
        | Filter::PowerVsToughness(_)
        | Filter::TotalSize(..)
        | Filter::BaseSize(..)
        | Filter::EnteredThisTurn
        | Filter::WasDealtDamageThisTurn
        | Filter::AttackedThisTurn
        | Filter::DealtDamageThisTurn
        | Filter::ActivatedThisTurn
        | Filter::Modified
        | Filter::Equipped
        | Filter::Enchanted
        | Filter::IsAttached
        | Filter::WasCast
        | Filter::WasCastByYou
        | Filter::HasFamily(_)
        | Filter::DealtDamageToPlayer { .. }
        | Filter::CountersPut { .. }
        | Filter::Paired { .. }
        | Filter::AttackedLastTurn { .. }
        | Filter::HasDealtDamage { .. }
        | Filter::CreatedWith
        | Filter::ThisTurn(_)
        | Filter::Stickered(_)
        | Filter::CastFrom(_)
        | Filter::EnteredFrom(_)
        | Filter::ManaWasSpent
        | Filter::Warped
        | Filter::ArrivedThisTurn(_)
        | Filter::AttachedToPlayer(_) => {}
        Filter::ControllerHas { filter: x, .. } => filter(x, seen),
    }
}

fn value(v: &Value, seen: &mut Seen) {
    match v {
        Value::Fixed(_) | Value::X | Value::Bound(_) | Value::Kicks => {}
        Value::Share(i) => seen.note(*i, |_| {}),
        Value::Count(s) => obj_set(s, seen),
        Value::When(c, n) => {
            cond(c, seen);
            value(n, seen);
        }
        Value::Expr(e) => match &**e {
            Expr::WereAttached(f) => filter(f, seen),
            Expr::Mul(a, b)
            | Expr::Add(a, b)
            | Expr::Sub(a, b)
            | Expr::Div(a, b, _)
            | Expr::Max(a, b)
            | Expr::Min(a, b)
            | Expr::Pow(a, b) => {
                value(a, seen);
                value(b, seen);
            }
            Expr::Most(_, s)
            | Expr::Least(_, s)
            | Expr::Sum(_, s)
            | Expr::Distinct(s, _)
            | Expr::ManaSymbols(_, s)
            | Expr::CountersIn(_, s)
            | Expr::DoorsOf(s)
            | Expr::LargestGroup(s, _) => obj_set(s, seen),
            Expr::Players(p) => player_set(p, seen),
            Expr::Life(p)
            | Expr::PartySize(p)
            | Expr::Unspent(p)
            | Expr::OpponentsAttacked(p)
            | Expr::OpponentsAttackedThisCombat(p) => player_ref(*p, seen),
            Expr::DungeonsCompleted(p) | Expr::Speed(p) | Expr::Secret(Answer::Of(p) | Answer::ForPlayer(p)) => player_ref(*p, seen),
            Expr::Hurt(_, Some(p)) => player_ref(*p, seen),
            Expr::IdentityColours(_)
            | Expr::PlayersLost
            | Expr::EventAmount
            | Expr::CastSpellX
            | Expr::CastInstantsBefore { .. }
            | Expr::RollDie(_)
            | Expr::PickNumber(..)
            | Expr::ChosenNumber
            | Expr::ChosenColour
            | Expr::Secret(Answer::Highest | Answer::Lowest | Answer::Times(_))
            | Expr::Performed(_)
            | Expr::Hurt(_, None)
            | Expr::Excess(..)
            | Expr::Devotion(_)
            | Expr::TimesMutated
            | Expr::TimesResolved
            | Expr::TimesActivated
            | Expr::LowestLife
            | Expr::AmongPlayers(..)
            | Expr::SpellsLastTurnMax
            | Expr::ConvokeCount(_)
            | Expr::SubjectCountersLki(_)
            | Expr::Watched { .. }
            | Expr::DealtBy { .. }
            | Expr::WatchedBy { .. }
            | Expr::Earlier(..) => {}
            Expr::StartingLife(p)
            | Expr::CommanderCasts(p)
            | Expr::StickerTotal(_, p)
            | Expr::AtTurnStart(_, p) => player_ref(*p, seen),
            Expr::DealtTo { to, by, .. } => {
                obj_ref(*to, seen);
                by.iter().for_each(|p| player_ref(*p, seen));
            }
            Expr::OpponentsWithMore(m) | Expr::OpponentsWithFewer(m) => measure(m, seen),
            Expr::PlayersWho(x) => cond(&x.cond, seen),
            Expr::TurnHistory(p, _) | Expr::PlayerCounters(_, p) => player_set(p, seen),
            Expr::Of(_, o)
            | Expr::CountersOn(_, o)
            | Expr::CrewedBy(o) | Expr::Devoured(o) | Expr::NameStickers(_, o)
            | Expr::CommanderCastsOf(o)
            | Expr::ManaSpent(o, _)
            | Expr::ManaSpentFrom(o, _)
            | Expr::ManaSpentColours(o)
            | Expr::ManaSpentMaxColour(o) => {
                obj_ref(*o, seen);
                if let ObjRef::Target(i) = *o {
                    seen.note(i, note_of);
                }
            }
        },
    }
}

fn cond(c: &Cond, seen: &mut Seen) {
    match c {
        Cond::Compare(a, _, b) => {
            value(a, seen);
            value(b, seen);
        }
        Cond::SomePlayer(x) => cond(&x.cond, seen),
        Cond::Is(o, f) => {
            obj_ref(*o, seen);
            filter(f, seen);
        }
        Cond::DayNight(_) | Cond::FlipWon => {}
        Cond::FlipWonBy(p) | Cond::Kept(p) => player_ref(*p, seen),
        Cond::Not(x) | Cond::OnEvent(x) => cond(x, seen),
        Cond::Can(e) => effect(e, seen),
        Cond::All(v) | Cond::Any(v) => {
            for x in v {
                cond(x, seen);
            }
        }
        Cond::Paid(_) | Cond::Kicked | Cond::KickedWith(_) | Cond::GiftPromised => {}
        Cond::OpponentHasMore(m) => measure(m, seen),
        Cond::Leads(p, m) => {
            player_ref(*p, seen);
            measure(m, seen);
        }
        Cond::Prime(n) => value(n, seen),
        Cond::Holds(_, p)
        | Cond::MaxSpeed(p)
        | Cond::AttacksEnchanted(p)
        | Cond::SorceryTime(p) => player_ref(*p, seen),
        Cond::HighestAmong(_, f) => filter(f, seen),
        Cond::SubjectHadCounters | Cond::SubjectCounters(..) | Cond::LibrarySearched => {}
        Cond::EventSubjectIs(f) => filter(f, seen),
        Cond::Caused(_, f) => f.iter().for_each(|f| filter(f, seen)),
        Cond::DuringStep(_)
        | Cond::DuringCombat
        | Cond::During(..)
        | Cond::FirstTurns(_)
        | Cond::FirstStepDraw => {}
        Cond::ActivePlayerIs(p) => player_ref(*p, seen),
        Cond::SamePlayer(a, b) => {
            player_ref(*a, seen);
            player_ref(*b, seen);
        }
        // M1P-5c: a tally of the opponents names no target.
        Cond::OpponentHistory(_, _, n) | Cond::OpponentCounters(_, _, n) => value(n, seen),
        // CR 702.30a, 702.74a: the echo-due mark and the alternative cost name no target.
        Cond::EchoDue
        | Cond::AltCostPaid(_)
        | Cond::SourceCast(_)
        | Cond::SourceCastByYou(_)
        | Cond::SpellCastFrom(_)
        | Cond::SpellCastFromCaster(_)
        | Cond::Renowned
        | Cond::TributeNotPaid
        | Cond::DeclaredAttacker
        | Cond::Crafting
        | Cond::DefenderHasMostLife
        | Cond::OpponentCount(..)
        | Cond::DefenderCount(..)
        | Cond::PlayerAttackedYou { .. } => {}
    }
}

fn measure(m: &Measure, seen: &mut Seen) {
    if let Measure::Count(f) = m {
        filter(f, seen);
    }
}

/// What is attached goes on.
fn attach_host(h: &gx_ir::effect::AttachHost, seen: &mut Seen) {
    match h {
        gx_ir::effect::AttachHost::Object(o) => obj_ref(*o, seen),
        gx_ir::effect::AttachHost::Player(p) => player_ref(*p, seen),
        gx_ir::effect::AttachHost::Among(s) | gx_ir::effect::AttachHost::Each(s) => {
            obj_set(s, seen)
        }
    }
}

fn damage_excess(source: &ObjRef, to: &ObjRef, amount: &Value, seen: &mut Seen) {
    obj_ref(*source, seen);
    obj_ref(*to, seen);
    value(amount, seen);
}

fn effects(list: &[Effect], seen: &mut Seen) {
    for e in list {
        effect(e, seen);
    }
}

fn effect(e: &Effect, seen: &mut Seen) {
    match e {
        Effect::Damage { to, amount } | Effect::PreventNext { to, amount } => {
            recipient(to, seen);
            value(amount, seen);
        }
        Effect::RedirectNext { shield, .. } => effect(shield, seen),
        Effect::NextTimeFrom(x) => {
            match &x.from {
                gx_ir::shield::NextSource::Chosen(f) => filter(f, seen),
                gx_ir::shield::NextSource::Object(o) => obj_ref(*o, seen),
            }
            if let Some(to) = &x.to {
                recipient(to, seen);
            }
        }
        Effect::PreventNextFromChosenSource { sources, to } => {
            filter(sources, seen);
            if let Some(to) = to {
                recipient(to, seen);
            }
        }
        Effect::DamageFrom { source, to, amount } => {
            obj_ref(*source, seen);
            recipient(to, seen);
            value(amount, seen);
        }
        Effect::DamageExcess { source, to, amount } => damage_excess(source, to, amount, seen),
        Effect::FightEach { fighters, others } => {
            obj_set(fighters, seen);
            obj_set(others, seen);
        }
        Effect::Destroy(s)
        | Effect::DestroyNoRegen(s)
        | Effect::Counter(s, _)
        | Effect::Move(s, _) => obj_set(s, seen),
        Effect::CounterWhen { on, when, .. } => {
            obj_set(on, seen);
            filter(when, seen);
        }
        Effect::PutSticker(x) => {
            player_ref(x.who, seen);
            obj_set(&x.on, seen);
        }
        Effect::Tap(s)
        | Effect::Untap(s)
        | Effect::Regenerate(s)
        | Effect::CantBeRegenerated(s)
        | Effect::RemoveDamage(s)
        | Effect::Transform(s)
        | Effect::Convert(s)
        | Effect::Flip(s)
        | Effect::UnlockDoor(s)
        | Effect::LockOrUnlockDoor(s)
        | Effect::Prepare(s)
        | Effect::Unprepare(s) => obj_set(s, seen),
        Effect::ReselectAttack(o, _)
        | Effect::Explore(o)
        | Effect::BecomeBlocked(o)
        | Effect::RemoveFromCombat(o) => obj_ref(*o, seen),
        Effect::ExchangeControl(a, b) => {
            obj_ref(*a, seen);
            obj_ref(*b, seen);
        }
        Effect::ExchangeLife(p, with) => {
            player_ref(*p, seen);
            match with {
                gx_ir::effect::LifeFor::Life(q) => player_ref(*q, seen),
                gx_ir::effect::LifeFor::Power(o) | gx_ir::effect::LifeFor::Toughness(o) => {
                    obj_ref(*o, seen)
                }
            }
        }
        Effect::TapAnyNumber { set, .. } | Effect::PutWithCounter { set, .. } => obj_set(set, seen),
        Effect::PutOntoBattlefieldWithCounters {
            set,
            controller,
            count,
            ..
        } => {
            obj_set(set, seen);
            player_ref(*controller, seen);
            value(count, seen);
        }
        Effect::AddCounters { on, count, .. } | Effect::RemoveCounters(on, _, count) => {
            obj_set(on, seen);
            value(count, seen);
        }
        Effect::LosePlayerCounters(p, _) => player_set(p, seen),
        Effect::Draw(p, n)
        | Effect::GainLife(p, n)
        | Effect::LoseLife(p, n)
        | Effect::SetLife(p, n)
        | Effect::Mill(p, n)
        | Effect::PutPlayerCounters {
            players: p,
            count: n,
            ..
        } => {
            player_set(p, seen);
            value(n, seen);
        }
        Effect::AddMana(_)
        | Effect::AddManaChoice { .. }
        | Effect::AddManaMore(_)
        | Effect::AddManaDifferent(_)
        | Effect::AddManaDifferentMore(_) => {}
        Effect::AddManaEachColour(set) => obj_set(set, seen),
        Effect::AddManaCounted { count, .. } | Effect::AddManaCountedEach { count, .. } => {
            value(count, seen)
        }
        Effect::CreateTokens(k) | Effect::CreateTokenAndAttach(k) => {
            player_ref(k.who, seen);
            value(&k.count, seen);
        }
        Effect::CreateTokensSized(k, (p, n)) => {
            player_ref(k.who, seen);
            value(&k.count, seen);
            value(p, seen);
            value(n, seen);
        }
        Effect::TokensEnter(x) => {
            effects(std::slice::from_ref(&x.make), seen);
            match x.state {
                EnterState::Attacking(at) => at.iter().for_each(|p| player_ref(*p, seen)),
                EnterState::AttackingOrWalker(p) | EnterState::AttachedToPlayer(p) => {
                    player_ref(p, seen);
                }
                EnterState::Blocking(o) | EnterState::AttachedTo(o) => obj_ref(o, seen),
            }
        }
        Effect::CreateTokenCopiesEach(k) => {
            obj_set(&k.of, seen);
            player_ref(k.who, seen);
        }
        Effect::PutAttached {
            set,
            controller,
            host,
        } => {
            obj_set(set, seen);
            player_ref(*controller, seen);
            attach_host(host, seen);
        }
        Effect::Continuous(ce) => {
            recipient(&ce.on, seen);
            for ch in &ce.changes {
                match ch {
                    gx_ir::change::Change::PumpExpr { power, toughness } => {
                        value(power, seen);
                        value(toughness, seen);
                    }
                    gx_ir::change::Change::SetBasePtExpr { power, toughness } => {
                        power.iter().chain(toughness).for_each(|v| value(v, seen));
                    }
                    _ => {}
                }
                if let gx_ir::change::Change::CopyOf(of, _) = ch {
                    obj_ref(*of, seen);
                }
                if let gx_ir::change::Change::Rule(r) = ch {
                    match &**r {
                        gx_ir::rule::Rule::MustBlockObject(o) => obj_ref(*o, seen),
                        gx_ir::rule::Rule::MustAttackPlayer(p) => player_ref(*p, seen),
                        _ => {}
                    }
                }
            }
        }
        Effect::If {
            cond: c,
            then,
            otherwise,
        } => {
            cond(c, seen);
            effects(then, seen);
            effects(otherwise, seen);
        }
        Effect::May(v) | Effect::MayOnceEachTurn(v) => effects(v, seen),
        Effect::MayBy(p, v) => {
            player_ref(*p, seen);
            effects(v, seen);
        }
        Effect::MayByElse(p, arms) => {
            player_ref(*p, seen);
            arms.iter().for_each(|v| effects(v, seen));
        }
        Effect::GainControlThen(p, o, v) => {
            player_ref(*p, seen);
            obj_ref(*o, seen);
            effects(v, seen);
        }
        Effect::ChooseOne(arms) | Effect::MayElse(arms) | Effect::MayCast(arms) => {
            arms.iter().for_each(|v| effects(v, seen))
        }
        Effect::ChooseAmongBy(p, lists) => {
            player_ref(*p, seen);
            lists.iter().for_each(|v| effects(v, seen));
        }
        Effect::ChooseAmong(lists) | Effect::ChooseSubset(lists) => {
            lists.iter().for_each(|v| effects(v, seen))
        }
        Effect::Intervening(c) => cond(c, seen),
        Effect::Library(l) => library(l, seen),
        Effect::Modal(m) => m.modes.iter().for_each(|(_, v)| effects(v, seen)),
        #[rustfmt::skip]
        Effect::ModalPick(p) => p.modal.modes.iter().for_each(|(_, v)| effects(v, seen)),
        #[rustfmt::skip]
        Effect::ModalWeighted(p) => p.pick.modal.modes.iter().for_each(|(_, v)| effects(v, seen)),
        Effect::Pay(p) | Effect::PayMust(p) | Effect::PayPerCounter(p, _) => cost(&p.cost, seen),
        Effect::PayBy(p) => {
            player_ref(p.payer, seen);
            cost(&p.pay.cost, seen);
        }
        Effect::ForEachPlayer(x) => effects(&x.body, seen),
        Effect::Repeat(n, v) => {
            value(n, seen);
            effects(v, seen);
        }
        Effect::Again(n) => n.iter().for_each(|n| value(n, seen)),
        Effect::ReduceSpeed {
            player,
            amount,
            floor,
        } => {
            player_ref(*player, seen);
            value(amount, seen);
            value(floor, seen);
        }
        Effect::ForEachObject(x) => {
            obj_set(&x.set, seen);
            effects(&x.body, seen);
        }
        Effect::Discard(d) => match &**d {
            Discard::Cards { players, count, .. } => {
                player_set(players, seen);
                value(count, seen);
            }
            Discard::AnyNumber => {}
            Discard::Objects(s) => obj_set(s, seen),
            Discard::Picked {
                player, filter: f, ..
            } => {
                player_ref(*player, seen);
                filter(f, seen);
            }
            Discard::AllBut { player, keep } => {
                player_ref(*player, seen);
                value(keep, seen);
            }
            Discard::ChosenFromShown {
                chooser,
                from,
                shown,
                filter: f,
                count,
                ..
            } => {
                player_ref(*chooser, seen);
                player_ref(*from, seen);
                shown.iter().for_each(|n| value(n, seen));
                filter(f, seen);
                value(count, seen);
            }
            Discard::ChosenFromHand {
                chooser,
                from,
                filter: f,
                ..
            } => {
                player_ref(*chooser, seen);
                player_ref(*from, seen);
                filter(f, seen);
            }
        },
        Effect::Reveal(s)
        | Effect::AddCountersEach { on: s, .. }
        | Effect::CountersWhole(s, ..) => obj_set(s, seen),
        Effect::Unpreventable(e) => effects(std::slice::from_ref(&**e), seen),
        Effect::BindValue(_, v) => value(v, seen),
        Effect::Amass { who, n, .. } => {
            player_ref(*who, seen);
            value(n, seen);
        }
        Effect::RollDice(x) => {
            player_ref(x.who, seen);
            value(&x.times, seen);
        }
        Effect::FlipCoins(f) => {
            player_ref(f.who, seen);
            if let gx_ir::effect::FlipTimes::Number(n) = &f.times {
                value(n, seen);
            }
        }
        Effect::PickedCounter(x) => {
            use gx_ir::effect::{CounterAct, CounterHolder};
            match x.on {
                CounterHolder::Object(o) => obj_ref(o, seen),
                CounterHolder::Player(p) => player_ref(p, seen),
            }
            if let CounterAct::Move(to) | CounterAct::Missing(to) = x.act {
                obj_ref(to, seen);
            }
        }
        Effect::SharedCounters(x) => {
            obj_set(&x.on, seen);
            value(&x.total, seen);
            x.always.iter().for_each(|o| obj_ref(*o, seen));
        }
        Effect::PutCountersPerColour { on, .. } => obj_set(on, seen),
        Effect::PickedCounters(x) => {
            obj_set(&x.from, seen);
            x.to.iter().for_each(|to| obj_set(to, seen));
            x.most.iter().for_each(|n| value(n, seen));
        }
        Effect::EntersWhen(w) => {
            filter(&w.test, seen);
            for (_, n) in &w.counters {
                value(n, seen);
            }
        }
        Effect::SpellEntersWith(o, _, v) => {
            obj_ref(*o, seen);
            value(v, seen);
        }
        Effect::KeywordAct(a) => match &**a {
            gx_ir::effect::KeywordAct::Connive(o, n) => {
                obj_ref(*o, seen);
                value(n, seen);
            }
            gx_ir::effect::KeywordAct::ExtraTurn(p)
            | gx_ir::effect::KeywordAct::RingTempts(p)
            | gx_ir::effect::KeywordAct::Did(p, _)
            | gx_ir::effect::KeywordAct::AttackNextTurn { player: p, .. }
            | gx_ir::effect::KeywordAct::GetCitysBlessing(p)
            | gx_ir::effect::KeywordAct::OpenAttraction(p)
            | gx_ir::effect::KeywordAct::RollToVisit(p)
            | gx_ir::effect::KeywordAct::KeepChosen(gx_ir::effect::KeptChoice::Player(p))
            | gx_ir::effect::KeywordAct::SkipNext { player: p, .. }
            | gx_ir::effect::KeywordAct::SkipThisTurn { player: p, .. } => player_ref(*p, seen),
            gx_ir::effect::KeywordAct::BecomeDayNight(_)
            | gx_ir::effect::KeywordAct::KeepChosen(_)
            | gx_ir::effect::KeywordAct::TimeTravel
            | gx_ir::effect::KeywordAct::CastKeptCard
            | gx_ir::effect::KeywordAct::Exploit
            | gx_ir::effect::KeywordAct::EndTurn
            | gx_ir::effect::KeywordAct::EndCombat
            | gx_ir::effect::KeywordAct::BecomeCrewed => {}
            gx_ir::effect::KeywordAct::Airbend(o) => obj_ref(*o, seen),
            gx_ir::effect::KeywordAct::Monstrosity(n) | gx_ir::effect::KeywordAct::Evolve(n) => {
                value(n, seen)
            },
            gx_ir::effect::KeywordAct::Suspect(s)
            | gx_ir::effect::KeywordAct::TurnFaceUp(s)
            | gx_ir::effect::KeywordAct::Unattach(s)
            | gx_ir::effect::KeywordAct::BecomeSaddled(s)
            | gx_ir::effect::KeywordAct::BecomeBlocked(s)
            | gx_ir::effect::KeywordAct::Unsuspect(s)
            | gx_ir::effect::KeywordAct::PhaseOut(s)
            | gx_ir::effect::KeywordAct::PhaseOutUntilLeaves { objects: s, .. }
            | gx_ir::effect::KeywordAct::Pair(s)
            | gx_ir::effect::KeywordAct::AirbendEach(s) => obj_set(s, seen),
            gx_ir::effect::KeywordAct::Manifest {
                who,
                library,
                count,
                ..
            } => {
                player_ref(*who, seen);
                if let Some(p) = library {
                    player_ref(*p, seen);
                }
                value(count, seen);
            }
            gx_ir::effect::KeywordAct::AttachChosen {
                what, player, host, ..
            } => {
                obj_set(what, seen);
                player_ref(*player, seen);
                attach_host(host, seen);
            }
            gx_ir::effect::KeywordAct::Clash { with, won, lost } => {
            if let Some(p) = with {
                player_ref(*p, seen);
            }
            effects(won, seen);
            effects(lost, seen);
        }
        gx_ir::effect::KeywordAct::ChosePlayer {
                chooser,
                from,
                gains,
 only,
                ..
            } => {
                player_ref(*chooser, seen);
                player_set(from, seen);
 only.iter().for_each(|(_, k)| cond(k, seen));
                gains.iter().for_each(|s| obj_set(s, seen));
            }
            gx_ir::effect::KeywordAct::CountersOnChosen { set, n, .. } => {
                obj_set(set, seen);
                value(n, seen);
            }
        },
        Effect::BecomeMonarch(p)
        | Effect::TakeInitiative(p)
        | Effect::KeepPlayer(p)
        | Effect::Venture(p) => player_ref(*p, seen),
        Effect::LookAtRandomInHand { player: p, .. } | Effect::LookAtHand(p) => {
            player_ref(*p, seen)
        }
        Effect::LookAtTop { by, whose, .. } => {
            player_ref(*by, seen);
            player_ref(*whose, seen);
        }
        Effect::LookAtObjects(s) => obj_set(s, seen),
        Effect::Sacrifice { players, set, .. }
        | Effect::SacrificeN { players, set, .. }
        | Effect::SacrificeAny { players, set } => {
            player_set(players, seen);
            obj_set(set, seen);
        }
        Effect::PlayCards(p) => {
            obj_set(&p.set, seen);
            player_ref(p.by, seen);
        }
        Effect::MayPlayThisTurn(set, _) | Effect::ExiledGains(set, _) => obj_set(set, seen),
        Effect::PlayGrant(x) => {
            obj_set(&x.cards, seen);
            player_ref(x.play.player, seen);
        }
        Effect::TurnRule(_) | Effect::TurnRuleUntilYourNextTurn(_) => {}
        Effect::SeatAbility(x) => player_ref(x.seat, seen),
        Effect::DelayedTrigger(d) => {
            use gx_ir::ability::Followed;
            match d.subject {
                Some(Followed::Target(i) | Followed::Damaged(i)) => {
                    obj_ref(ObjRef::Target(i), seen);
                }
                Some(Followed::Affected(k)) => obj_set(&ObjSet::Affected(k), seen),
                Some(Followed::Created(_)) | None => {}
            }
            if let Some(s) = &d.hold {
                obj_set(s, seen);
            }
            // CR 603.7c: the player the trigger keeps is read as it is made.
            if let Some(p) = d.player {
                player_ref(p, seen);
            }
            // So is the number it keeps (CR 608.2h).
            if let Some(n) = &d.number {
                value(n, seen);
            }
        }
        Effect::CreateShield(x) => filter(&x.sources, seen),
        // CR 603.12: a reflexive trigger's body is a routine of its own (`inner`).
        Effect::Reflexive { body, .. } if seen.split => {
            // The target that goes along with the trigger is read as this routine makes it.
            if let gx_ir::effect::Carries::Object(o) = body.carries {
                obj_ref(o, seen);
            }
            seen.inner.push((**body).clone());
        }
        Effect::Reflexive { body, .. } => effects(&body.effects, seen),
        Effect::PutFromHand { filter: f, .. } => filter(f, seen),
        Effect::ReturnAfter { objects, until } => {
            obj_set(objects, seen);
            obj_ref(*until, seen);
        }
        // CR 701.34a, 701.36a: proliferate and populate read no target; their
        // player is the ability's controller.
        Effect::Proliferate(_) | Effect::Populate(_) => {}
        Effect::CopySpell(x) => {
            obj_ref(x.spell, seen);
            player_ref(x.controller, seen);
        }
        Effect::ChangeTargets(o) | Effect::MustChangeTarget(o) => obj_ref(*o, seen),
        Effect::CopySpellTo(x) => {
            obj_ref(x.spell, seen);
            player_ref(x.controller, seen);
            match &x.to {
                gx_ir::effect::CopyTo::One(o) => obj_ref(*o, seen),
                gx_ir::effect::CopyTo::Each(set) => obj_set(set, seen),
            }
        }
        Effect::AddCombat { .. }
        | Effect::CreateEmblem(_)
        | Effect::CreateEmblemOf(_)
        | Effect::LoseGame(_)
        | Effect::WinGame(_)
        | Effect::ModesUnchosen { .. }
        | Effect::ChooseCreatureType(_) => {}
        Effect::ChooseCardName(p, _) | Effect::AddPart { whose: p, .. } | Effect::Secret(Secret::Number(p, ..)) => player_ref(*p, seen),
        Effect::Secret(Secret::Reveal) => {}
        Effect::Secret(Secret::Word { by, of, .. }) => {
            player_ref(*by, seen);
            player_ref(*of, seen);
        }
        Effect::Secret(Secret::Player(p, among)) => {
            player_ref(*p, seen);
            player_set(among, seen);
        }
        Effect::EmblemFor(p, _) => player_set(p, seen),
        Effect::Fight { a, b } | Effect::Attach { what: a, to: b } => {
            obj_ref(*a, seen);
            obj_ref(*b, seen);
        }
        Effect::AttachToPlayer(o, p) => {
            obj_ref(*o, seen);
            player_ref(*p, seen);
        }
        Effect::MoveCounters {
            from, to, count, ..
        } => {
            obj_ref(*from, seen);
            obj_ref(*to, seen);
            if let Some(n) = count {
                value(n, seen);
            }
        }
        Effect::PutAttacking { from } => filter(from, seen),
        Effect::PlayHidden { .. } | Effect::PutSelfAttacking { .. } => {}
        Effect::DrawUpTo { player, .. } => player_ref(*player, seen),
        Effect::Meld { objects, .. } => obj_set(objects, seen),
        Effect::DieExileThisTurn(s)
        | Effect::ExileIfLeaves(s)
        | Effect::ReturnAtNextEndStep { set: s, .. }
        | Effect::SkipNextUntap(s)
        | Effect::SkipNextUntapLive(s)
        | Effect::SkipYourNextUntap(s)
        | Effect::BecomeRenowned(s) => obj_set(s, seen),
        Effect::SkipSeatsNextUntap(p, s) | Effect::SkipSeatsNextUntapSnapshot(p, s) => {
            player_ref(*p, seen);
            obj_set(s, seen);
        }
        Effect::PreventToObject(x) => obj_set(&x.set, seen),
        Effect::MakePrinted(x) => {
            if let Some(p) = &x.on {
                player_ref(*p, seen);
            }
            if let Some(o) = &x.it {
                obj_ref(*o, seen);
            }
        }
        Effect::MakeReplacement(x) => {
            use gx_ir::shield::{MadeChange, MadeEvent, MadeTo, RedirectTo};
            let MadeEvent::Damage { sources, to, .. } = &x.event;
            filter(sources, seen);
            match to {
                MadeTo::Named(to) => recipient(to, seen),
                MadeTo::Described { objects, players } => {
                    if let Some(f) = objects {
                        filter(f, seen);
                    }
                    if let Some(p) = players {
                        player_set(p, seen);
                    }
                }
            }
            if let Some(n) = &x.amount {
                value(n, seen);
            }
            match x.change {
                MadeChange::Redirect(RedirectTo::Target(i)) => {
                    recipient(&Recipient::Target(i), seen)
                }
                MadeChange::Redirect(RedirectTo::Object(o)) => obj_ref(o, seen),
                _ => {}
            }
        }
        Effect::PreventToPlayers {
            players, sources, ..
        } => {
            player_set(players, seen);
            filter(sources, seen);
        }
        Effect::DieExileMatching { objects } | Effect::OwnersGainControl(objects) => {
            filter(objects, seen)
        }
        Effect::CreateTokenCopies(k) => {
            obj_ref(k.of, seen);
            player_ref(k.who, seen);
            value(&k.count, seen);
        }
        Effect::ChooseMove { player, set, .. } | Effect::ChoosePermanent(player, set) => {
            player_ref(*player, seen);
            obj_set(set, seen);
        }
        Effect::ChooseCards(x) => {
            player_ref(x.player, seen);
            obj_set(&x.set, seen);
        }
        Effect::ChooseCardsTogether(picks) => picks.iter().for_each(|x| {
            player_ref(x.player, seen);
            obj_set(&x.set, seen);
        }),
        Effect::AttachToChosen { what, player, set } => {
            obj_ref(*what, seen);
            player_ref(*player, seen);
            obj_set(set, seen);
        }
        Effect::ChooseAct(x) => {
            player_ref(x.player, seen);
            obj_set(&x.set, seen);
        }
        Effect::ChooseEach(x) => obj_set(&x.set, seen),
        Effect::Kept(_, e) => effect(e, seen),
        Effect::ChoosePile(x) => player_ref(x.by, seen),
        Effect::Pick(x) => {
            player_ref(x.by, seen);
            obj_set(&x.from, seen);
            x.also.iter().for_each(|s| obj_set(s, seen));
            if let Some(n) = &x.n {
                value(n, seen);
            }
            // CR 608.2h: "with total mana value N or less" reads what N counts.
            if let Some(gx_ir::effect::PickRule::TotalAtMost(_, n)) = &x.rule {
                value(n, seen);
            }
        }
        Effect::ChooseKinds(x) => {
            obj_set(&x.pick, seen);
            obj_set(&x.rest, seen);
        }
        Effect::ChooseRest(x) => {
            if let gx_ir::effect::RestChooser::Controls(p) = x.chooser {
                player_ref(p, seen);
            }
            obj_set(&x.pick, seen);
            obj_set(&x.rest, seen);
        }
        Effect::AddManaOfTap => {}
        Effect::AddManaPersists(inner, _) | Effect::AddManaOnly(inner, _) | Effect::AddManaMarked(inner, _) => {
            effect(inner, seen)
        }
        Effect::AddManaFor(p, inner) => {
            player_ref(*p, seen);
            effect(inner, seen);
        }
    }
}

/// The bodies of every lowerable pool card that `routine` compiles: a spell's
/// or an activated ability's through `compile`, a triggered ability's through
/// `compile_trigger`, as `gx_compile::layout` takes them.
fn bodies(card: &gx_ir::card::Card, st: &Subtypes, out: &mut Vec<Body>) {
    for a in &card.abilities {
        let (b, trigger) = match a {
            Ability::Spell(b) => (b, None),
            Ability::Activated { body: b, .. } => (b, None),
            Ability::Triggered { body: b, event, .. } => (b, Some(event)),
            _ => continue,
        };
        let ok = if let Some(ev) = trigger {
            routine::compile_trigger(b, st, routine::became_in(ev))
        } else {
            routine::compile(b, st)
        };
        if ok.is_ok() {
            out.push(b.clone());
        }
    }
}

#[test]
fn target_reads_census() {
    let Some(dir) = ogram::default_dir() else {
        println!("census: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    let st = Subtypes::default();
    let mut all = Vec::new();
    for c in cards.iter() {
        st.next_judged();
        bodies(&c.card, &st, &mut all);
    }
    let (mut of, mut controller, mut owner, mut total) = (0, 0, 0, 0);
    for b in &all {
        if b.targets.len() < 2 {
            continue;
        }
        let r = reads_of(b);
        if !r.any() {
            continue;
        }
        total += 1;
        of += usize::from(r.of);
        controller += usize::from(r.controller);
        owner += usize::from(r.owner);
    }
    println!("census: target-read of {of}");
    println!("census: target-read controller {controller}");
    println!("census: target-read owner {owner}");
    println!("census: target-read total {total}");
    println!("census: target-read bodies {}", all.len());
    assert!(
        total != 0,
        "608.2b: the pool no longer reads information about a target that can be illegal while \
         another is legal (main's pool reads it in 39 bodies). If target LKI before resolution \
         (design-target-lki-1202.md option B) landed, the 608.2b row in docs/rules/608-resolving.md \
         needs its new truth; if it did not, this walker stopped seeing the pool"
    );
}
