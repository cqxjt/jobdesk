//! One cancellable, non-submitting network operation per workspace.
//! Only the service may commit a result, while holding the same lock as cancellation.
use crate::domain::{uid, Res};
use serde_json::{json, Value};
use std::{
    future::Future,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const STOP: &str = "任务已停止，未采用本次结果";
const TIMEOUT: &str = "等待超时，未采用本次结果。请检查网络或模型服务后重试。";
pub const SLICE: Duration = Duration::from_millis(100);

// Each request has a dedicated short-lived OS thread. Nested codecs invoked
// on that thread inherit cancellation without putting the signal on the wire.
thread_local! {
    static REQUEST: std::cell::OnceCell<Arc<Signal>> = const {std::cell::OnceCell::new()};
}
pub(crate) fn bind_request(signal: Arc<Signal>) {
    REQUEST.with(|slot| {
        slot.get_or_init(|| signal);
    });
}
pub(crate) fn check_request() -> Res<()> {
    REQUEST.with(|slot| slot.get().map_or(Ok(()), |signal| signal.check()))
}
struct Progress {
    at: Instant,
    stage: &'static str,
    stopped: Option<&'static str>,
}
pub struct Signal {
    start: Instant,
    limit: Duration,
    idle: Duration,
    progress: Mutex<Progress>,
}
impl Signal {
    pub fn new(kind: &str) -> Self {
        let (seconds, idle, stage) = match kind {
            "test" => (15, 15, "正在测试连接"),
            "feeds" => (32, 32, "正在读取公开岗位源"),
            "search" | "research" => (180, 60, "正在连接模型"),
            _ => (90, 60, "正在连接模型"),
        };
        let start = Instant::now();
        Self {
            start,
            limit: Duration::from_secs(seconds),
            idle: Duration::from_secs(idle),
            progress: Mutex::new(Progress {
                at: start,
                stage,
                stopped: None,
            }),
        }
    }
    fn progress(&self) -> std::sync::MutexGuard<'_, Progress> {
        let mut p = self.progress.lock().unwrap_or_else(|e| e.into_inner());
        if p.stopped.is_none()
            && (self.start.elapsed() >= self.limit || p.at.elapsed() >= self.idle)
        {
            p.stopped = Some(TIMEOUT);
        }
        p
    }
    pub fn check(&self) -> Res<()> {
        match self.progress().stopped {
            Some(e) => Err(e.into()),
            None => Ok(()),
        }
    }
    pub fn step(&self, stage: &'static str) -> Res<()> {
        let mut p = self.progress();
        if let Some(e) = p.stopped {
            return Err(e.into());
        }
        p.at = Instant::now();
        p.stage = stage;
        Ok(())
    }
    pub(crate) fn stop(&self) {
        self.progress().stopped.get_or_insert(STOP);
    }
    // Dropping the future closes the local connection even when the peer never responds.
    // DNS lookups can outlive the runtime but cannot continue the request.
    pub fn network<T>(&self, work: impl Future<Output = Res<T>>) -> Res<T> {
        self.check()?;
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| "无法启动网络任务")?;
        let result = rt.block_on(async {
            let mut future = std::pin::pin!(work);
            loop {
                self.check()?;
                if let Ok(output) = tokio::time::timeout(SLICE, future.as_mut()).await {
                    self.check()?;
                    break output;
                }
            }
        });
        rt.shutdown_background();
        result
    }
}

pub struct Task {
    pub id: String,
    kind: String,
    pub signal: Arc<Signal>,
    outcome: Option<Res<Value>>,
}
impl Drop for Task {
    fn drop(&mut self) {
        self.signal.stop()
    }
}
impl Task {
    pub fn new(kind: &str) -> Self {
        Self {
            id: uid(),
            kind: kind.into(),
            signal: Arc::new(Signal::new(kind)),
            outcome: None,
        }
    }
    pub fn active(&self) -> bool {
        self.outcome.is_none() && self.signal.check().is_ok()
    }
    pub fn finish(&mut self, outcome: Res<Value>) {
        self.outcome = Some(outcome)
    }
    pub fn cancel(&self) {
        if self.outcome.is_none() {
            self.signal.stop()
        }
    }
    pub fn info(&self) -> Value {
        let p = self.signal.progress();
        let (state, message, result) = match &self.outcome {
            Some(Ok(result)) => ("done", "", Some(result)),
            Some(Err(error)) => ("failed", error.as_str(), None),
            None => match p.stopped {
                Some(STOP) => ("cancelled", STOP, None),
                Some(e) => ("timeout", e, None),
                None => ("running", "", None),
            },
        };
        json!({"id":self.id,"kind":self.kind,"state":state,"stage":p.stage,
            "elapsed":self.signal.start.elapsed().as_secs(),"limit":self.signal.limit.as_secs(),
            "idle":self.signal.idle.as_secs(),"message":message,"result":result})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn silent_provider_times_out_and_late_progress_cannot_restart_it() {
        let mut task = Task::new("search");
        Arc::get_mut(&mut task.signal).unwrap().idle = Duration::from_millis(35);
        let start = Instant::now();
        assert!(task.signal.network::<()>(std::future::pending()).is_err());
        assert!(start.elapsed() < Duration::from_secs(2));
        assert_eq!(task.info()["state"], "timeout");
        assert!(task.signal.step("late answer").is_err());
        task.cancel();
        assert_eq!(task.info()["state"], "timeout");
    }
    #[test]
    fn events_never_extend_total_deadline() {
        let mut task = Task::new("search");
        Arc::get_mut(&mut task.signal).unwrap().start = Instant::now() - Duration::from_secs(181);
        assert!(task.signal.step("ignored").is_err());
        assert!(!task.active());
    }
}
