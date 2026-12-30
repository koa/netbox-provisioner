//! Scope: How the head of a page (`components::frame::page_head`) and the page below it tell each
//! other of a change, as both read on their own; not what changes (the target chosen for a
//! device is `target`).
use std::cell::{Cell, RefCell};
use yew::Callback;

/// A change one side makes and the other follows.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// another target for the device (its NetBox id, `target::choose`)
    Target(u32),
    /// „Neu lesen“ of the page „Zustand“
    ReloadCondition,
    /// „Neu lesen“ of the page „VPNs“
    ReloadVpn,
    /// a tool of the network map's head (`components::network_map::tools`)
    Map(MapTool),
}

/// What the head of a network map asks of the map below it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MapTool {
    ExportSvg,
    ExportPng,
    /// the browser's own arrangement taken back
    Reset,
    /// the arrangement as shown written to NetBox
    Publish,
    /// the arrangement published in NetBox removed
    ClearPublished,
    /// the last write of the arrangement in NetBox taken back
    UndoPublished,
}

thread_local! {
    static WATCHERS: RefCell<Vec<(u64, Callback<Change>)>> = const { RefCell::new(Vec::new()) };
    static NEXT: Cell<u64> = const { Cell::new(0) };
}

/// Tells every watcher of `change`.
pub fn tell(change: Change) {
    let watchers = WATCHERS.with_borrow(|watchers| {
        watchers
            .iter()
            .map(|(_, watcher)| watcher.clone())
            .collect::<Vec<_>>()
    });
    for watcher in watchers {
        watcher.emit(change.clone());
    }
}

/// A watcher hearing each change while it is kept: dropped with its component, it hears none.
pub struct Watching(u64);

/// `watcher` hears each change while the [`Watching`] given back is kept.
pub fn watch(watcher: Callback<Change>) -> Watching {
    let id = NEXT.replace(NEXT.get() + 1);
    WATCHERS.with_borrow_mut(|watchers| watchers.push((id, watcher)));
    Watching(id)
}

impl Drop for Watching {
    fn drop(&mut self) {
        WATCHERS.with_borrow_mut(|watchers| watchers.retain(|(watcher, _)| *watcher != self.0));
    }
}
