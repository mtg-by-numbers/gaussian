//! No compiled routine reads a number, or the 0 a choice that found nothing leaves, as an object
//! or a player (CR 608.2d). A seat is stored as its number, so a 0 read there is the first player:
//! a shield whose chosen permanent was never chosen sent the damage to them (#7773).
//!
//! The walk follows what each register may hold through every routine of every compiled card. What
//! an operand reads comes from the op table (`Slot::Obj`: "an object or a seat"), and for `SHIELD`
//! and `FOLLOW`, whose `val` operands hold one, from the op's own form (`gx_prog::op::once_source`,
//! `redirect_dest`). What an op writes is a number unless [`gives`] says otherwise, so a new op
//! that gives an object fails here until it is named. A jump on the register itself, or on the
//! mask of the choice that filled the set it was taken from, is the test between.

gx_alloc::install!();

use gx_compile::case::CaseBar;
use gx_compile::class::ClassBar;
use gx_compile::filter::Subtypes;
use gx_compile::effects::LIVE_SCOPE;
use gx_compile::layout;
use gx_front::{lower, ogram};
use gx_prog::filter::prop;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{self, Arg, Ctx, Instr, OpGroup, Opcode, Slot};

/// An object or a seat, a number made from one (a seat in a chooser's word or a packed list), or a
/// dead register, which every op skips.
const REF: u8 = 1;
/// A number.
const NUM: u8 = 2;
/// The 0 that stands for nothing: a literal 0, or an op that found nothing.
const NONE: u8 = 4;
/// A literal that is not 0.
const WORD: u8 = 8;
/// A mask of seats a player picked.
const SEATS: u8 = 16;
/// No op has written the register yet: 0 too.
const UNSET: u8 = 32;

/// The `GET` property that counts the secret answers equal to its operand.
const COUNTED: u16 = prop::SECRET as u16 | (gx_prog::filter::secret::HOW_MANY as u16) << 8;

/// Whether `op`'s first operand names the set register it fills, not a register it writes.
const fn names_a_set(op: Opcode) -> bool {
    matches!(op, Opcode::ChooseObj | Opcode::ChooseHand | Opcode::Search)
}

/// What `ins` leaves in the register it writes, given what its operands may hold. An op that makes
/// or finds one object marks its register dead when there is none, so it gives an object.
fn gives(ins: &Instr, held: impl Fn(Arg) -> u8) -> u8 {
    use Opcode as O;
    let [_, b, c] = ins.args;
    match ins.op {
        O::Load => match b {
            Arg::Imm(0) => NONE,
            // No seat has this number: "no defender yet", or every player as the one who chooses.
            Arg::Imm(255) => REF,
            Arg::Imm(_) => WORD,
            b => held(b),
        },
        // The same, with how many each of them chooses in the bits above.
        O::Add if c == Arg::Imm(255) => REF,
        // What is computed from a seat or a mask of seats names seats still.
        O::Add | O::Sub | O::Mul | O::Div | O::Lt if (held(b) | held(c)) & (REF | SEATS) != 0 => REF,
        O::Max | O::Min if b == c => held(b),
        O::ChooseSeat => SEATS,
        O::Get if c == Arg::Imm(u16::from(prop::SEAT_BIT)) => SEATS,
        O::ForEachObj | O::ForEachSeat | O::ForEachIn | O::Target | O::Follow | O::Drawn
        | O::ChooseRandom | O::Manifest | O::CreateToken | O::CreateTokenCopy
        | O::CreateTokenCopyTapped | O::CopyStackObject | O::CopyStackObjectSame
        | O::CopyStackObjectTo | O::CopyStackObjectFor | O::CopyValue | O::SoleTarget
        | O::EventLoad | O::OpenAttraction => REF,
        // A property that names an object or a player is dead for an object that is gone.
        O::Get if names_someone(c) => REF,
        _ => NUM,
    }
}

/// Whether the `GET` property `p` is an object or a player.
fn names_someone(p: Arg) -> bool {
    // CR 701.54e: the Ring-bearer of a player is an object, dead when they have none.
    // CR 607.2d, 800.4a: the player a permanent chose, dead when it chose none.
    let chosen = u16::from(prop::CHOSEN) | u16::from(gx_prog::chosen::kind::PLAYER) << 8;
    p == Arg::Imm(chosen)
        || matches!(p, Arg::Imm(p) if matches!(p as u8,
        prop::CONTROLLER | prop::OWNER | prop::ATTACHED | prop::GIFTED | prop::ATTACKED | prop::DEFENDING
        | prop::PLAYER_OR_CONTROLLER | prop::ENCHANTED_PLAYER | prop::HOST_OWNER | prop::HOST_LKI
        | prop::GIVEN_BY | prop::SOURCE_OF | prop::EVENT_OTHER
        | prop::RING_BEARER))
}

/// Whether the `GET` property `p` is one that no player has.
fn sizes(p: Arg) -> bool {
    matches!(p, Arg::Imm(p) if matches!(p as u8, prop::MANA_VALUE | prop::POWER | prop::TOUGHNESS))
}

/// What may stand, beside an object or a seat, where `ins` reads one: 0 where the op itself takes
/// it for nothing, and the packed word of a choice.
fn may_read(ins: &Instr, slot: usize) -> u8 {
    match ins.op {
        // No object is in a set or passes a filter, and the copiable values of none are dead.
        Opcode::Test | Opcode::InSet | Opcode::SetAdd | Opcode::CopyValue => NONE,
        // The one a live "each other" leaves out: none left out.
        Opcode::AddEffect if matches!(ins.args[0], Arg::Imm(e) if e & LIVE_SCOPE != 0) => NONE,
        // So is what only an object has: no player has a size or a mana value.
        Opcode::Get if names_someone(ins.args[2]) || sizes(ins.args[2]) => NONE,
        // The answer that is counted: a word's number, or the bit of a player voted for (CR 701.38b).
        Opcode::Get if ins.args[2] == Arg::Imm(COUNTED) => WORD | SEATS,
        // Myriad's loop over its tokens takes a new defender when none is left for the last one, so
        // on its first round; the walk does not see that the first round always does.
        Opcode::EnterAttacking if slot == 1 => UNSET,
        _ if slot == 2 && (ins.op.info().group == OpGroup::Choice || ins.op == Opcode::Search) => WORD,
        _ => 0,
    }
}

/// The operands of `ins` read as an object or a seat.
fn reads(ins: &Instr) -> Vec<(usize, Arg)> {
    let mut out: Vec<(usize, Arg)> = (ins.op.info().slots.iter().zip(ins.args).enumerate())
        .filter_map(|(k, (s, a))| (*s == Slot::Obj).then_some((k, a)))
        .collect();
    match (ins.op, ins.args) {
        (Opcode::Follow, [_, a, _]) => out.push((1, a)),
        (Opcode::Shield, [to, from, Arg::Imm(form)]) => {
            out.push((0, to));
            if form & 0x80 != 0 && op::once_source(form) {
                out.push((1, from));
            }
            if form & 0x80 != 0 && op::redirect_dest(form) {
                out.push((2, Arg::Reg((form >> op::SHIELD_PROPS_SHIFT) as u8)));
            }
        }
        _ => {}
    }
    out
}

const N: usize = op::REGS as usize;

/// What each register may hold, and the register each one is a true answer about: 1 + the register
/// `TEST` asked, which is no 0 where the answer is yes.
#[derive(Clone, Copy, PartialEq)]
struct State {
    held: [u8; N],
    about: [u8; N],
}

impl State {
    fn join(self, o: State) -> State {
        State {
            held: std::array::from_fn(|i| self.held[i] | o.held[i]),
            about: std::array::from_fn(|i| if self.about[i] == o.about[i] { o.about[i] } else { 0 }),
        }
    }

    /// The state where register `r` is 0 (`zero`), or is not.
    fn where_reg(mut self, a: Arg, zero: bool) -> State {
        let Arg::Reg(r) = a else { return self };
        let r = usize::from(r);
        if zero {
            // A seat's own 0 is still that seat.
            if self.held[r] & REF == 0 {
                self.held[r] = NONE;
            }
        } else {
            self.held[r] &= !(NONE | UNSET);
            if let Some(x) = usize::from(self.about[r]).checked_sub(1) {
                self.held[x] &= !(NONE | UNSET);
            }
        }
        self
    }

    fn write(&mut self, r: u8, holds: u8, about: u8) {
        self.held[usize::from(r)] = holds;
        for a in &mut self.about {
            if *a == r + 1 {
                *a = 0;
            }
        }
        self.about[usize::from(r)] = about;
    }
}

/// The state after `i`, an op that does not jump.
fn after(i: &Instr, st: State) -> State {
    let held = |a: Arg| held(&st, a);
    let mut out = st;
    if let (Slot::Dst, Arg::Reg(r)) = (i.op.info().slots[0], i.args[0])
        && !names_a_set(i.op)
    {
        let about = match (i.op, i.args) {
            (Opcode::Test, [_, _, Arg::Reg(o)]) if o != r => o + 1,
            (Opcode::Load, [_, Arg::Reg(x), _]) => st.about[usize::from(x)],
            (Opcode::Max | Opcode::Min, [_, Arg::Reg(x), y]) if y == Arg::Reg(x) => st.about[usize::from(x)],
            _ => 0,
        };
        out.write(r, gives(i, held), about);
    }
    if let (Slot::Dst, Arg::Reg(r)) = (i.op.info().slots[2], i.args[2]) {
        out.write(r, NUM, 0);
    }
    if let (Slot::Other, Arg::Reg(r)) = (i.op.info().slots[2], i.args[2])
        && r != 0
    {
        out.write(r, REF, 0);
    }
    // The register of a token made with a template or a size is in the form word.
    if matches!(i.op, Opcode::CreateTokenCopyExcept | Opcode::CreateTokenSized)
        && let Arg::Imm(form) = i.args[0]
    {
        out.write((form & 7) as u8, REF, 0);
    }
    out
}

/// What operand `a` may hold.
fn held(st: &State, a: Arg) -> u8 {
    match a {
        Arg::Reg(r) => st.held[usize::from(r)],
        Arg::Ctx(Ctx::EventN | Ctx::X) => NUM,
        Arg::Ctx(_) => REF,
        _ => NUM,
    }
}

/// The pcs, registers and holdings of `ops` that may read what is no object or seat.
fn wrong_reads(ops: &[Op], targets: usize) -> Vec<(usize, u8, u8)> {
    let ins: Vec<Instr> = ops.iter().map(|o| Instr::decode(*o).expect("a compiled op")).collect();
    let mut at: Vec<Option<State>> = vec![None; ins.len()];
    // The targets stand in the first registers as the routine starts.
    let start = State { held: std::array::from_fn(|r| if r < targets { REF } else { UNSET }), about: [0; N] };
    let mut todo = vec![(0usize, start)];
    let to = |a: Arg| match a {
        Arg::Imm(p) => usize::from(p),
        _ => usize::MAX,
    };
    while let Some((pc, st)) = todo.pop() {
        let Some(slot) = at.get_mut(pc) else { continue };
        let joined = slot.map_or(st, |old| old.join(st));
        if *slot == Some(joined) {
            continue;
        }
        *slot = Some(joined);
        let (i, st) = (&ins[pc], joined);
        let [a, b, c] = i.args;
        match i.op {
            Opcode::Ret | Opcode::Return => {}
            Opcode::Jump => todo.push((to(a), st)),
            // Back into the loop with its next object, or out of it.
            Opcode::Next => todo.extend([(to(a), st), (pc + 1, st)]),
            Opcode::JumpIf => todo.extend([(to(b), st.where_reg(a, false)), (pc + 1, st.where_reg(a, true))]),
            Opcode::JumpIfNot => todo.extend([(to(b), st.where_reg(a, true)), (pc + 1, st.where_reg(a, false))]),
            Opcode::ForEachObj | Opcode::ForEachSeat | Opcode::ForEachIn => {
                todo.extend([(to(c), st), (pc + 1, after(i, st))]);
            }
            Opcode::Follow => {
                if let Arg::Imm(p) = c {
                    todo.push((usize::from(p), st));
                }
                todo.push((pc + 1, after(i, st)));
            }
            _ => todo.push((pc + 1, after(i, st))),
        }
    }
    let mut out = Vec::new();
    for (pc, (i, st)) in ins.iter().zip(&at).enumerate() {
        let Some(st) = st else { continue };
        for (slot, a) in reads(i) {
            let mut fine = REF | may_read(i, slot);
            if fine & NONE != 0 {
                fine |= UNSET;
            }
            let bad = held(st, a) & !fine;
            if let Arg::Reg(r) = a
                && bad != 0
            {
                out.push((pc, r, bad));
            }
        }
    }
    out
}

#[test]
fn no_routine_reads_a_number_or_nothing_as_an_object_or_a_player() {
    let Some(dir) = ogram::default_dir() else {
        println!("ref-registers: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    let st = Subtypes::default();
    st.set_card_names(cards.iter().enumerate().map(|(i, l)| (l.name.as_str(), i as u16 + 1)));
    let (mut walked, mut wrong) = (0usize, Vec::new());
    for l in cards.iter() {
        st.next_judged();
        let faces: Vec<&gx_ir::card::Card> = std::iter::once(&l.card).chain(&l.faces).collect();
        let levels: Vec<ClassBar> = (l.levels.iter())
            .map(|lv| ClassBar { cost: lv.cost, first: lv.first })
            .collect();
        let case = l.case.map(|m| CaseBar { to_solve: m.to_solve, solved_first: m.solved_first });
        let Ok(rows) = layout::compile_lowered(&faces, l.layout, &levels, case, &st) else { continue };
        for r in &rows {
            let abilities = r.abilities.iter().map(|a| ("ability", &a.ops, a.targets.len()));
            let triggers = r.triggers.iter().map(|t| ("trigger", &t.ops, t.targets.len()));
            for (what, ops, targets) in std::iter::once(("spell", &r.ops, r.targets.len())).chain(abilities).chain(triggers) {
                walked += 1;
                for (pc, reg, may) in wrong_reads(ops, targets) {
                    let mut text = String::new();
                    op::disassemble(ops, &mut text).expect("a compiled routine prints");
                    let may = if may & (NONE | UNSET) != 0 { "nothing" } else { "a number" };
                    wrong.push(format!("{} {what}: op {pc} reads r{reg}, which may hold {may}\n{text}", l.oracle_id));
                }
            }
        }
    }
    println!("ref-registers: {walked} routines, {} wrong reads", wrong.len());
    assert!(walked != 0, "no card of the release compiles");
    assert!(
        wrong.is_empty(),
        "{} read(s) of a number, or of nothing, as an object or a player; the 0 of nothing is the \
         first player, so write the step through `routine::if_there`:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// The walk finds the program that sent the damage to the first player (#7773), a number read as a
/// card, and takes the jump on the register itself or on a yes about it.
#[test]
fn the_walk_tells_a_read_of_nothing_from_a_guarded_one() {
    let reads = |text: &str| {
        let mut ops = [Op::ZERO; 16];
        let n = op::assemble(text, &mut ops).expect("assembles");
        wrong_reads(&ops[..n], 0)
    };
    let picked = "LOAD r0, #0\nADD r1, ctx.controller, #1\nCHOOSE_OBJS r2, #0, r1\nFOR_EACH_IN r0, s0, #4\n";
    assert_eq!(reads(&format!("{picked}SHIELD r0, #65535, #0\nRET")), [(4, 0, NONE)]);
    assert_eq!(reads(&format!("{picked}DEAL_DAMAGE ctx.self, r0, #2\nRET")), [(4, 0, NONE)]);
    // A redirect's destination is a register its form names.
    let form = op::SHIELD_REDIRECT_DEST;
    assert_eq!(reads(&format!("{picked}SHIELD ctx.controller, #1, #{form}\nRET")), [(4, 0, NONE)]);
    assert_eq!(reads(&format!("{picked}JUMP_IF_NOT r0, #6\nSHIELD r0, #65535, #0\nRET")), []);
    assert_eq!(reads(&format!("{picked}TEST r1, #0, r0\nJUMP_IF_NOT r1, #7\nTAP r0\nRET")), []);
    // Before any op wrote it, too.
    assert_eq!(reads("TAP r3\nRET"), [(0, 3, UNSET)]);
    let had = "COUNT_COUNTERS r0, ctx.self, #1\nJUMP_IF_NOT r0, #3\nTAP r0\nRET";
    assert_eq!(reads(had), [(2, 0, NUM)]);
}
