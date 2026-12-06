//! `gx-scenario::run::engine::program::either`: a filter of two arms
//! (`FilterWords::alt`, CR 602.5b, 109.5), as one compiled filter of two clauses
//! whose atoms ride the clause they came from.

use gx_prog::filter::Filter;

/// `first` with `second` as its second clause (an OR of the two); either one
/// that matches everything makes the union match everything.
pub(super) fn union(first: Filter, second: Filter) -> Result<Filter, String> {
    if first.n == 0 || second.n == 0 {
        return Ok(Filter::ANY);
    }
    if first.n != 1 || second.n != 1 {
        return Err("a union holds single-clause filters".into());
    }
    let mut f = first;
    f.n = 2;
    f.clauses[1] = second.clauses[0];
    for a in second.atoms.iter().take(usize::from(second.atoms_n)) {
        let slot = f
            .atoms
            .get_mut(usize::from(f.atoms_n))
            .ok_or("a union holds at most four atoms")?;
        *slot = *a;
        slot.clauses = 2;
        f.atoms_n += 1;
    }
    Ok(f.with_reads())
}
