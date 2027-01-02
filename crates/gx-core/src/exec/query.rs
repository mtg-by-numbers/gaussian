//! `gx-core::exec` the query ops, LINK, NOTE, REVEAL, LOOK_AT (CR 113.6, 603.4, 701.20): the queries lane's family. `HAS_SUBTYPE`, `NAME_SHARES`,
//! `NAME_DIFFERS`, `NAMES_DISTINCT`, `BASE_PT`, `TARGET_COUNT`, `TARGETS_ANY`
//! and `TARGETS_ONLY` answer in their `dst` register (1 or 0); an operand that
//! is gone leaves `dst` dead (CR 608.2b). The rest of the family still ends
//! the routine `Unsupported`.
//!
//! This file is declared by `route.rs` with `#[path]`, so `super` is
//! `route` and `super::super` is `exec`.
//!
//! Cost: none; it runs only for these ops. Each reads one or two `chars`
//! entries (or the targets run of one stack object) and writes one register.

use crate::marks::link::LINK_ORIGIN;
use gx_prog::filter::{self as pf, FilterCx};
use gx_prog::op::{Arg, Ctx, Opcode};
use gx_prog::table::name::shares;
use gx_state::event::{EmitStore, Event, EventKind as K, stack_word};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, status};
use gx_view::ce::part::{layer, zone_bit};
use gx_view::derive::{Buffer, Source, ViewId};

use super::super::obj_ops::{has_not_left, live_existing};
use super::super::{Exec, ExecError, SEAT_LIMIT, derive_err, live};
use super::At;

impl Exec<'_> {
    /// Pulls `ViewId::Chars` for a query op, surfacing capacity stalls.
    pub(in crate::exec) fn pull_chars<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        self.work
            .derive
            .pull(&*g, d, ViewId::Chars)
            .map_err(derive_err(pc))?;
        Ok(())
    }

    /// The `chars` entry of the live object `v` names, if it has one.
    /// Caller pulled `ViewId::Chars`.
    fn query_entry<G: EmitStore + Source>(
        &self,
        g: &mut G,
        d: &G::Derived,
        v: u32,
    ) -> Option<gx_state::store::d06_layers::ChEntry>
    where
        G::Derived: Buffer,
    {
        let si = live(g, v)?;
        gx_view::chars::get(&d.view(), si)
    }

    /// The base power and toughness of the object in slot `si` (CR 208.4b): the
    /// value effects set it to, with no counter and no other change.
    fn base_size<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        si: usize,
        pc: u16,
    ) -> Result<(i16, i16), ExecError>
    where
        G::Derived: Buffer,
    {
        self.pull_chars(g, d, pc)?;
        let set =
            gx_view::ce::entries(&d.view()).any(|e| matches!(e.layer, layer::L7A | layer::L7B));
        // Without such an effect the base size is the copied face's. Engine point
        // (CR 208.4b): it is read so whatever effects set it to.
        if (set || self.work.derive.prog.has_entry_sizes())
            && !gx_state::mutant::on("base-size-printed")
        {
            let cx = &mut self.work.derive;
            let base = gx_view::chars::base_size(&*g, d, &cx.prog, &mut cx.work, si)
                .map_err(derive_err(pc))?;
            return Ok(base.unwrap_or((0, 0)));
        }
        let cv = gx_view::chars::get(&d.view(), si).map_or(0, |e| e.copy);
        let r = g.regions();
        let face = gx_view::chars::face_of_patched(self.work.derive.prog, r.patches, cv);
        Ok((face.power, face.toughness))
    }

    /// Sets `a` to 1 or 0, or leaves it dead.
    fn query_set(&mut self, a: Arg, v: Option<bool>) {
        match v {
            Some(x) => self.set(a, u32::from(x)),
            None => {
                if let Arg::Reg(r) = a {
                    self.regs.dead |= 1 << r;
                }
            }
        }
    }

    /// The name ids of two objects (CR 201.2a): both must exist and have a
    /// name (id 0 is none). Caller pulled `ViewId::Chars`.
    fn query_names<G: EmitStore + Source>(
        &self,
        g: &mut G,
        d: &G::Derived,
        x: u32,
        y: u32,
    ) -> Option<(u32, u32)>
    where
        G::Derived: Buffer,
    {
        let (ex, ey) = (self.query_entry(g, d, x)?, self.query_entry(g, d, y)?);
        Some((ex.name, ey.name))
    }

    /// `SOLE_TARGET`: the one object stack object `x` targets into `a`; `a` is
    /// dead when it has none, several or a player (CR 115.1, 707.10d). One object
    /// chosen for several targets is one, whether or not it is still there, and a
    /// spell that left the stack has the targets it last had (CR 608.2h).
    fn sole_target<G: EmitStore + ?Sized>(&mut self, g: &mut G, a: Arg, x: Option<u32>) {
        let found = x.and_then(|o| self.query_targets(g, o).or_else(|| self.held_targets(g, o)));
        let sole = found.and_then(|(ts, n)| {
            let (&t, rest) = ts.get(..n)?.split_first()?;
            (t >= SEAT_LIMIT && rest.iter().all(|&u| u == t)).then_some(t)
        });
        match sole {
            Some(t) => self.set(a, t),
            None => {
                if let Arg::Reg(r) = a {
                    self.regs.dead |= 1 << r;
                }
            }
        }
    }

    /// The targets departed spell `o` last had, as the ability's event group holds them.
    fn held_targets<G: EmitStore + ?Sized>(
        &self,
        g: &mut G,
        o: u32,
    ) -> Option<([u32; RUN], usize)> {
        let (_, img) = crate::act::held_spell(g, self.group, o)?;
        let mut out = [0u32; RUN];
        let mut n = 0;
        let was = img.targets().iter();
        for (to, &t) in out
            .iter_mut()
            .zip(was.filter(|&&t| t != crate::exec::UNCHOSEN))
        {
            *to = t;
            n += 1;
        }
        Some((out, n))
    }

    /// The targets of stack object `o`, chosen when it was put on the stack
    /// (CR 115.9a, 115.9c, 700.2c): the chosen modes' entries of the run, each
    /// an ObjRef or a seat, and an "X target" run word's picks (CR 601.2c).
    fn query_targets<G: EmitStore + ?Sized>(
        &self,
        g: &mut G,
        o: u32,
    ) -> Option<([u32; RUN], usize)> {
        let si = live(g, o)?;
        let prog = self.work.derive.prog;
        let (first, n, spell) = {
            let r = g.regions();
            let s = r.slots.get(si)?;
            if s.zone != zone::stack(r.n) {
                return None;
            }
            let Some((first, n)) = stack_word::run(s.targets_at) else {
                return Some(([0; RUN], 0));
            };
            (first, n, crate::control::resolve::effect_of(prog, s))
        };
        // The picks of a run word lie past the places: no mode range holds them. Read
        // only for an entry the mode range leaves out.
        let mut picks = None;
        let rg =
            spell.map(|sp| crate::control::cast::modes::range(g, prog, &sp, ObjRef::from_u32(o)));
        let r = g.regions();
        let mut out = [0u32; RUN];
        let mut count = 0usize;
        for i in 0..n {
            // CR 115.9a: an "up to" target left unchosen was not chosen.
            let t = r.targets.get(first + i).map_or(0, |t| t.to_u32());
            if t == crate::exec::UNCHOSEN {
                continue;
            }
            if rg.is_some_and(|m| !m.has(i))
                && i < *picks.get_or_insert_with(|| {
                    spell.map_or(RUN, |sp| {
                        usize::from(prog.run_word(sp.routine)).wrapping_sub(1)
                    })
                })
            {
                continue;
            }
            if let Some(dst) = out.get_mut(count) {
                *dst = t;
                count += 1;
            }
        }
        Some((out, count))
    }

    /// The filter a `filter` operand names in the routine's constant pool.
    fn query_filter(
        routine: &super::super::Routine<'_>,
        a: Arg,
        pc: u16,
        op: Opcode,
    ) -> Result<pf::Filter, ExecError> {
        routine
            .consts
            .get(usize::from(Self::imm(a))..)
            .and_then(pf::Filter::decode)
            .ok_or(ExecError::Operand { pc, op })
    }

    /// The first live object at or after slot `from` that passes `f`.
    /// Caller pulled `ViewId::Chars`.
    fn query_next<G: EmitStore + Source>(
        &self,
        g: &mut G,
        d: &G::Derived,
        f: &pf::Filter,
        from: usize,
    ) -> Option<u32>
    where
        G::Derived: Buffer,
    {
        let n = g.regions().slots.len();
        let named = f.only_zone(zone_bit::BATTLEFIELD);
        for si in from..n {
            if gx_view::chars::get_named(&d.view(), named, si).is_none() {
                continue;
            }
            let Some(&s) = g.regions().slots.get(si) else {
                break;
            };
            if s.zone == zone::NONE || zone::no_card(&s, g.regions().n) {
                continue;
            }
            let o = ObjRef {
                slot: si as u16,
                incarnation: s.incarnation,
            }
            .to_u32();
            if self.query_passes(g, d, f, o) {
                return Some(o);
            }
        }
        None
    }

    /// Whether `t` (a target) passes filter `f` for the running ability.
    /// Caller pulled `ViewId::Chars`.
    fn query_passes<G: EmitStore + Source>(
        &self,
        g: &mut G,
        d: &G::Derived,
        f: &pf::Filter,
        t: u32,
    ) -> bool
    where
        G::Derived: Buffer,
    {
        if t < SEAT_LIMIT {
            return false;
        }
        let Some(si) = live(g, t) else {
            return false;
        };
        if g.regions()
            .slots
            .get(si)
            .is_none_or(|s| s.status & status::PHASED_OUT != 0)
        {
            return false;
        }
        let Some(e) = self.query_entry(g, d, t) else {
            return false;
        };
        self.entry_passes(g, d, f, t, &e)
    }

    /// Whether the object `t`, with the characteristics `e`, passes filter `f` for the
    /// running ability. Caller pulled `ViewId::Chars`.
    pub(in crate::exec) fn entry_passes<G: EmitStore + Source>(
        &self,
        g: &mut G,
        d: &G::Derived,
        f: &pf::Filter,
        t: u32,
        e: &gx_state::store::d06_layers::ChEntry,
    ) -> bool
    where
        G::Derived: Buffer,
    {
        let Some(si) = live(g, t) else {
            return false;
        };
        let source = self
            .ctx
            .slots
            .get(Ctx::Source as usize)
            .copied()
            .unwrap_or(0);
        let mut cx = FilterCx {
            controller: self
                .ctx
                .slots
                .get(Ctx::Controller as usize)
                .copied()
                .unwrap_or(0) as u8,
            source,
            attached: if f.reads_attached() {
                crate::trigger::attached_of(g.regions().slots, source)
            } else {
                0
            },
            source_card: if f.reads_source_card() {
                crate::act::lki::source_card_for_resolving(g, source)
            } else {
                0
            },
            protector: crate::chosen::protector_cx(g, f, source),
            // CR 510.2: the source's damage seats, read only for the history atom.
            mark: crate::target::mark_of(g, f, source),
            // CR 107.3a: the X the spell or ability announced.
            x: gx_prog::filter::x_i16(self.ctx.slots.get(Ctx::X as usize).copied().unwrap_or(0)),
            ..FilterCx::default()
        };
        self.fill_names(g, d, f, &mut cx);
        // CR 607.2, 608.2d: the choice made as it resolves, else the ability's
        // source's own, read only for an atom that asks for it.
        crate::chosen::fill_resolving(g, f, &mut cx, self.stack_obj);
        self.fill_event(g, f, &mut cx); // CR 603.2
        // CR 608.2h: the values the routine computed before this op.
        crate::filter_cx::regs::fill(&mut cx, f, &self.regs.r, self.regs.dead);
        // CR 608.2b, 115.3: the targets the resolving object holds.
        crate::filter_cx::targets::fill_resolving(g, d, f, &mut cx, self.stack_obj);
        let mut c =
            gx_view::chars::candidate(self.work.derive.prog, e, t, f, g.regions().slots.get(si));
        // CR 508.1b: whom the creature attacks, from the combat table.
        let r = g.regions();
        if f.reads_defender() {
            let v = d.view();
            c.defender = crate::control::combat::defender_code(&r, &v, si, cx.controller, f);
            c.blocked_by = crate::control::combat::blocked_by_bits(&r, f, t, &cx, self.stack_obj);
            crate::facts::fill_object_facts(&mut c, &r, si);
        }
        crate::facts::fill_damage_pair(&mut c, f, &r, &cx, t);
        // CR 122.1: the count of counters on the object.
        gx_view::chars::fill_counters(&mut c, f, r.counter_spill, r.slots.get(si));
        // CR 700.9: the attachment state.
        let st = (&*r.slots, &*r.counter_spill);
        gx_view::chars::fill_worn(
            &mut c,
            f,
            (&d.view(), self.work.derive.prog),
            st,
            (si, cx.controller),
        );
        let prog = self.work.derive.prog;
        gx_view::chars::fill_printed(&mut c, f, prog, r.patches, r.slots.get(si)); // CR 702.29b
        gx_view::chars::fill_family(&mut c, f, (d.view().chars_spill, &*r.patches), prog, e); // CR 702.51a
        crate::trigger::suspend::fill_given(&mut c, f, &r, si); // CR 702.62a
        crate::filter_cx::shared::fill(&mut c, f, g, (&d.view(), prog), (si, &cx)); // CR 109.3
        pf::test(f, &c, &cx)
    }

    /// REVEAL, LOOK_AT and LINK: each stages one event for a live object.
    /// REVEAL makes it known to a seat mask and LOOK_AT to one seat (CR
    /// 701.20a, 701.20e); LINK records link id `b` against the owner (CR 607.1).
    fn info_step<G: EmitStore>(
        &mut self,
        g: &mut G,
        routine: &super::super::Routine<'_>,
        ins: &gx_prog::op::Instr,
        pc: u16,
    ) -> Result<(), ExecError> {
        let (op, [a, b, _]) = (ins.op, ins.args);
        let bad = ExecError::Operand { pc, op };
        let Some(o) = self
            .val(routine, a, pc, op)?
            .filter(|&o| live(g, o).is_some())
        else {
            return Ok(());
        };
        let ev = if op == Opcode::Link {
            let src = self
                .ctx
                .slots
                .get(Ctx::Source as usize)
                .copied()
                .unwrap_or(0);
            let tag = crate::trigger::link::tag(src);
            Event::new(K::LinkSet, 0)
                .with_a(o)
                .with_b(u32::from(Self::imm(b)) | u32::from(tag) << 16)
        } else {
            let n = g.regions().n as u32;
            let m = self.val(routine, b, pc, op)?.ok_or(bad)?;
            let (kind, mask) = match op {
                // CR 701.20a: shown to every player; mask bits past the
                // game's seats name nobody (`#255` is "all players").
                Opcode::Reveal => (K::Reveal, m & ((1 << n) - 1)),
                _ if m < n => (K::LookAt, 1 << m),
                _ => return Err(bad),
            };
            Event::new(kind, 0).with_a(o).with_b(mask)
        };
        self.stage(ev, pc)?;
        // The link that the `DELAY` after it takes back is read by nothing else.
        if op == Opcode::Link && Self::imm(b) != u16::from(gx_prog::delayed::LINK) {
            let origin = self.origin(g);
            self.stage_origin(o, (LINK_ORIGIN, origin), pc)?;
        }
        // Engine point (CR 701.20b): wrong, a revealed card leaves its zone
        // for exile.
        if op == Opcode::Reveal && gx_state::mutant::on("reveal-moves-card") {
            use gx_state::zone::{self, Cause, Pos, pack_dest};
            let to = pack_dest(zone::exile(g.regions().n), Pos::Top);
            self.stage(Event::zone_move(0, o, to, Cause::Effect), pc)?;
        }
        Ok(())
    }

    /// CR 201.2b: whether every object passing `f` has a distinct non-zero name.
    fn names_distinct<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        f: &pf::Filter,
        pc: u16,
        bad: ExecError,
    ) -> Result<bool, ExecError>
    where
        G::Derived: Buffer,
    {
        self.pull_chars(g, d, pc)?;
        self.blocked_known(g, f, pc)?; // CR 608.2h
        let mut names = [0u32; 32];
        let mut n = 0usize;
        let mut all = true;
        let mut from = 0usize;
        while let Some(o) = self.query_next(g, d, f, from) {
            from = usize::from(ObjRef::from_u32(o).slot) + 1;
            let name = self.query_entry(g, d, o).map_or(0, |e| e.name);
            if name == 0 || names.iter().take(n).any(|&x| shares(x, name)) {
                all = false;
            }
            let Some(cell) = names.get_mut(n) else {
                return Err(bad);
            };
            *cell = name;
            n += 1;
        }
        Ok(all)
    }

    /// The number `prop` (a `pf::values` code) asks for of the objects passing `f`: its
    /// different values among them, or the size of the largest group that shares one. Past
    /// 128 values it refuses. `OTHER` leaves the routine's own source out of the set; `SET`
    /// counts the members of a set register, whatever zone they are in, and takes no filter:
    /// a card revealed and shuffled into a library as it was discarded counts too (CR 701.9c).
    fn count_distinct<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        f: &pf::Filter,
        index: Arg,
        (pc, op): (u16, Opcode),
    ) -> Result<u32, ExecError>
    where
        G::Derived: Buffer,
    {
        self.pull_chars(g, d, pc)?;
        self.blocked_known(g, f, pc)?; // CR 608.2h
        let prog = self.work.derive.prog;
        let bad = ExecError::Operand { pc, op };
        let pf::values::Asked { prop, other, set } =
            pf::values::read(Self::imm(index)).ok_or(bad)?;
        let set = match set {
            Some(i) if f.is_any() => Some(self.set_reg(g, Arg::Imm(u16::from(i)), pc, op)?),
            Some(_) => return Err(bad),
            None => None,
        };
        let source = self.ctx_of(Ctx::Source);
        // Engine points: each object counts for a value of its own (CR 208.1, 201.2).
        let every = match prop {
            pf::values::NAMES => gx_state::mutant::on("distinct-names-counts-objects"),
            _ => gx_state::mutant::on("distinct-counts-objects"),
        };
        let mut seen = gx_view::chars::values::Values::new(prop);
        let mut from = 0usize;
        while let Some(o) = match set {
            // Engine point (CR 608.2c): counts every permanent instead.
            Some((t, reg)) if !gx_state::mutant::on("distinct-set-is-the-battlefield") => {
                Self::member_from(g, t, reg, from)
            }
            _ => self.query_next(g, d, f, from),
        } {
            from = usize::from(ObjRef::from_u32(o).slot) + 1;
            // CR 109.2: "other" leaves the source out. Engine point: counts it.
            if other && o == source && !gx_state::mutant::on("distinct-counts-the-source") {
                continue;
            }
            let Some(mut e) = self.query_entry(g, d, o) else {
                continue;
            };
            // Engine point: reads the printed power (CR 208.1, 613).
            if gx_state::mutant::on("distinct-reads-printed-power") {
                e.power = gx_view::chars::face_of_patched(prog, g.regions().patches, e.copy).power;
            }
            if prop == pf::values::COUNTER_KINDS {
                let r = g.regions();
                let s = r.slots.get(usize::from(ObjRef::from_u32(o).slot));
                s.and_then(|s| seen.add_counters(r.counter_spill, s, every))
                    .ok_or(bad)?;
                continue;
            }
            seen.add(prog, &e, every).ok_or(bad)?;
        }
        Ok(seen.number())
    }

    /// `BASE_PT`: the base power (index 0) or toughness (1) of the object `x`, of none that is gone or phased
    /// out (CR 208.4b, 702.26b); index 2 asks whether it has not left, as one that phased out has not (CR
    /// 610.3a, 702.26d).
    fn base_pt<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        (a, x, which): (Arg, Option<u32>, u16),
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        if which == gx_prog::op::BASE_PT_HAS_NOT_LEFT {
            let there = x.is_some_and(|o| has_not_left(g, o));
            self.query_set(a, there.then_some(false));
            return Ok(());
        }
        match x.and_then(|o| live_existing(g, o)) {
            Some(si) => {
                let (p, t) = self.base_size(g, d, si, pc)?;
                self.set(a, if which == 0 { p } else { t } as i32 as u32);
            }
            None => self.query_set(a, None),
        }
        Ok(())
    }

    /// Runs one of the query ops, LINK, NOTE, REVEAL, LOOK_AT (CR 113.6, 603.4, 701.20).
    pub(super) fn query_step<
        J: Journal,
        L: FullLog + ?Sized,
        G: EmitStore + Source,
        C: ChanceSource,
    >(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        chance: &mut C,
        at: &At<'_, '_>,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        // `J` is the journal the lane's `emit` calls name.
        let _ = (&log, &chance, core::marker::PhantomData::<J>);
        let (routine, ins, pc) = (at.routine, at.ins, at.pc);
        let op = ins.op;
        let [a, b, c] = ins.args;
        let bad = ExecError::Operand { pc, op };
        let x = self.val(routine, b, pc, op)?;
        match op {
            // CR 205.3, 702.73a: the object has the subtype (changed sets and changeling count).
            Opcode::HasSubtype => {
                let id = Self::imm(c);
                let r = if let Some(o) = x {
                    self.pull_chars(g, d, pc)?;
                    self.query_entry(g, d, o)
                        .map(|e| gx_view::chars::has_subtype(self.work.derive.prog, &e, id))
                } else {
                    None
                };
                self.query_set(a, r);
            }
            // CR 201.2a, 201.2c: shares a name / has a different one.
            Opcode::NameShares | Opcode::NameDiffers => {
                let y = self.val(routine, c, pc, op)?;
                let r = match (x, y) {
                    (Some(x), Some(y)) => {
                        self.pull_chars(g, d, pc)?;
                        self.query_names(g, d, x, y)
                    }
                    _ => None,
                };
                self.query_set(
                    a,
                    r.map(|(p, q)| {
                        let named = p != 0 && q != 0;
                        named && (names_equal(p, q) == (op == Opcode::NameShares))
                    }),
                );
            }
            // CR 201.2b: every matching object has a name no other has.
            Opcode::NamesDistinct => {
                let f = Self::query_filter(routine, b, pc, op)?;
                let all = self.names_distinct(g, d, &f, pc, bad)?;
                self.query_set(a, Some(all));
            }
            // CR 208.1, 205.2a, 305.6, 105.2: how many different values.
            Opcode::CountDistinct => {
                let f = Self::query_filter(routine, b, pc, op)?;
                let n = self.count_distinct(g, d, &f, c, (pc, op))?;
                self.set(a, n);
            }
            // CR 208.4b, 610.3a: the base size of the object, or whether it has not left.
            Opcode::BasePt => self.base_pt(g, d, (a, x, Self::imm(c)), pc)?,
            // CR 115.9a: how many times targets were chosen.
            Opcode::TargetCount => match x.and_then(|o| self.query_targets(g, o)) {
                Some((_, n)) => self.set(a, n as u32),
                None => self.query_set(a, None),
            },
            // CR 115.1, 707.10d: the one object a stack object targets.
            Opcode::SoleTarget => self.sole_target(g, a, x),
            // CR 115.9b, 115.9c: some / only the chosen targets pass the filter.
            Opcode::TargetsAny | Opcode::TargetsOnly => {
                let f = Self::query_filter(routine, c, pc, op)?;
                let Some((ts, n)) = x.and_then(|o| self.query_targets(g, o)) else {
                    self.query_set(a, None);
                    return Ok(());
                };
                if n > 0 {
                    self.pull_chars(g, d, pc)?;
                }
                self.blocked_known(g, &f, pc)?; // CR 608.2h
                let mut hits = 0;
                for &t in ts.iter().take(n) {
                    hits += usize::from(self.query_passes(g, d, &f, t));
                }
                let r = targets_pass(op == Opcode::TargetsAny, hits, n);
                self.query_set(a, Some(r));
            }
            Opcode::Reveal | Opcode::LookAt | Opcode::Link => {
                self.info_step(g, routine, ins, pc)?
            }
            _ => return Err(ExecError::Unsupported(op)),
        }
        Ok(())
    }
}

/// The most entries a targets run holds (an "X target" run word's picks included).
const RUN: usize = stack_word::MAX_TARGETS;

/// The answer of `TARGETS_ANY` (some of `n` chosen targets fit, `hits`) or
/// `TARGETS_ONLY` (every one does; CR 115.9b, 115.9c).
fn targets_pass(any: bool, hits: usize, n: usize) -> bool {
    if any { hits > 0 } else { n > 0 && hits == n }
}

/// Whether two name ids are one name (CR 201.2a); the test-only wrong engine
/// `name-shares-any-named` reads any two as sharing.
fn names_equal(p: u32, q: u32) -> bool {
    shares(p, q) || gx_state::mutant::on("name-shares-any-named")
}
