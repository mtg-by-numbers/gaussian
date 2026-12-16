//! The explicit events for kinds the grid cannot reach, for `rollback_oracle`
//! (a pure move out of it): `extra_fn!()` expands to `extra` inside each
//! seat-count module, so it sees that module's `St`, `Dv` and `K`.

macro_rules! extra_fn {
    () => {
        /// The explicit events for kinds the grid cannot reach, after
        /// any setup they need (applied to `g` unjournalled), and their
        /// payload length in `w`.
        fn extra(
            k: K,
            i: usize,
            g: &mut St,
            d: &mut Dv,
            objs: &[u32; 10],
            w: &mut [u16; 192],
        ) -> Option<(Event, usize)> {
            let mut pre = |g: &mut St, ev: Event, p: &[u16]| {
                if let Err(e) = emit::<NoJournal, (), St>(g, d, &mut (), &ev, p) {
                    panic!("setup {ev:?}: {e:?}");
                }
            };
            let attack = Event::new(K::DeclareAttacker, 1).with_a(objs[0]).with_b(1);
            let ev = match k {
                K::StackWord => Event::new(K::StackWord, 1)
                    .with_a(objs[5])
                    .with_b(objs[7])
                    .with_c(1 << 8),
                K::Chance => Event::chance(1, Purpose::Die, 1, 0, SourceFlag::Rng),
                K::Draw => Event::draw(1, 2, g.obj(8).expect("top").to_u32()),
                K::AddMana => Event::new(k, 1)
                    .with_seat(1 + i as u8)
                    .with_c(mana::word(mana::key(0, 1, mana::GENERIC), 1 + i as u8)),
                K::SpendMana => {
                    let key = mana::key(0, 1, mana::GENERIC);
                    let add = Event::new(K::AddMana, 1)
                        .with_seat(1)
                        .with_c(mana::word(key, 2));
                    pre(g, add, &[]);
                    Event::new(K::SpendMana, 1)
                        .with_seat(1)
                        .with_c(mana::word(key, 1))
                }
                K::PushAbility => Event::new(K::PushAbility, 1)
                    .with_seat(2)
                    .with_a((7 * N + 7) as u32)
                    .with_b(objs[1])
                    .with_c(3),
                K::CopyStack => Event::new(K::CopyStack, 1)
                    .with_seat(1)
                    .with_a((7 * N + 8) as u32)
                    .with_b(objs[5]),
                K::PopStack => Event::new(K::PopStack, 1)
                    .with_a(objs[6])
                    .with_cause(Cause::Resolve as u8),
                K::DeclareBlocker | K::RemoveFromCombat | K::ReselectAttack => {
                    pre(g, attack, &[]);
                    if k == K::RemoveFromCombat {
                        Event::new(k, 1).with_a(objs[0])
                    } else if k == K::ReselectAttack {
                        Event::new(k, 1).with_a(objs[0]).with_b(2) // CR 508.7a
                    } else {
                        Event::new(k, 1).with_a(objs[7]).with_b(objs[0])
                    }
                }
                // A control record on the enchanted creature, and on the
                // control Aura itself (613.1b), then a pump.
                K::CeAdd => {
                    let (src, routine) = [(objs[2], 101), (objs[0], 101), (objs[0], 100)][i % 3];
                    return Some((Event::new(K::CeAdd, 1).with_c(0), record(src, routine, w)));
                }
                K::CeEnd => {
                    let n = record(objs[2], 101, w);
                    pre(g, Event::new(K::CeAdd, 1).with_c(0), &w[..n]);
                    Event::new(K::CeEnd, 1).with_c(0)
                }
                K::ShieldUse => {
                    g.shields_free[0] &= !1;
                    g.shields[0].remaining = 5;
                    Event::new(K::ShieldUse, 1).with_b(2).with_c(0)
                }
                // A shield in use (its row taken from the free mask), ended
                // at cleanup or when its recipient leaves (CR 514.2).
                K::ShieldEnd => {
                    g.shields_free[0] &= !1;
                    g.shields[0].remaining = 5;
                    Event::new(K::ShieldEnd, 1).with_c(0)
                }
                // 704.5b: a flag the check read, cleared in its batch.
                K::SbaChecked => {
                    g.seats[0].flags |= zone::DREW_EMPTY;
                    Event::new(K::SbaChecked, 1).with_a(1)
                }
                K::LinkClear => {
                    let owner = g.obj(17).unwrap().to_u32();
                    pre(g, Event::new(K::LinkSet, 1).with_a(owner).with_b(5), &[]);
                    Event::new(K::LinkClear, 1).with_c(0)
                }
                K::DelayedEnd => {
                    let n = payload(K::DelayedAdd, w);
                    pre(g, Event::new(K::DelayedAdd, 1), &w[..n]);
                    Event::new(K::DelayedEnd, 1).with_c(0)
                }
                K::TriggerPut => {
                    let n = payload(K::TriggerPend, w);
                    pre(g, Event::new(K::TriggerPend, 1).with_cause(1), &w[..n]);
                    Event::new(K::TriggerPut, 1).with_c(0)
                }
                K::PendingLki => {
                    let n = payload(K::TriggerPend, w);
                    pre(g, Event::new(K::TriggerPend, 1), &w[..n]);
                    Event::new(K::PendingLki, 1).with_c(0)
                }
                K::SetLki => Event::new(K::SetLki, 1).with_a(0).with_b(0).with_c(1),
                K::TargetLki => Event::new(K::TargetLki, 1)
                    .with_a(0)
                    .with_b(objs[5])
                    .with_c(0),
                K::GroupLki => {
                    let _ = payload(K::TriggerPend, w);
                    let (lo, hi) = (objs[0] as u16, (objs[0] >> 16) as u16);
                    w[TRIG_RECORD_WORDS..TRIG_RECORD_WORDS + 3].copy_from_slice(&[1, lo, hi]);
                    pre(
                        g,
                        Event::new(K::TriggerPend, 1).with_cause(8),
                        &w[..TRIG_RECORD_WORDS + 3],
                    );
                    w[..TRIG_LKI_WORDS].fill(7);
                    (w[0], w[1]) = (lo, hi);
                    return Some((Event::new(K::GroupLki, 1).with_c(0), TRIG_LKI_WORDS));
                }
                K::SourceLki => {
                    (w[0], w[1]) = (objs[0] as u16, (objs[0] >> 16) as u16);
                    return Some((Event::new(K::SourceLki, 1).with_b(objs[6]), TRIG_LKI_WORDS));
                }
                K::DropTurn => {
                    pre(g, Event::new(K::AddTurn, 1).with_seat(1), &[]);
                    Event::new(K::DropTurn, 1).with_seat(1)
                }
                K::LibraryRandomBottom => {
                    pre(
                        g,
                        Event::new(K::Reveal, 1).with_a(objs[3]).with_b(0b1111),
                        &[],
                    );
                    g.slots[0].status |= zone::status::REVEALED;
                    Event::new(K::LibraryRandomBottom, 1).with_seat(0).with_c(0)
                }
                // The Equipment that is not its host's chain head moves to
                // the other creature; the Aura to the host.
                K::Attach => Event::new(K::Attach, 1)
                    .with_a([objs[1], objs[2]][i % 2])
                    .with_b([objs[7], objs[0]][i % 2]),
                // Each of these kinds is a no-op on the plain board: the setup
                // gives it bytes to change (the vacuous guard checks it).
                K::TurnFaceUp => {
                    let a = [objs[7], objs[0]][i % 2];
                    pre(g, Event::new(K::TurnFaceDown, 1).with_a(a), &[]);
                    Event::new(k, 1).with_a(a)
                }
                K::Untap => {
                    pre(g, Event::new(K::Tap, 1).with_a(objs[7]), &[]);
                    Event::new(k, 1).with_a(objs[7])
                }
                K::ClearDamage => {
                    let hit = Event::new(K::MarkDamage, 1).with_a(objs[7]).with_c(2);
                    pre(g, hit.with_flags(1), &[]);
                    Event::new(k, 1).with_a(objs[7]).with_b([0, 1, 5][i])
                }
                // Inline cell, partly then wholly removed; a spill cell.
                K::RemoveCounters => {
                    let id = [0x10, 0x10, 0x80][i] as u32;
                    let add = Event::new(K::AddCounters, 1).with_a(objs[7]);
                    pre(g, add.with_c(id | 3 << 8), &[]);
                    Event::new(k, 1)
                        .with_a(objs[7])
                        .with_c(id | [1, 3, 3][i] << 8)
                }
                K::Undesignate => {
                    let c = [0, 1, designation::SPEED as u32 | 2 << 8][i];
                    pre(g, Event::new(K::Designate, 1).with_seat(1).with_c(c), &[]);
                    Event::new(k, 1).with_seat(1).with_c(c)
                }
                K::EmptyPool => {
                    let key = mana::key(0, 1, mana::GENERIC);
                    let add = Event::new(K::AddMana, 1)
                        .with_seat(1)
                        .with_c(mana::word(key, 2));
                    pre(g, add, &[]);
                    Event::new(k, 1).with_seat(1)
                }
                K::Restart => {
                    if g.header.seat_fields[7] & GAME_OVER == 0 {
                        pre(g, Event::new(K::GameOver, 1).with_b(1), &[]);
                    }
                    Event::new(k, 1)
                }
                // A commander permanent (CR 903.10a) dealt combat damage.
                K::DamageDealt => {
                    let mark = Event::new(K::Designate, 1)
                        .with_a(objs[7])
                        .with_seat(SEAT_NONE)
                        .with_c(designation::COMMANDER as u32 | 1 << 8);
                    pre(g, mark, &[]);
                    Event::new(k, 1)
                        .with_a(objs[7])
                        .with_b([0, 2, 3][i])
                        .with_c([7, 21, 300][i])
                        .with_flags(DEALT_COMBAT)
                }
                // Create into a free slot; Cease of a host and of a creature.
                K::ZoneMove => {
                    let to = |z: u8| pack_dest(z, Pos::Bottom);
                    match i {
                        0 => Event::zone_move(
                            1,
                            (7 * N + 10) as u32,
                            to(zone::battlefield(N)),
                            Cause::Create,
                        )
                        .with_b(2 | 1 << 24),
                        _ => Event::zone_move(
                            1,
                            [objs[0], objs[7]][i - 1],
                            to(zone::NONE),
                            Cause::Cease,
                        ),
                    }
                }
                _ => return None,
            };
            Some((ev, 0))
        }
    };
}
