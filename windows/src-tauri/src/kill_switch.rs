//! Process-wide, synchronous cancellation registry.
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

type Cancel = Box<dyn FnOnce() + Send + 'static>;
struct Entry { kind: String, cancel: Cancel }
#[derive(Default)]
struct State { entries: HashMap<u64, Entry>, next: u64, engaged_at_ms: Option<u128> }
static STATE: OnceLock<Mutex<State>> = OnceLock::new();
fn state() -> &'static Mutex<State> { STATE.get_or_init(|| Mutex::new(State::default())) }

pub struct Guard(Option<u64>);
impl Drop for Guard { fn drop(&mut self) { if let Some(id) = self.0.take() { state().lock().unwrap().entries.remove(&id); } } }

pub fn register(kind: impl Into<String>, cancel: Cancel) -> Guard {
    let mut s = state().lock().unwrap();
    s.next = s.next.wrapping_add(1);
    let id = s.next;
    s.entries.insert(id, Entry { kind: kind.into(), cancel });
    Guard(Some(id))
}

/// Take the callbacks under lock and invoke them after releasing it. Callbacks
/// are required to be non-blocking; this function never waits on async work.
/// Stops everything in flight right now. It is not sticky: work started afterwards runs normally.
pub fn engage() -> usize {
    let callbacks = {
        let mut s = state().lock().unwrap();
        s.engaged_at_ms = Some(SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis());
        std::mem::take(&mut s.entries)
    };
    let count = callbacks.len();
    for (_, Entry { kind, cancel }) in callbacks { let _ = kind; cancel(); }
    count
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    static TEST_LOCK: Mutex<()> = Mutex::new(());
    fn fresh() -> std::sync::MutexGuard<'static, ()> {
        let guard = TEST_LOCK.lock().unwrap();
        *state().lock().unwrap() = State::default();
        guard
    }
    #[test] fn engage_stops_all() {
        let _serial = fresh();
        let n = Arc::new(AtomicUsize::new(0));
        let _guards: Vec<_> = (0..3).map(|_| { let n=n.clone(); register("test", Box::new(move || { n.fetch_add(1, Ordering::SeqCst); })) }).collect();
        assert_eq!(engage(), 3); assert_eq!(n.load(Ordering::SeqCst), 3);
    }
    #[test] fn dropped_guard_is_not_called() { let _serial=fresh(); let n=Arc::new(AtomicUsize::new(0)); let x=n.clone(); let g=register("test", Box::new(move || { x.fetch_add(1, Ordering::SeqCst); })); drop(g); assert_eq!(engage(), 0); assert_eq!(n.load(Ordering::SeqCst), 0); }
    #[test] fn fast_with_hundred_registrations() { let _serial=fresh(); let _guards: Vec<_>=(0..100).map(|_|register("test",Box::new(||{}))).collect(); let start=std::time::Instant::now(); let _=engage(); assert!(start.elapsed()<std::time::Duration::from_millis(100)); }
    #[test] fn reengage_is_idempotent() { let _serial=fresh(); let _g=register("test",Box::new(||{})); assert_eq!(engage(),1); assert_eq!(engage(),0); }
    #[test] fn work_started_after_engage_runs() { let _serial=fresh(); assert_eq!(engage(),0); let n=Arc::new(AtomicUsize::new(0)); let x=n.clone(); let _g=register("test",Box::new(move||{x.fetch_add(1,Ordering::SeqCst);})); assert_eq!(n.load(Ordering::SeqCst),0); assert_eq!(engage(),1); }
    use std::sync::Arc;
}
