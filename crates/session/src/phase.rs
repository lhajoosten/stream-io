//! Bounded, per-thread evidence for paired loopback tests.
use std::cell::{Cell, RefCell};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Phase {
    Start,
    Selection,
    Discovery,
    Tcp,
    Authentication,
    Opening,
    Exchange,
    Close,
}

thread_local! {
    static CURRENT: Cell<Phase> = const { Cell::new(Phase::Start) };
    static OBSERVER: RefCell<Option<Box<dyn Fn(Phase)>>> = const { RefCell::new(None) };
}

pub(crate) fn set(phase: Phase) {
    CURRENT.set(phase);
    OBSERVER.with_borrow(|observer| {
        if let Some(observer) = observer {
            observer(phase);
        }
    });
}

pub(crate) fn current() -> Phase {
    CURRENT.get()
}

// A fixture can synchronize at a real phase boundary without changing I/O.
pub(crate) fn observe(observer: impl Fn(Phase) + 'static) {
    OBSERVER.set(Some(Box::new(observer)));
}

pub(crate) fn clear_observer() {
    OBSERVER.set(None);
}
