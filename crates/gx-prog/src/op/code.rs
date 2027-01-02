//! Opcodes, operand slots, op groups and the op table.
//!
//! Design: [02-ir-program-filters.md, "Op catalogue"](../../../../docs/hld/02-ir-program-filters.md#op-catalogue).
//! The table below and the catalogue are kept equal by `tests/op_catalogue.rs`;
//! opcode numbers are pinned by `tests/op_golden.rs` (frozen, append-only).

use super::spec::EventKind as K;
use super::spec::chars_field::{self as cf, FieldMask};
use super::spec::facet::{self as f, FacetSet};

/// Where an operand's value comes from: the 2 bits per operand of the op's `modes` byte.
#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    /// A register of the routine's frame (index below [`REGS`](super::REGS)).
    Reg = 0,
    /// The u16 operand itself.
    Imm = 1,
    /// An index into the routine's constant pool.
    Const = 2,
    /// A context slot (index below [`CTX_SLOTS`](super::CTX_SLOTS)).
    Ctx = 3,
}

impl Mode {
    /// The mode for its 2-bit code.
    pub const fn from_bits(b: u8) -> Mode {
        match b & 3 {
            0 => Mode::Reg,
            1 => Mode::Imm,
            2 => Mode::Const,
            _ => Mode::Ctx,
        }
    }
}

/// What one operand of an op may hold (02, "Op catalogue", slot table).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Slot {
    /// Unused: mode 0, value 0.
    None,
    /// A register the op writes.
    Dst,
    /// Any mode: a number, a seat, a boolean or an ObjRef.
    Val,
    /// An object or a seat: register or context slot only.
    Obj,
    /// An op index within the routine.
    Pc,
    /// A routine id.
    Routine,
    /// A filter id.
    Filter,
    /// A card definition id.
    Card,
    /// A continuous-effect template id.
    Effect,
    /// A subtype id.
    Subtype,
    /// Zone (bits 0 to 7) and position code (bits 8 to 15).
    Zone,
    /// A zone and position code, or nothing (mode 0, value 0): where the rules put it.
    ZoneOr,
    /// A `ZoneMove` cause code.
    Cause,
    /// A counter id.
    Counter,
    /// A designation id.
    Designation,
    /// A step id.
    Step,
    /// A property id for `GET`.
    Prop,
    /// A choice kind for `CHOOSE_VALUE`.
    Choice,
    /// A small code: target index, event field, face, flags, duration.
    Index,
    /// An `Index`, or nothing (mode 0, value 0).
    IndexOr,
    /// A trigger bucket key: kind (bits 0 to 6), once (bit 7), qualifier row (bits 8 to 15).
    Key,
    /// A set register index, 0 to 5, written `s0` to `s5` (02 "Set registers").
    Set,
    /// `FOLLOW`'s other card: a `Dst` register for it, `r0` when nobody asks for it, or the `Pc` to
    /// go on at when there is one.
    Other,
}

impl Slot {
    /// Every slot, in declaration order.
    pub const ALL: [Slot; 23] = [
        Slot::None,
        Slot::Dst,
        Slot::Val,
        Slot::Obj,
        Slot::Pc,
        Slot::Routine,
        Slot::Filter,
        Slot::Card,
        Slot::Effect,
        Slot::Subtype,
        Slot::Zone,
        Slot::ZoneOr,
        Slot::Cause,
        Slot::Counter,
        Slot::Designation,
        Slot::Step,
        Slot::Prop,
        Slot::Choice,
        Slot::Index,
        Slot::IndexOr,
        Slot::Key,
        Slot::Set,
        Slot::Other,
    ];

    /// The slot's name in the catalogue (`-` for an unused operand).
    pub const fn name(self) -> &'static str {
        match self {
            Slot::None => "-",
            Slot::Dst => "dst",
            Slot::Val => "val",
            Slot::Obj => "obj",
            Slot::Pc => "pc",
            Slot::Routine => "routine",
            Slot::Filter => "filter",
            Slot::Card => "card",
            Slot::Effect => "effect",
            Slot::Subtype => "subtype",
            Slot::Zone => "zone",
            Slot::ZoneOr => "zone?",
            Slot::Cause => "cause",
            Slot::Counter => "counter",
            Slot::Designation => "designation",
            Slot::Step => "step",
            Slot::Prop => "prop",
            Slot::Choice => "choice",
            Slot::Index => "index",
            Slot::IndexOr => "index?",
            Slot::Key => "key",
            Slot::Set => "set",
            Slot::Other => "other",
        }
    }

    /// Whether an op may leave this operand out (mode 0, value 0).
    pub const fn optional(self) -> bool {
        matches!(self, Slot::ZoneOr | Slot::IndexOr)
    }

    /// Whether an operand in this slot may use `mode` (an unused slot accepts none).
    pub const fn accepts(self, mode: Mode) -> bool {
        match self {
            Slot::None => false,
            Slot::Dst => matches!(mode, Mode::Reg),
            Slot::Other => matches!(mode, Mode::Reg | Mode::Imm),
            Slot::Val => true,
            Slot::Obj => matches!(mode, Mode::Reg | Mode::Ctx),
            _ => matches!(mode, Mode::Imm),
        }
    }
}

/// A range of opcodes for one kind of op (glossary addition **op group**; not a family, D13).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OpGroup {
    /// Routine control: return, jumps, calls, filter tests, loops, event batches.
    Control,
    /// Register loads, staged-event access, arithmetic and compares.
    Register,
    /// Reads of objects, seats and the stack; filter residuals.
    Query,
    /// Targets and choices.
    Choice,
    /// Zone moves, library actions, tokens, copies.
    Zone,
    /// Tap, phasing, faces, attachment, control, designations.
    Status,
    /// Counters, life, damage, mana, costs.
    Amount,
    /// Continuous effects, delayed and reflexive triggers, links, notes, random.
    Effect,
    /// Turns, steps, combat, game results.
    Turn,
    /// Ops past a full group's own range, from 0xA0 (02 "Op catalogue").
    Overflow,
}

impl OpGroup {
    /// Every op group, in opcode order.
    pub const ALL: [OpGroup; 10] = [
        OpGroup::Control,
        OpGroup::Register,
        OpGroup::Query,
        OpGroup::Choice,
        OpGroup::Zone,
        OpGroup::Status,
        OpGroup::Amount,
        OpGroup::Effect,
        OpGroup::Turn,
        OpGroup::Overflow,
    ];

    /// The group's name in the catalogue.
    pub const fn name(self) -> &'static str {
        match self {
            OpGroup::Control => "control",
            OpGroup::Register => "register",
            OpGroup::Query => "query",
            OpGroup::Choice => "choice",
            OpGroup::Zone => "zone",
            OpGroup::Status => "status",
            OpGroup::Amount => "amount",
            OpGroup::Effect => "effect",
            OpGroup::Turn => "turn",
            OpGroup::Overflow => "overflow",
        }
    }

    /// The group's opcode range, inclusive.
    pub const fn range(self) -> (u8, u8) {
        match self {
            OpGroup::Control => (0x00, 0x0F),
            OpGroup::Register => (0x10, 0x1F),
            OpGroup::Query => (0x20, 0x2F),
            OpGroup::Choice => (0x30, 0x3F),
            OpGroup::Zone => (0x40, 0x5F),
            OpGroup::Status => (0x60, 0x6F),
            OpGroup::Amount => (0x70, 0x7F),
            OpGroup::Effect => (0x80, 0x8F),
            OpGroup::Turn => (0x90, 0x9F),
            OpGroup::Overflow => (0xA0, 0xFF),
        }
    }
}

/// Opcodes free for ordinary growth once a group's own range is full
/// (inclusive): the overflow range past its built and planned rows (02
/// "Planned ops": `IN_SET` 0xA0, `TALLY` 0xA2, `REGENERATE` 0xA4 and
/// `DESTROY_NO_REGEN` 0xA5, and 0xA6 to 0xB1 are taken) and the block
/// 0xC0 to 0xFF, released from the deferred groups (02 "Op set"; 0xBE and 0xBF stay unused). It starts
/// past the last row; a hole below it (0xC2 to 0xDB) is assignable too.
pub const FREE: (u8, u8) = (0xE3, 0xFF);

/// Opcode blocks reserved for the deferred groups of 15 (D23, D24), eight each:
/// none now. The eight groups (stickers and tickets, ante, subgames,
/// planechase, archenemy, attractions and contraptions, conspiracy and hidden
/// agenda, grand melee and teams) are pending page 3 of the op word (#2779).
pub const DEFERRED: [(u8, &str); 0] = [];

/// One row of the op table.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct OpInfo {
    /// The opcode.
    pub code: Opcode,
    /// The op's name, in capitals.
    pub name: &'static str,
    /// Its op group.
    pub group: OpGroup,
    /// The slots of operands a, b and c.
    pub slots: [Slot; 3],
    /// Store facets it reads: the catalogue's facets, plus `INCARNATION` when an operand is `obj`.
    pub reads: FacetSet,
    /// Chars fields it reads (D12).
    pub chars_reads: FieldMask,
    /// 03's kinds it may emit: the catalogue's kinds, plus `FrameSet` when an operand is `dst`.
    pub emits: u128,
    /// The operands (bit 0 for `a`) with which the op does nothing once their object has left (CR 400.7,
    /// 608.2b): it asks neither what the object last was nor where it went. An op that does not say so asks.
    pub idle: u8,
}

impl OpInfo {
    /// Whether any operand has `slot`.
    pub const fn has(&self, slot: Slot) -> bool {
        let [a, b, c] = self.slots;
        a as u8 == slot as u8 || b as u8 == slot as u8 || c as u8 == slot as u8
    }

    /// Number of used operands (used operands are always leading).
    pub const fn arity(&self) -> usize {
        match self.slots {
            [Slot::None, _, _] => 0,
            [_, Slot::None, _] => 1,
            [_, _, Slot::None] => 2,
            _ => 3,
        }
    }
}

const fn row(
    code: Opcode,
    name: &'static str,
    group: OpGroup,
    slots: [Slot; 3],
    reads: FacetSet,
    chars_reads: FieldMask,
    (emits, idle): (u128, u8),
) -> OpInfo {
    let mut info = OpInfo {
        code,
        name,
        group,
        slots,
        reads,
        chars_reads,
        emits,
        idle,
    };
    if info.has(Slot::Obj) {
        info.reads |= f::INCARNATION;
    }
    if info.has(Slot::Dst) {
        info.emits |= K::FrameSet.mask();
    }
    info
}

macro_rules! ops {
    ($(
        $v:ident = $code:literal $name:literal $g:ident [$a:ident $b:ident $c:ident]
        reads [$($r:ident)*] chars [$($ch:ident)*] emits [$($e:ident)*]
        $(idle $idle:literal)?;
    )*) => {
        /// An opcode: the first byte of an op (02, "Op catalogue"). Numbers are frozen.
        #[repr(u8)]
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
        pub enum Opcode {
            $(
                #[doc = concat!("`", $name, "`")]
                $v = $code,
            )*
        }

        /// Number of ops.
        pub const COUNT: usize = [$($code),*].len();

        /// The op table rows as a constant, for const contexts; [`TABLE`] is the same data.
        pub const ROWS: [OpInfo; COUNT] = [
            $(
                row(
                    Opcode::$v,
                    $name,
                    OpGroup::$g,
                    [Slot::$a, Slot::$b, Slot::$c],
                    0 $(| f::$r)*,
                    0 $(| cf::$ch)*,
                    (0 $(| K::$e.mask())*, 0 $(| $idle)?),
                ),
            )*
        ];

        /// The op table, in opcode order.
        pub static TABLE: [OpInfo; COUNT] = ROWS;

        // D5: no op's `emits` names an internal kind (its mask is empty, so it would be lost).
        const _: () = {
            $($(assert!(!K::$e.is_internal(), "an op emits an internal kind (D5)");)*)*
        };
    };
}

ops! {
    Ret = 0x00 "RET" Control [None None None] reads [] chars [] emits [];
    Return = 0x01 "RETURN" Control [Val None None] reads [] chars [] emits [];
    Jump = 0x02 "JUMP" Control [Pc None None] reads [] chars [] emits [];
    JumpIf = 0x03 "JUMP_IF" Control [Val Pc None] reads [] chars [] emits [];
    JumpIfNot = 0x04 "JUMP_IF_NOT" Control [Val Pc None] reads [] chars [] emits [];
    Call = 0x05 "CALL" Control [Routine Val Dst] reads [] chars [] emits [];
    Test = 0x06 "TEST" Control [Dst Filter Obj] reads [] chars [] emits [];
    ForEachObj = 0x07 "FOR_EACH_OBJ" Control [Dst Filter Pc] reads [ZONE ORDER] chars [] emits [];
    ForEachSeat = 0x08 "FOR_EACH_SEAT" Control [Dst Val Pc] reads [SEAT_STATUS TURN] chars [] emits [];
    Next = 0x09 "NEXT" Control [Pc None None] reads [ZONE ORDER SEAT_STATUS TURN] chars [] emits [];
    BatchOpen = 0x0A "BATCH_OPEN" Control [None None None] reads [] chars [] emits [];
    BatchClose = 0x0B "BATCH_CLOSE" Control [None None None] reads [] chars [] emits [];
    ForEachIn = 0x0C "FOR_EACH_IN" Control [Dst Set Pc] reads [ZONE] chars [] emits [];

    Load = 0x10 "LOAD" Register [Dst Val None] reads [] chars [] emits [];
    EventLoad = 0x11 "EVENT_LOAD" Register [Dst Index None] reads [CONTROL] chars [] emits [];
    EventStore = 0x12 "EVENT_STORE" Register [Index Val None] reads [CONTROL] chars [] emits [FrameSet];
    Add = 0x13 "ADD" Register [Dst Val Val] reads [] chars [] emits [];
    Sub = 0x14 "SUB" Register [Dst Val Val] reads [] chars [] emits [];
    Mul = 0x15 "MUL" Register [Dst Val Val] reads [] chars [] emits [];
    Div = 0x16 "DIV" Register [Dst Val Val] reads [] chars [] emits [];
    DivUp = 0x17 "DIV_UP" Register [Dst Val Val] reads [] chars [] emits [];
    Min = 0x18 "MIN" Register [Dst Val Val] reads [] chars [] emits [];
    Max = 0x19 "MAX" Register [Dst Val Val] reads [] chars [] emits [];
    Eq = 0x1A "EQ" Register [Dst Val Val] reads [] chars [] emits [];
    Ne = 0x1B "NE" Register [Dst Val Val] reads [] chars [] emits [];
    Lt = 0x1C "LT" Register [Dst Val Val] reads [] chars [] emits [];
    Le = 0x1D "LE" Register [Dst Val Val] reads [] chars [] emits [];
    SetOp = 0x1E "SET_OP" Register [Set Set Index] reads [] chars [] emits [FrameSet];
    SetAdd = 0x1F "SET_ADD" Register [Set Obj Index] reads [] chars [] emits [FrameSet];

    Get = 0x20 "GET" Query [Dst Obj Prop]
        reads [CHARS_BASE CONTROLLER LIFE ATTACH]
        chars [CHARS_COPY CHARS_TYPES CHARS_COLORS CHARS_PT CHARS_CONTROLLER] emits [];
    Count = 0x21 "COUNT" Query [Dst Filter None] reads [ZONE ORDER] chars [] emits [];
    CountCounters = 0x22 "COUNT_COUNTERS" Query [Dst Obj Counter] reads [COUNTERS SEAT_COUNTERS] chars [] emits [];
    HasSubtype = 0x23 "HAS_SUBTYPE" Query [Dst Obj Subtype] reads [] chars [CHARS_SUBTYPES] emits [];
    NameShares = 0x24 "NAME_SHARES" Query [Dst Obj Obj] reads [] chars [CHARS_NAME] emits [];
    NameDiffers = 0x25 "NAME_DIFFERS" Query [Dst Obj Obj] reads [] chars [CHARS_NAME] emits [];
    NamesDistinct = 0x26 "NAMES_DISTINCT" Query [Dst Filter None] reads [ZONE ORDER] chars [CHARS_NAME] emits [];
    BasePt = 0x27 "BASE_PT" Query [Dst Obj Index] reads [CHARS_BASE] chars [CHARS_PT] emits [];
    WasSorceryTiming = 0x28 "WAS_SORCERY_TIMING" Query [Dst Obj None] reads [STACK HISTORY] chars [] emits [];
    TargetCount = 0x29 "TARGET_COUNT" Query [Dst Obj None] reads [STACK] chars [] emits [];
    TargetsAny = 0x2A "TARGETS_ANY" Query [Dst Obj Filter] reads [STACK] chars [] emits [];
    TargetsOnly = 0x2B "TARGETS_ONLY" Query [Dst Obj Filter] reads [STACK] chars [] emits [];
    Follow = 0x2C "FOLLOW" Query [Dst Val Other] reads [LKI ZONE LINK] chars [] emits [];
    GetTally = 0x2D "GET_TALLY" Query [Dst Obj Index]
        reads [TALLY LIFE_TALLY DRAW_TALLY CAST_TALLY] chars [] emits [];
    CountSet = 0x2E "COUNT_SET" Query [Dst Set Filter] reads [ZONE] chars [] emits [];
    CountDistinct = 0x2F "COUNT_DISTINCT" Query [Dst Filter Index]
        reads [ZONE ORDER COUNTERS] chars [CHARS_PT CHARS_TYPES CHARS_COLORS CHARS_SUBTYPES] emits [];

    Target = 0x30 "TARGET" Choice [Dst Index None] reads [STACK ZONE] chars [] emits [];
    ChooseMay = 0x31 "CHOOSE_MAY" Choice [Dst Obj None] reads [CONTROL] chars [] emits [ChoiceMade];
    ChooseObj = 0x32 "CHOOSE_OBJ" Choice [Dst Filter Obj] reads [ZONE ORDER CONTROL] chars [] emits [ChoiceMade];
    // `dst` receives the picked seats as a `1 << seat` mask; `cands` is the
    // candidate seat mask (register or immediate); `who` packs chooser seat in
    // bits 0-7, `min` in bits 8-15, `max` in bits 16-23 (255 = any number;
    // APNAP all-seats is refused with `ExecError::Operand`).
    ChooseSeat = 0x33 "CHOOSE_SEAT" Choice [Dst Val Obj] reads [SEAT_STATUS CONTROL] chars [] emits [ChoiceMade];
    ChooseNumber = 0x34 "CHOOSE_NUMBER" Choice [Dst Val Obj] reads [CONTROL] chars [] emits [ChoiceMade];
    ChooseValue = 0x35 "CHOOSE_VALUE" Choice [Dst Choice Obj] reads [CONTROL] chars [] emits [ChoiceMade];
    ChooseRandom = 0x36 "CHOOSE_RANDOM" Choice [Dst Filter Obj] reads [ZONE ORDER RNG] chars []
        emits [Chance FrameSet];
    ChooseObjs = 0x37 "CHOOSE_OBJS" Choice [Dst Filter Obj]
        reads [ZONE ORDER CONTROL SEAT_STATUS COUNTERS SEAT_COUNTERS] chars [] emits [ChoiceMade];
    Mode = 0x3A "MODE" Choice [Dst None None] reads [STACK] chars [] emits [];
    ChooseHand = 0x3B "CHOOSE_HAND" Choice [Dst Filter Obj] reads [ZONE ORDER CONTROL] chars []
        emits [ChoiceMade];

    Move = 0x40 "MOVE" Zone [Obj Zone Cause] reads [ZONE ORDER CHARS_BASE] chars [] emits [ZoneMove];
    PutOntoBattlefield = 0x41 "PUT_ONTO_BATTLEFIELD" Zone [Obj Obj Index] reads [ZONE ORDER] chars [] emits [ZoneMove];
    Destroy = 0x42 "DESTROY" Zone [Obj None None] reads [ZONE] chars [CHARS_ABILITIES] emits [ZoneMove] idle 1;
    Sacrifice = 0x43 "SACRIFICE" Zone [Obj None None] reads [ZONE] chars [CHARS_CONTROLLER] emits [ZoneMove];
    Discard = 0x44 "DISCARD" Zone [Obj Val Index] reads [ZONE ORDER RNG] chars [] emits [ZoneMove Chance];
    Mill = 0x45 "MILL" Zone [Obj Val None] reads [ZONE ORDER] chars [] emits [ZoneMove];
    Exile = 0x46 "EXILE" Zone [Obj None None] reads [ZONE] chars [] emits [ZoneMove];
    // CR 701.6a, 614.6: `b` is where a countered spell goes when the effect says it, else its owner's graveyard.
    Counter = 0x47 "COUNTER" Zone [Obj ZoneOr None] reads [ZONE STACK] chars [] emits [ZoneMove PopStack];
    Draw = 0x48 "DRAW" Zone [Obj Val None] reads [ZONE ORDER] chars [] emits [Draw];
    Shuffle = 0x49 "SHUFFLE" Zone [Obj None None] reads [ORDER RNG] chars [] emits [Shuffle];
    Search = 0x4A "SEARCH" Zone [Dst Filter Obj] reads [ZONE ORDER KNOWN] chars [] emits [LookAt ChoiceMade];
    Scry = 0x4B "SCRY" Zone [Obj Val Obj] reads [ZONE ORDER KNOWN] chars []
        emits [LookAt ChoiceMade LibraryOrder Conceal];
    // CR 701.25a: `c` is the register that takes how many of the cards stayed on top.
    Surveil = 0x4C "SURVEIL" Zone [Obj Val IndexOr] reads [ZONE ORDER KNOWN] chars []
        emits [LookAt ChoiceMade ZoneMove LibraryOrder Conceal];
    Reveal = 0x4D "REVEAL" Zone [Obj Val None] reads [KNOWN] chars [] emits [Reveal];
    LookAt = 0x4E "LOOK_AT" Zone [Obj Obj None] reads [KNOWN] chars [] emits [LookAt];
    TakeTop = 0x4F "TAKE_TOP" Zone [Set Obj Val] reads [ZONE ORDER] chars [] emits [FrameSet];
    CreateToken = 0x50 "CREATE_TOKEN" Zone [Dst Card Obj] reads [ZONE] chars [] emits [ZoneMove];
    CreateTokenCopy = 0x51 "CREATE_TOKEN_COPY" Zone [Dst Obj Obj] reads [LKI CHARS_BASE] chars [CHARS_COPY]
        emits [ZoneMove];
    CreateEmblem = 0x52 "CREATE_EMBLEM" Zone [Card Obj None] reads [ZONE] chars [] emits [ZoneMove];
    CopyStackObject = 0x53 "COPY_STACK_OBJECT" Zone [Dst Obj Obj] reads [STACK] chars [CHARS_COPY]
        emits [CopyStack];
    Meld = 0x54 "MELD" Zone [Obj Obj Card] reads [ZONE PILE] chars [] emits [ZoneMove];
    Manifest = 0x55 "MANIFEST" Zone [Dst Obj Index] reads [ZONE ORDER] chars [] emits [ZoneMove TurnFaceDown];
    MoveSet = 0x56 "MOVE_SET" Zone [Set Zone Cause] reads [ZONE ORDER CHARS_BASE]
        chars [CHARS_ABILITIES CHARS_CONTROLLER] emits [ZoneMove TurnFaceDown Conceal LibraryOrder LibraryRandomBottom Chance FrameSet];
    PutAttached = 0x57 "PUT_ATTACHED" Zone [Obj Obj Obj] reads [ZONE ORDER ATTACH] chars [] emits [ZoneMove Attach];
    Cast = 0x58 "CAST" Zone [Set Index Val] reads [ZONE STACK CONTROL] chars []
        emits [ChoiceMade FrameSet PushSpell];
    Drawn = 0x59 "DRAWN" Zone [Dst None None] reads [] chars [] emits [];
    CreateTokenCopyTapped = 0x5A "CREATE_TOKEN_COPY_TAPPED" Zone [Dst Obj Obj]
        reads [LKI CHARS_BASE] chars [CHARS_COPY] emits [ZoneMove];
    ChangeTargets = 0x5B "CHANGE_TARGETS" Zone [Obj None None] reads [STACK] chars [] emits [];
    CreateTokenCopyExcept = 0x5C "CREATE_TOKEN_COPY_EXCEPT" Zone [Index Obj Obj]
        reads [LKI CHARS_BASE] chars [CHARS_COPY] emits [ZoneMove];
    CreateTokenSized = 0x5D "CREATE_TOKEN_SIZED" Zone [Index Card Obj] reads [ZONE] chars []
        emits [ZoneMove];
    CopyStackObjectSame = 0x5E "COPY_STACK_OBJECT_SAME" Zone [Dst Obj Obj] reads [STACK] chars [CHARS_COPY]
        emits [CopyStack];
    CopyStackObjectTo = 0x5F "COPY_STACK_OBJECT_TO" Zone [Dst Obj Obj] reads [STACK] chars [CHARS_COPY]
        emits [CopyStack StackWord];

    Tap = 0x60 "TAP" Status [Obj IndexOr None] reads [TAPPED] chars [] emits [Tap] idle 1;
    Untap = 0x61 "UNTAP" Status [Obj None None] reads [TAPPED] chars [] emits [Untap] idle 1;
    PhaseOut = 0x62 "PHASE_OUT" Status [Obj None None] reads [PHASING ATTACH] chars [] emits [PhaseOut];
    PhaseAll = 0x63 "PHASE_ALL" Status [Obj None None] reads [PHASING ATTACH CONTROLLER] chars []
        emits [PhaseOut PhaseIn];
    TurnFaceUp = 0x64 "TURN_FACE_UP" Status [Obj None None] reads [FACE_DOWN] chars [] emits [TurnFaceUp];
    SetFace = 0x65 "SET_FACE" Status [Obj Index Index] reads [CHARS_BASE PILE] chars [] emits [SetFace];
    AttachTo = 0x66 "ATTACH_TO" Status [Obj Obj None] reads [ATTACH ZONE] chars [] emits [Attach] idle 2;
    Unattach = 0x67 "UNATTACH" Status [Obj None None] reads [ATTACH] chars [] emits [Unattach];
    ExchangeControl = 0x68 "EXCHANGE_CONTROL" Status [Obj Obj None] reads [TIMESTAMP] chars [CHARS_CONTROLLER]
        emits [CeAdd ControlChange];
    Designate = 0x69 "DESIGNATE" Status [Obj Designation Val] reads [DESIGNATION] chars [] emits [Designate];
    Undesignate = 0x6A "UNDESIGNATE" Status [Obj Designation None] reads [DESIGNATION] chars []
        emits [Undesignate];
    PhaseIn = 0x6B "PHASE_IN" Status [Obj None None] reads [PHASING ATTACH] chars [] emits [PhaseIn];

    AddCounters = 0x70 "ADD_COUNTERS" Amount [Obj Counter Val] reads [COUNTERS SEAT_COUNTERS] chars []
        emits [AddCounters] idle 1;
    RemoveCounters = 0x71 "REMOVE_COUNTERS" Amount [Obj Counter Val] reads [COUNTERS SEAT_COUNTERS] chars []
        emits [RemoveCounters];
    MoveCounters = 0x72 "MOVE_COUNTERS" Amount [Obj Obj Counter] reads [COUNTERS] chars []
        emits [RemoveCounters AddCounters];
    GainLife = 0x73 "GAIN_LIFE" Amount [Obj Val None] reads [LIFE] chars [] emits [GainLife];
    LoseLife = 0x74 "LOSE_LIFE" Amount [Obj Val None] reads [LIFE] chars [] emits [LoseLife];
    SetLife = 0x75 "SET_LIFE" Amount [Obj Val None] reads [LIFE] chars [] emits [GainLife LoseLife];
    // `c` absent: the totals of seats `a` and `b`. Else `b` is a permanent, whose size that takes part
    // and the register that says whether the exchange was made are packed in it (`op::life_for`).
    ExchangeLife = 0x76 "EXCHANGE_LIFE" Amount [Obj Obj IndexOr] reads [LIFE] chars [CHARS_PT] emits [GainLife LoseLife];
    PayLife = 0x77 "PAY_LIFE" Amount [Obj Val None] reads [LIFE] chars [] emits [LoseLife];
    DealDamage = 0x78 "DEAL_DAMAGE" Amount [Obj Obj Val] reads [DAMAGE LIFE COUNTERS SHIELDS]
        chars [CHARS_TYPES CHARS_ABILITIES]
        emits [MarkDamage LoseLife DamageDealt AddCounters RemoveCounters GainLife ShieldUse Act] idle 2;
    RemoveDamage = 0x79 "REMOVE_DAMAGE" Amount [Obj Val None] reads [DAMAGE] chars [] emits [ClearDamage];
    AddMana = 0x7A "ADD_MANA" Amount [Obj Val None] reads [POOL] chars [] emits [AddMana];
    PayCost = 0x7B "PAY_COST" Amount [Dst Index Filter] reads [POOL TAPPED LIFE ZONE COUNTERS] chars []
        emits [SpendMana Tap Untap LoseLife ZoneMove RemoveCounters ChoiceMade];
    PoolCount = 0x7C "POOL_COUNT" Amount [Dst Obj Val] reads [POOL] chars [] emits [];
    DealDamageUnpreventable = 0x7D "DEAL_DAMAGE_UNPREVENTABLE" Amount [Obj Obj Val] reads [DAMAGE LIFE COUNTERS SHIELDS]
        chars [CHARS_TYPES CHARS_ABILITIES]
        emits [MarkDamage LoseLife DamageDealt AddCounters RemoveCounters GainLife ShieldUse Act] idle 2;

    AddEffect = 0x80 "ADD_EFFECT" Effect [Effect Obj Index] reads [TIMESTAMP CE] chars [] emits [CeAdd ControlChange];
    Delay = 0x81 "DELAY" Effect [Routine Filter Key] reads [DELAYED] chars [] emits [DelayedAdd];
    Reflex = 0x82 "REFLEX" Effect [Routine IndexOr None] reads [PENDING] chars [] emits [TriggerPend];
    Link = 0x83 "LINK" Effect [Obj Index None] reads [LINK] chars [] emits [LinkSet];
    Note = 0x84 "NOTE" Effect [Index Obj Obj] reads [] chars [] emits [Act];
    Flip = 0x85 "FLIP" Effect [Dst Obj IndexOr] reads [RNG] chars [] emits [Chance];
    Roll = 0x86 "ROLL" Effect [Dst Val Obj] reads [RNG] chars [] emits [Chance];
    Unearth = 0x87 "UNEARTH" Effect [Obj None None] reads [LINK DELAYED] chars []
        emits [LinkSet DelayedAdd];
    Shield = 0x88 "SHIELD" Effect [Val Val Index] reads [SHIELDS INCARNATION] chars []
        emits [ShieldAdd];
    DealDamageExcess = 0x89 "DEAL_DAMAGE_EXCESS" Effect [Obj Obj Val] reads [DAMAGE LIFE COUNTERS SHIELDS]
        chars [CHARS_TYPES CHARS_ABILITIES CHARS_PT CHARS_CONTROLLER]
        emits [MarkDamage LoseLife DamageDealt AddCounters RemoveCounters GainLife ShieldUse Act];
    CollectNext = 0x8A "COLLECT_NEXT" Effect [Set None None] reads [] chars [] emits [FrameSet];
    FightEach = 0x8B "FIGHT_EACH" Effect [Set Set None] reads [ZONE DAMAGE LIFE COUNTERS SHIELDS]
        chars [CHARS_TYPES CHARS_ABILITIES CHARS_PT CHARS_CONTROLLER]
        emits [FrameSet MarkDamage LoseLife DamageDealt AddCounters RemoveCounters GainLife ShieldUse Act];
    Hideaway = 0x8C "HIDEAWAY" Effect [Set Index None] reads [ZONE] chars []
        emits [ZoneMove TurnFaceDown LinkSet];
    Hidden = 0x8D "HIDDEN" Effect [Index None None] reads [LINK ZONE CONTROL SEAT_STATUS TURN] chars []
        emits [ZoneMove];
    LinkedSet = 0x8F "LINKED_SET" Effect [Set Index None] reads [LINK ZONE INCARNATION] chars [] emits [];

    AddTurn = 0x90 "ADD_TURN" Turn [Obj IndexOr None] reads [TURN_PLAN] chars [] emits [AddTurn];
    AddStep = 0x91 "ADD_STEP" Turn [Step Obj None] reads [TURN TURN_PLAN] chars [] emits [AddStep];
    SkipNext = 0x92 "SKIP_NEXT" Turn [Obj Step None] reads [TURN_PLAN] chars [] emits [SkipNext];
    EndTurn = 0x93 "END_TURN" Turn [None None None] reads [STACK PENDING TURN] chars []
        emits [ZoneMove PopStack TriggerPut];
    EndCombat = 0x94 "END_COMBAT" Turn [None None None] reads [STACK PENDING COMBAT] chars []
        emits [ZoneMove PopStack TriggerPut RemoveFromCombat];
    EnterAttacking = 0x95 "ENTER_ATTACKING" Turn [Obj Obj IndexOr] reads [COMBAT ZONE] chars [] emits [DeclareAttacker];
    RemoveFromCombat = 0x96 "REMOVE_FROM_COMBAT" Turn [Obj None None] reads [COMBAT] chars []
        emits [RemoveFromCombat];
    LoseGame = 0x97 "LOSE_GAME" Turn [Obj None None] reads [SEAT_STATUS] chars [] emits [SeatLeaves];
    WinGame = 0x98 "WIN_GAME" Turn [Obj None None] reads [SEAT_STATUS] chars [] emits [GameOver];
    DrawGame = 0x99 "DRAW_GAME" Turn [None None None] reads [SEAT_STATUS] chars [] emits [GameOver];
    Restart = 0x9A "RESTART" Turn [None None None] reads [GAME] chars [] emits [Restart];
    EnterBlocking = 0x9B "ENTER_BLOCKING" Turn [Obj Obj IndexOr] reads [COMBAT ZONE] chars [] emits [DeclareBlocker];
    Reselect = 0x9C "RESELECT" Turn [Obj Val None] reads [COMBAT ZONE CONTROL SEAT_STATUS] chars []
        emits [ReselectAttack Designate ChoiceMade];
    BecomeBlocked = 0x9D "BECOME_BLOCKED" Turn [Obj None None] reads [COMBAT] chars [] emits [DeclareBlocker];

    InSet = 0xA0 "IN_SET" Overflow [Dst Set Obj] reads [] chars [] emits [];
    TargetShare = 0xA1 "TARGET_SHARE" Overflow [Dst Index None] reads [STACK] chars [] emits [];
    CopyValue = 0xA3 "COPY_VALUE" Overflow [Dst Obj Index] reads [LKI CHARS_BASE] chars [CHARS_COPY] emits [];
    Regenerate = 0xA4 "REGENERATE" Overflow [Obj Index None] reads [SHIELDS INCARNATION] chars []
        emits [ShieldAdd];
    DestroyNoRegen = 0xA5 "DESTROY_NO_REGEN" Overflow [Obj None None] reads [ZONE] chars [CHARS_ABILITIES]
        emits [ZoneMove] idle 1;
    // M1P-0b (seam M1P)
    ImpulseExile = 0xA6 "IMPULSE_EXILE" Overflow [Obj Val Index] reads [ZONE LINK] chars []
        emits [ZoneMove TurnFaceDown Conceal LookAt LinkSet];
    LookArrange = 0xA7 "LOOK_ARRANGE" Overflow [Set Index None] reads [ZONE] chars []
        emits [ZoneMove];
    AddCombat = 0xA9 "ADD_COMBAT" Overflow [Step Obj None] reads [TURN TURN_PLAN] chars []
        emits [AddStep];
    Fight = 0xAA "FIGHT" Overflow [Obj Obj None] reads [ZONE DAMAGE LIFE COUNTERS SHIELDS]
        chars [CHARS_TYPES CHARS_ABILITIES CHARS_PT CHARS_CONTROLLER]
        emits [MarkDamage LoseLife DamageDealt AddCounters RemoveCounters GainLife ShieldUse Act];
    DieExile = 0xAB "DIE_EXILE" Overflow [Set None None] reads [ZONE] chars [] emits [DelayedAdd];
    ReturnEndStep = 0xAC "RETURN_END_STEP" Overflow [Set Index None] reads [ZONE DELAYED] chars []
        emits [DelayedAdd];
    ChooseFromHand = 0xAD "CHOOSE_FROM_HAND" Overflow [Dst Obj None] reads [ZONE] chars []
        emits [ChoiceMade];
    // Rules sub-orch run 34
    Foretell = 0xAE "FORETELL" Overflow [Obj None None] reads [ZONE TURN] chars []
        emits [ZoneMove TurnFaceDown LinkSet];
    // Rules sub-orch run 41
    Plot = 0xAF "PLOT" Overflow [Obj None None] reads [ZONE TURN] chars []
        emits [ZoneMove LinkSet];
    // `quality` is 0 (a named dungeon, CR 701.49d, is later).
    Venture = 0xB0 "VENTURE" Overflow [Obj Index None] reads [ZONE DESIGNATION] chars []
        emits [ZoneMove Designate ChoiceMade];
    // `kind` is a `player_rule::kind` and `n` its number (CR 611.2a, 305.2).
    GrantRule = 0xB1 "GRANT_RULE" Overflow [Index Index None] reads [LINK] chars [] emits [LinkSet];
    // `idx` is the ability index of its face (0 to 7): `dst` is 1 when the action of
    // "you may do it, but only once each turn" was taken this turn (CR 603.2h).
    OnceTaken = 0xB2 "ONCE_TAKEN" Overflow [Dst Index None] reads [LINK] chars [] emits [];
    // The action was taken: record it for the source's tag (CR 603.2h, 400.7).
    OnceMark = 0xB3 "ONCE_MARK" Overflow [Index None None] reads [LINK] chars [] emits [LinkSet];
    // CR 701.65a: exile the permanent; its owner gets permission `idx` of the routine over the card.
    Airbend = 0xB4 "AIRBEND" Overflow [Obj Index None] reads [ZONE] chars [] emits [ZoneMove LinkSet];
    // CR 707.10d: `n` copies on top of the stack, ordered by their controller.
    OrderCopies = 0xB5 "ORDER_COPIES" Overflow [Val None None] reads [STACK] chars [] emits [StackWord];
    // CR 702.62a, 702.170d: the card in exile gains suspend, or becomes plotted or foretold (`casting::exiled_gains`).
    MayPlay = 0xB6 "MAY_PLAY" Overflow [Obj Index None] reads [LINK ZONE TURN] chars [] emits [LinkSet];
    // CR 115.1, 707.10d: the only target of a stack object, when it is one object.
    SoleTarget = 0xB7 "SOLE_TARGET" Overflow [Dst Obj None] reads [STACK] chars [] emits [];
    // CR 707.10, 112.2: `COPY_STACK_OBJECT_TO` for a copy another player controls. The
    // player is the register `dst` holds on entry (`LOAD dst, who` first); `dst` is then the copy.
    CopyStackObjectFor = 0xB8 "COPY_STACK_OBJECT_FOR" Overflow [Dst Obj Obj] reads [STACK] chars [CHARS_COPY]
        emits [CopyStack StackWord];
    // `idx` is the ability index of its face (0 to 7): this resolution is written down for the
    // source's tag and `dst` is how many resolutions of the ability this turn hold, this one
    // included (CR 603.7h).
    Resolved = 0xB9 "RESOLVED" Overflow [Dst Index None] reads [LINK] chars [] emits [LinkSet];
    // CR 508.1d, 611.2a: the seat's creatures attack the object during the seat's next turn if able.
    AttackNextTurn = 0xBA "ATTACK_NEXT_TURN" Overflow [Obj Obj None] reads [LINK] chars [] emits [LinkSet];
    // CR 601.2c, 107.3, 608.2b: the picks of the X-bounded target word (`ObjSet::RunWord`), the X entries of the stack object's targets run from entry `idx`, into set register `a`.
    RunWord = 0xBB "RUN_WORD" Overflow [Set Index None] reads [STACK ZONE] chars [] emits [FrameSet];
    // CR 601.2d, 608.2b: the divided share of the run-word pick that holds object `b`, searched in the stack object's targets run from entry `idx`; 0 when no pick holds it.
    RunShare = 0xBC "RUN_SHARE" Overflow [Dst Obj Index] reads [STACK] chars [] emits [];
    // CR 115.7a: the one target of stack object `a` becomes another legal target; unchanged when there is none.
    MustChangeTarget = 0xBD "MUST_CHANGE_TARGET" Overflow [Obj None None] reads [STACK] chars [] emits [];
    // CR 101.4: the answer in register `a`, that seat `b` chose secretly, moves to the resolving object; the register is 0.
    HideAnswer = 0xBE "HIDE_ANSWER" Overflow [Dst Obj None] reads [LINK] chars [] emits [LinkSet];
    // The resolving object's secret answers are shown to all at once (`filter::secret::SHOW`), or freed (`FORGET`).
    RevealAnswers = 0xBF "REVEAL_ANSWERS" Overflow [Index None None] reads [LINK] chars [] emits [LinkSet LinkClear];
    // CR 601.3, 611.2a: the seat `b` may play the card `a` as permission `idx` of the routine says (`Program::permit_made`).
    Permit = 0xC0 "PERMIT" Overflow [Obj Obj Index] reads [LINK ZONE TURN] chars [] emits [LinkSet];
    // CR 113.10, 611.2c, 613.1f: into `dst` and the register after it, the keywords that the objects of the set have
    // of the list that effect part `idx` names (`gx_prog::keyword_set`); none leaves both dead, or 0 for a quality alone.
    KeywordsOf = 0xC1 "KEYWORDS_OF" Overflow [Dst Set Index] reads [ZONE] chars [CHARS_ABILITIES] emits [];
    // CR 707.9, 707.10: a copy with exceptions. The first operand is `copy::pack_op` of the register, whether
    // its controller may choose new targets, and the template.
    CopyStackObjectExcept = 0xDC "COPY_STACK_OBJECT_EXCEPT" Overflow [Index Obj Obj] reads [STACK] chars [CHARS_COPY]
        emits [CopyStack StackWord];
    // CR 707.12: `val` copies of each card of the set, made in the zone the card is in and owned by the seat; the set
    // then holds the copies in place of the cards.
    CopyCard = 0xDD "COPY_CARD" Overflow [Set Val Obj] reads [ZONE] chars [] emits [ZoneMove FrameSet];
    // CR 702.192a, 707.12: one copy of the card with number `val`, made in exile and owned by the seat, into the set.
    CopyOfCard = 0xDE "COPY_OF_CARD" Overflow [Set Val Obj] reads [ZONE] chars [] emits [ZoneMove FrameSet];
    // CR 701.51b: the top card of the seat's Attraction deck, for the `PUT_ONTO_BATTLEFIELD` that opens it.
    OpenAttraction = 0xDF "OPEN_ATTRACTION" Overflow [Dst Obj None] reads [ZONE ORDER] chars [] emits [];
    // CR 123.3, 123.6b: with an immediate `val`, the sticker of those kinds that the seat chooses for the object in
    // `dst`; else the place of the word of the sticker `val` in the name of the object.
    ChooseSticker = 0xE0 "CHOOSE_STICKER" Overflow [Dst Obj Val] reads [ZONE ORDER STICKERS SEAT_COUNTERS]
        chars [] emits [FrameSet];
    // CR 123.3, 123.3c: the sticker on the object, its ticket cost paid.
    PutSticker = 0xE1 "PUT_STICKER" Overflow [Obj Val Val] reads [ZONE ORDER SEAT_COUNTERS] chars []
        emits [RemoveCounters StickerPut Act];
    // CR 123.4: a number of stickers by `sticker::measure`: of an object, now or as it last was; of the sticker in `dst`
    // on a sheet of the seat; or of what the seat controls.
    CountStickers = 0xE2 "COUNT_STICKERS" Overflow [Dst Obj Index] reads [ZONE ORDER STICKERS] chars [CHARS_CONTROLLER]
        emits [];
}

const NO_ROW: u8 = 0xFF;

const fn slots_leading(slots: [Slot; 3]) -> bool {
    match slots {
        [Slot::None, Slot::None, Slot::None] => true,
        [Slot::None, _, _] => false,
        [_, Slot::None, Slot::None] => true,
        [_, Slot::None, _] => false,
        _ => true,
    }
}

const fn check_rows() {
    assert!(COUNT < NO_ROW as usize);
    let mut rest: &[OpInfo] = &ROWS;
    let mut prev: Option<u8> = None;
    while let [row, tail @ ..] = rest {
        let code = row.code as u8;
        if let Some(p) = prev {
            assert!(p < code, "the table is in opcode order");
        }
        let (lo, hi) = row.group.range();
        assert!(
            code >= lo && code <= hi,
            "an opcode outside its op group's range"
        );
        assert!(
            slots_leading(row.slots),
            "a used operand after an unused one"
        );
        prev = Some(code);
        rest = tail;
    }
    if let Some(last) = prev {
        assert!(last < FREE.0);
    }
}

const _: () = check_rows();

const fn row_index(code: u8) -> u8 {
    let mut rest: &[OpInfo] = &ROWS;
    let mut i = 0u8;
    while let [first, tail @ ..] = rest {
        if first.code as u8 == code {
            return i;
        }
        rest = tail;
        i += 1;
    }
    NO_ROW
}

/// Opcode byte to table index; `0xFF` at a free or reserved opcode.
const INDEX: [u8; 256] = {
    let mut idx = [NO_ROW; 256];
    let mut rest = idx.as_mut_slice();
    let mut code = 0u16;
    while let Some((slot, tail)) = rest.split_first_mut() {
        *slot = row_index(code as u8);
        rest = tail;
        code += 1;
    }
    idx
};

/// Sentinel row returned only on an impossible out-of-range lookup; no valid
/// [`Opcode`] maps to it.
const FALLBACK: OpInfo = OpInfo {
    code: Opcode::Ret,
    name: "",
    group: OpGroup::Control,
    slots: [Slot::None; 3],
    reads: 0,
    chars_reads: 0,
    emits: 0,
    idle: 0,
};

impl Opcode {
    /// The opcode for a byte and its slots, or `None` at a free or reserved
    /// number.
    pub(super) const fn slots_of(v: u8) -> Option<(Opcode, [Slot; 3])> {
        let Some((_, [i, ..])) = INDEX.split_at_checked(v as usize) else {
            return None;
        };
        match ROWS.split_at_checked(*i as usize) {
            Some((_, [row, ..])) => Some((row.code, row.slots)),
            _ => None,
        }
    }

    /// The opcode for a byte, or `None` at a free or reserved number.
    pub const fn from_u8(v: u8) -> Option<Opcode> {
        let Some((_, [i, ..])) = INDEX.split_at_checked(v as usize) else {
            return None;
        };
        match ROWS.split_at_checked(*i as usize) {
            Some((_, [row, ..])) => Some(row.code),
            _ => None,
        }
    }

    /// The op table row for a byte, or `None` at a free or reserved number.
    pub(super) fn row_from_u8(v: u8) -> Option<&'static OpInfo> {
        let &i = INDEX.get(usize::from(v))?;
        TABLE.get(usize::from(i))
    }

    /// The opcode named `name` (capitals, as in the catalogue).
    pub fn from_name(name: &str) -> Option<Opcode> {
        TABLE.iter().find(|r| r.name == name).map(|r| r.code)
    }

    /// Its op table row.
    pub fn info(self) -> &'static OpInfo {
        let i = INDEX.get(self as usize).copied().unwrap_or(NO_ROW);
        TABLE.get(usize::from(i)).unwrap_or(&FALLBACK)
    }

    /// Its name in capitals.
    pub fn name(self) -> &'static str {
        self.info().name
    }
}

/// Whether `v` is in a block reserved for a deferred group: no byte is, while
/// [`DEFERRED`] is empty.
pub const fn is_deferred(v: u8) -> bool {
    let mut rest: &[(u8, &str)] = &DEFERRED;
    while let [(start, _), tail @ ..] = rest {
        if v >= *start && v - *start < 8 {
            return true;
        }
        rest = tail;
    }
    false
}
