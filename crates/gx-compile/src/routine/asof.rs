//! `gx-compile::routine::asof`: when each object reference of a routine body is read
//! (CR 601.2c, 608.2b, 608.2c, 608.2h, 400.7, 113.7a, 603.10a), decided in one pass (#6643).
//! Design: [05-cast-resolve](../../../../docs/hld/05-cast-resolve.md#as-of-when).
//!
//! [`Plan::of`] walks a body once (`routine::targets`' walk, exhaustive over the IR) and gives
//! every [`ObjRef`] it meets one [`Tag`]: what the instruction wants of the object ([`Read`]) and
//! the time it is read at ([`AsOf`]). [`decide`] is the whole rule:
//!
//! | Reference | Read | As of | Ops |
//! |---|---|---|---|
//! | a target | acted on | `Announced` | its followed register `r{i}` |
//! | a target whose controller the body changes | its controller | `Start` | `GET` at pc 0 (#6032) |
//! | a target the body moves, or returns to the battlefield, or its host | information, or its copiable values | `Before` | `LOAD` copy at pc 0, the frame's target LKI (#1570) |
//! | any other target | information | `Now` | `r{i}` as the op runs |
//! | the object a step made (`TargetBecame`, `SourceBecame`, `Returned`, ...) | any | `After` | the register the step left |
//! | a host as last attached, the event's object, a paid object | any | `LastKnown` | the held image |
//! | the source, its host | any | `Now` | `ctx.self` (a source that left reads as it last existed) |
//!
//! A routine's prologue and its refusals read the plan (`Text::asof`), never the body: the
//! targets to copy ([`Plan::before`]), the controllers to read first ([`Plan::start`]), the
//! counts and history tests to make first ([`Plan::counted`], [`Plan::moved`]) and the two
//! reads no op can make ([`Plan::after_return`], [`Plan::too_early`]). `census_target_reads`
//! checks that every `ObjRef` of the bodies it lists has a tag: the `Spell`, `Activated` and
//! `Triggered` bodies of each pool card's front face and their reflexive bodies. It does not
//! check the time a tag names, nor the bodies that reach `routine` another way (other faces,
//! delayed triggers, token and granted abilities, class levels); before an effect reads a
//! tag, those bodies join the census or a reference with no tag refuses (#6643, slice 2).

use gx_ir::effect::{Body, Counter};
use gx_ir::filter::ObjRef;

use super::targets;

/// The time a reference is read at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AsOf {
    /// As announced: the object chosen as the target, acted on and followed (CR 601.2c, 608.2b).
    Announced,
    /// As the instruction runs (CR 608.2h).
    Now,
    /// As the body began to resolve, before its first instruction (CR 608.2c).
    Start,
    /// As it was before an instruction of the body moved it (CR 608.2h).
    Before,
    /// The object an earlier step made (CR 400.7, 400.7e, 603.10a).
    After,
    /// As it last existed in the zone it left (CR 608.2h, 113.7a, 400.7j).
    LastKnown,
}

/// What an instruction wants of a reference.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Read {
    /// The object itself: an operand an op acts on.
    Act,
    /// Its characteristics, counters or history.
    Info,
    /// Its controller.
    Controller,
    /// Its owner.
    Owner,
}

/// One object reference of a body, in body order, with the time it is read at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tag {
    pub what: ObjRef,
    pub read: Read,
    pub as_of: AsOf,
}

/// The as-of tags of one body and the masks its prologue reads.
#[derive(Clone, Debug, Default)]
pub struct Plan {
    tags: Vec<Tag>,
    before: u8,
    start: u8,
    moved: u8,
    after_return: u8,
    too_early: u8,
    filter_start: u8,
    counted: Vec<(Option<Counter>, u8)>,
    this_way: (u8, u8),
}

/// Marks the reference the walk met last as read for `r`; a reference already read keeps its read.
pub(super) fn reads(refs: &mut [(ObjRef, Read)], r: Read) {
    if let Some(x) = refs.last_mut()
        && x.1 == Read::Act
    {
        x.1 = r;
    }
}

/// The time reference `what`, read for `read`, is read at in a body that moves and reads
/// the targets of mask `before`, and changes and names the controller of those of `start`.
fn decide(what: ObjRef, read: Read, (before, start): (u8, u8)) -> AsOf {
    let bit = |m: u8, i: u8| i < 8 && m & (1 << i) != 0;
    match what {
        ObjRef::Target(_) if read == Read::Act => AsOf::Announced,
        ObjRef::Target(i) if read == Read::Controller && bit(start, i) => AsOf::Start,
        ObjRef::Target(i) | ObjRef::HostOfTarget(i) if bit(before, i) => AsOf::Before,
        ObjRef::Target(_)
        | ObjRef::Source
        | ObjRef::AttachedToSource
        | ObjRef::RingBearer
        | ObjRef::Bound(_) => AsOf::Now,
        ObjRef::HostOfTarget(_)
        | ObjRef::AttachedToSourceLki
        | ObjRef::HostOfSourceHost
        | ObjRef::GrantingObject
        | ObjRef::EventOther
        | ObjRef::HostOfBound(_)
        | ObjRef::EventSubject
        | ObjRef::EventSpellSoleTarget
        | ObjRef::Paid(_) => AsOf::LastKnown,
        ObjRef::SourceOf(_) => AsOf::Start,
        ObjRef::TargetBecame(_)
        | ObjRef::SourceBecame
        | ObjRef::SourceCard
        | ObjRef::EventDestination
        | ObjRef::Manifested(_)
        | ObjRef::Exiled(_)
        | ObjRef::Returned(_)
        | ObjRef::Moved(_)
        | ObjRef::Picked(_) => AsOf::After,
    }
}

impl Plan {
    /// The plan of body `b`: one walk.
    pub fn of(b: &Body) -> Plan {
        let s = targets::walk(b);
        // "That card's mana value", after the card came back: the card as it last was in its graveyard. The
        // permanent it became is `TargetBecame`.
        let of = |r: Read| {
            let read = s.refs.iter().filter(|x| x.1 == r);
            read.fold(0, |m, x| match x.0 {
                ObjRef::Target(i) if i < 8 => m | 1 << i,
                _ => m,
            })
        };
        let (told, led) = (of(Read::Info), of(Read::Controller));
        let returned = s.info_after_return & !s.moved & told & !led;
        // Wrong compile (CR 608.2h): a target the body moves is read as the op runs, so a
        // read after the move sees the card it became.
        let before = match crate::toggle::on("asof-moved-target-read-now")
            || crate::toggle::on("asof-speed-target-read-now")
        {
            true => 0,
            false => s.info & s.moved | returned,
        };
        let start = s.ctl.controlled & s.ctl.read;
        let tags = s.refs.iter().map(|&(what, read)| Tag {
            what,
            read,
            as_of: decide(what, read, (before, start)),
        });
        Plan {
            tags: tags.collect(),
            before,
            start,
            moved: s.moved,
            after_return: s.info_after_return & !returned,
            too_early: s.became_early,
            filter_start: start & s.ctl.filter,
            this_way: (s.this_way, s.this_way_lki),
            counted: s.counted,
        }
    }

    /// One tag per object reference of the body, in body order.
    pub fn tags(&self) -> &[Tag] {
        &self.tags
    }

    /// Bit mask of the targets `i` read as they were before the body moved them (CR 608.2h):
    /// each is copied at pc 0, and its information is read through the copy.
    pub fn before(&self) -> u8 {
        self.before
    }

    /// Bit mask of the targets `i` whose controller is read as the body began (CR 608.2c): the
    /// body changes who controls them and names that controller.
    pub fn start(&self) -> u8 {
        self.start
    }

    /// Bit mask of the targets `i` whose source, as an ability, the body names (CR 113.7a): read
    /// as the body begins, since an ability that was countered is no more.
    pub(super) fn sources(&self) -> u8 {
        self.tags.iter().fold(0, |m, t| match t.what {
            ObjRef::SourceOf(i) if i < 8 => m | 1 << i,
            _ => m,
        })
    }

    /// The [`Plan::start`] targets whose controller a filter names: it reads the controller
    /// as it is tested, after the change.
    pub(super) fn filter_start(&self) -> u8 {
        self.filter_start
    }

    /// Bit mask of the targets `i` the body can move with a zone op of its own (`Destroy`,
    /// `Counter`, `Move` or `Sacrifice` of the one target).
    pub(super) fn moved(&self) -> u8 {
        self.moved
    }

    /// Bit mask of the targets `i` of which the body reads, after it returned them to the battlefield,
    /// what the permanent has and the card had not, as its controller (CR 400.7): a copy cannot follow the
    /// new object.
    pub(super) fn after_return(&self) -> u8 {
        self.after_return
    }

    /// Bit mask of the targets `i` read as the object a move made before any move of them:
    /// no such object exists yet (CR 400.7).
    pub(super) fn too_early(&self) -> u8 {
        self.too_early
    }

    /// The `(kind, target)` pairs the body counts with `Expr::CountersOn`, once each
    /// (CR 122.1): the ones of a target the body moves are counted before its first effect,
    /// since a target that left has none (CR 122.2, 608.2h).
    pub(super) fn counted(&self) -> &[(Option<Counter>, u8)] {
        &self.counted
    }

    /// Bit masks of the effect indexes `k` `0..8` the body reads as moved sets, and as moved
    /// sets as they last existed (`ObjSet::MovedBefore`, CR 608.2h).
    pub(super) fn this_way(&self) -> (u8, u8) {
        self.this_way
    }
}
