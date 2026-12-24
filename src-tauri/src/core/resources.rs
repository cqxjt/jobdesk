//! Desktop-level admission control. The single workspace lock is never
//! acquired by the scheduler. A waiting task holds no scarce worker slot.
use crate::domain::Res;
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    sync::{Condvar, LazyLock, Mutex},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub(crate) enum Lane {
    Search,
    Model,
    Analysis,
    Document,
    Browser,
}
use Lane::*;
const LANES: [(Lane, &str, usize); 5] = [
    (Search, "search", 2),
    (Model, "model", 1),
    (Analysis, "analysis", 1),
    (Document, "document", 1),
    (Browser, "browser", 1),
];
const GLOBAL: usize = 3;
const WAITING: usize = 16;
const TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Default)]
struct State {
    running: [usize; LANES.len()],
    completed: [u64; LANES.len()],
    queue: VecDeque<(u64, Lane)>,
    next: u64,
}
impl State {
    // FIFO among *eligible* lanes. A full document lane cannot block search.
    fn eligible(&self) -> Option<u64> {
        if self.running.iter().sum::<usize>() >= GLOBAL {
            return None;
        }
        self.queue
            .iter()
            .find(|(_, lane)| self.running[*lane as usize] < LANES[*lane as usize].2)
            .map(|(id, _)| *id)
    }
}
#[derive(Default)]
struct Pool {
    state: Mutex<State>,
    changed: Condvar,
}
static POOL: LazyLock<Pool> = LazyLock::new(Pool::default);

pub(crate) struct Permit<'a> {
    pool: &'a Pool,
    lane: Lane,
}
impl Drop for Permit<'_> {
    fn drop(&mut self) {
        let mut state = self.pool.state.lock().unwrap_or_else(|e| e.into_inner());
        state.running[self.lane as usize] -= 1;
        state.completed[self.lane as usize] += 1;
        self.pool.changed.notify_all();
    }
}
impl Pool {
    fn acquire(&self, lane: Lane, check: impl Fn() -> Res<()>) -> Res<Permit<'_>> {
        let start = Instant::now();
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if state.queue.len() >= WAITING {
            return Err("工作进程排队已满，请稍后重试".into());
        }
        state.next += 1;
        let id = state.next;
        state.queue.push_back((id, lane));
        loop {
            drop(state);
            let admitted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(&check))
                .unwrap_or_else(|_| Err("任务检查中断，已退出队列".into()))
                .and_then(|_| {
                    if start.elapsed() >= TIMEOUT {
                        Err("工作进程排队超时，未执行".into())
                    } else {
                        Ok(())
                    }
                });
            state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if admitted.is_err() || state.eligible() == Some(id) {
                state.queue.retain(|(n, _)| *n != id);
                self.changed.notify_all();
                admitted?;
                state.running[lane as usize] += 1;
                return Ok(Permit { pool: self, lane });
            }
            state = self
                .changed
                .wait_timeout(state, Duration::from_millis(75))
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }
}

pub(crate) fn reserve(lane: Lane, check: impl Fn() -> Res<()>) -> Res<Permit<'static>> {
    POOL.acquire(lane, check)
}
pub(crate) fn status() -> Value {
    let state = POOL.state.lock().unwrap_or_else(|e| e.into_inner());
    let lanes = LANES.map(|(lane, key, limit)| {
        json!({
            "id":key,"limit":limit,"running":state.running[lane as usize],
            "waiting":state.queue.iter().filter(|(_,l)|*l==lane).count(),
            "finished":state.completed[lane as usize],
        })
    });
    json!({"limit":GLOBAL,"capacity":WAITING,"lanes":lanes})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_full_lane_does_not_block_other_workers_or_lose_fifo() {
        let mut q = State::default();
        q.running[Document as usize] = 1;
        q.queue.extend([(1, Document), (2, Search), (3, Search)]);
        assert_eq!(q.eligible(), Some(2));
        q.running[Search as usize] = 2;
        assert_eq!(q.eligible(), None);
        q.running[Document as usize] = 0;
        assert_eq!(q.eligible(), Some(1));
    }
    #[test]
    fn cancellation_and_panic_release_resources() {
        let pool = Pool::default();
        let permit = pool.acquire(Model, || Ok(())).unwrap();
        assert!(pool.acquire(Model, || Err("cancel".into())).is_err());
        assert!(pool
            .acquire(Analysis, || panic!("synthetic queue panic"))
            .is_err());
        assert!(pool.state.lock().unwrap().queue.is_empty());
        drop(permit);
        let _ = std::panic::catch_unwind(|| {
            let _permit = pool.acquire(Model, || Ok(())).unwrap();
            panic!("synthetic failure");
        });
        assert_eq!(pool.state.lock().unwrap().running, [0; 5]);
        assert_eq!(pool.state.lock().unwrap().completed[Model as usize], 2);
    }
}
