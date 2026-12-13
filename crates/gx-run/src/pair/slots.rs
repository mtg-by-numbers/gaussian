//! The games a `pair --batch` plays at once, across its jobs (issue #5025).
//!
//! A batch has `--jobs N` game slots for the whole process. A worker takes a
//! slot before it claims a seed ([`take`]) and gives it back when the seed's
//! games are played, so the last seeds of one job and the first of the next
//! share the cores. A line's own `--jobs` stays a cap on its own workers.
//!
//! A job of the batch starts when an earlier one has claimed its last seed
//! ([`Admit`]): a few jobs are open at a time, whatever the length of the
//! batch. A run outside a batch has no slots and no
//! admission: [`take`] and [`Admit::here`] do nothing.

use std::cell::RefCell;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};

/// The free slots of the process.
struct Slots {
    free: Mutex<usize>,
    freed: Condvar,
}

static SLOTS: Mutex<Option<Arc<Slots>>> = Mutex::new(None);

/// From now on `n` games at most play at once in this process (`None`: no
/// limit, the state outside a batch).
pub(super) fn limit(n: Option<usize>) {
    *SLOTS.lock().unwrap_or_else(|e| e.into_inner()) = n.map(|n| {
        Arc::new(Slots {
            free: Mutex::new(n.max(1)),
            freed: Condvar::new(),
        })
    });
}

/// A slot held; given back on drop.
pub(super) struct Slot(Option<Arc<Slots>>);

/// Waits for a free slot (none without a batch).
pub(super) fn take() -> Slot {
    let Some(s) = SLOTS.lock().unwrap_or_else(|e| e.into_inner()).clone() else {
        return Slot(None);
    };
    let mut free = s.free.lock().unwrap_or_else(|e| e.into_inner());
    while *free == 0 {
        free = s.freed.wait(free).unwrap_or_else(|e| e.into_inner());
    }
    *free -= 1;
    drop(free);
    Slot(Some(s))
}

impl Drop for Slot {
    fn drop(&mut self) {
        if let Some(s) = &self.0 {
            *s.free.lock().unwrap_or_else(|e| e.into_inner()) += 1;
            s.freed.notify_one();
        }
    }
}

/// The signal that lets the next job of the batch start: given once, when the
/// job has claimed its last seed, or when it ends, whichever comes first.
#[derive(Clone)]
pub(super) struct Admit(Arc<Mutex<Option<Sender<()>>>>);

thread_local! {
    static HERE: RefCell<Option<Admit>> = const { RefCell::new(None) };
}

/// A job's signal and the wait for it, which the next job holds.
pub(super) fn pair() -> (Admit, Receiver<()>) {
    let (tx, rx) = channel();
    (Admit(Arc::new(Mutex::new(Some(tx)))), rx)
}

impl Admit {
    /// Lets the next job in (once).
    pub(super) fn give(&self) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).take();
    }

    /// This thread's job is the one `self` signals; it ends the job when the
    /// guard drops.
    pub(super) fn enter(self) -> impl Drop {
        struct End(Admit);
        impl Drop for End {
            fn drop(&mut self) {
                self.0.give();
                HERE.with(|h| h.borrow_mut().take());
            }
        }
        HERE.with(|h| *h.borrow_mut() = Some(self.clone()));
        End(self)
    }

    /// The signal of the job this thread runs, if it is in a batch.
    pub(super) fn here() -> Option<Admit> {
        HERE.with(|h| h.borrow().clone())
    }
}

/// A slot for one seed of the serial path; the next job is let in when
/// `last`.
pub(super) fn seed(last: bool) -> Slot {
    let slot = take();
    if let Some(a) = last.then(Admit::here).flatten() {
        a.give();
    }
    slot
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_signal_is_given_once_and_its_drop_gives_it() {
        let (a, rx) = pair();
        assert!(rx.try_recv().is_err());
        {
            let _job = a.clone().enter();
            assert!(Admit::here().is_some());
        }
        assert!(Admit::here().is_none());
        assert!(
            rx.recv().is_err(),
            "the sender is gone: the next job starts"
        );
        a.give();
    }
}
