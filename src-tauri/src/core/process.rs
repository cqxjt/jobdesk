//! Only built-in, versioned entry points can be launched. The caller supplies
//! a typed codec, never an executable, argument list, environment or path.
use super::resources::{reserve, Lane};
use crate::{contracts::source_v1, domain::Res};
use std::{
    os::windows::process::CommandExt,
    process::{ChildStdin, ChildStdout, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

pub(crate) enum Worker {
    Search(Duration),
    #[cfg(not(test))]
    Analysis,
    #[cfg(not(test))]
    Document,
    #[cfg(not(test))]
    Browser,
}

impl Worker {
    pub(crate) fn run<T: Send>(
        self,
        check: impl Fn() -> Res<()>,
        exchange: impl FnOnce(ChildStdin, ChildStdout) -> Res<T> + Send,
    ) -> Res<T> {
        let (lane, flag, timeout, label) = match self {
            Self::Search(t) => (Lane::Search, source_v1::FLAG, t, "采集"),
            #[cfg(not(test))]
            Self::Analysis => (
                Lane::Analysis,
                "--analysis-v1",
                Duration::from_secs(5),
                "本地分析",
            ),
            #[cfg(not(test))]
            Self::Document => (
                Lane::Document,
                crate::modules::materials::WORKER_FLAG,
                Duration::from_secs(15),
                "文档处理",
            ),
            #[cfg(not(test))]
            Self::Browser => (
                Lane::Browser,
                "--browser-observation-v1",
                Duration::from_secs(5),
                "只读回执校验",
            ),
        };
        let check = || {
            crate::task::check_request()?;
            check()
        };
        let _slot = reserve(lane, check)?;
        check()?;
        let start = Instant::now();
        let failed = || format!("{label}进程中断，未采用本次结果");
        let mut cmd = Command::new(std::env::current_exe().map_err(|_| failed())?);
        cmd.arg(flag)
            .creation_flags(0x08000000)
            .current_dir(std::env::temp_dir())
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        for name in ["SystemRoot", "WINDIR", "SystemDrive", "TEMP", "TMP"] {
            if let Some(value) = std::env::var_os(name) {
                cmd.env(name, value);
            }
        }
        let mut child = cmd.spawn().map_err(|_| failed())?;
        // Scope borrows large attachments without cloning. On a stalled pipe
        // we kill and reap the worker before joining its I/O thread.
        thread::scope(|scope| {
            let result = (|| {
                let input = child.stdin.take().ok_or_else(failed)?;
                let output = child.stdout.take().ok_or_else(failed)?;
                let io = thread::Builder::new()
                    .name("jobdesk-stdio".into())
                    .spawn_scoped(scope, move || exchange(input, output))
                    .map_err(|_| failed())?;
                loop {
                    check()?;
                    if start.elapsed() >= timeout {
                        return Err(format!("{label}超时，未采用本次结果"));
                    }
                    if let Some(status) = child.try_wait().map_err(|_| failed())? {
                        if !status.success() {
                            return Err(failed());
                        }
                        let value = io.join().map_err(|_| failed())??;
                        check()?;
                        return Ok(value);
                    }
                    thread::sleep(Duration::from_millis(8));
                }
            })();
            if result.is_err() {
                let _ = child.kill();
                let _ = child.wait();
            }
            result
        })
    }
}
