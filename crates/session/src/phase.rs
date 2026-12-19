//! Bounded, per-thread evidence for paired loopback tests.
use std::cell::{Cell, RefCell};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Phase {
    Start,
    Selection,
    Discovery,
    DiscoveryComplete,
    Tcp,
    TcpComplete,
    Authentication,
    AuthenticationComplete,
    Opening,
    Exchange,
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OpeningKind {
    TestRequest,
    ReportSync,
    Recovery,
    Other,
}

thread_local! {
    static OPENING: Cell<Option<OpeningKind>> = const { Cell::new(None) };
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

// Keep opening observations categorical; never retain protocol bytes.
pub(crate) fn opening(tag: &[u8; 4]) {
    OPENING.set(Some(match tag {
        b"TS01" => OpeningKind::TestRequest,
        b"DGN1" => OpeningKind::ReportSync,
        b"DGN2" => OpeningKind::Recovery,
        _ => OpeningKind::Other,
    }));
}

pub(crate) fn take_opening() -> Option<OpeningKind> {
    OPENING.take()
}
