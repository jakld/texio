//! Finding, starting and stopping `texpresso-xetex`.

use std::io::{self, PipeReader, Read};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use crate::protocol::{Channel, Query};

/// File name of the engine.
pub const ENGINE: &str = "texpresso-xetex";
/// Environment variable with the path of the engine, for development.
pub const ENGINE_VAR: &str = "TEXIO_RT_ENGINE";

/// Looks for a program in `PATH`.
pub(crate) fn in_path(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|dir| dir.join(name))
        .find(|p| p.is_file())
}

/// The engine to use: `TEXIO_RT_ENGINE`, next to the running program, in `PATH`, or where
/// `scripts/build-engine.sh` puts it if the program runs from the build folder.
pub fn find_engine() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os(ENGINE_VAR).filter(|p| !p.is_empty()) {
        // No silent fallback if it is set to something wrong.
        return Some(PathBuf::from(p)).filter(|p| p.is_file());
    }
    let exe = std::env::current_exe().ok();
    let dir = exe.as_deref().and_then(Path::parent);
    dir.map(|d| d.join(ENGINE))
        .filter(|p| p.is_file())
        .or_else(|| in_path(ENGINE))
        .or_else(|| dir.map(|d| d.join("../engine").join(ENGINE)))
        .filter(|p| p.is_file())
}

/// What the engine prints: diagnostics that are also in the TeX log, and why it did not
/// start. Only the end is kept, as an endless loop in a document prints without end.
#[derive(Debug)]
pub struct Messages(Receiver<Vec<u8>>);

impl Messages {
    const KEEP: usize = 16 << 10;

    fn follow(mut pipe: PipeReader) -> io::Result<Self> {
        let (sender, receiver) = mpsc::channel();
        std::thread::Builder::new()
            .name("realtime-messages".into())
            .spawn(move || {
                let mut tail = Vec::new();
                let mut buf = [0; 4096];
                while let Ok(n @ 1..) = pipe.read(&mut buf) {
                    tail.extend_from_slice(&buf[..n]);
                    if tail.len() > 2 * Self::KEEP {
                        tail.drain(..tail.len() - Self::KEEP);
                    }
                }
                let _ = sender.send(tail);
            })?;
        Ok(Messages(receiver))
    }

    /// The last lines, once the engine has ended.
    pub fn last_lines(&self, n: usize) -> String {
        let tail = self.0.recv_timeout(Duration::from_secs(1));
        let tail = String::from_utf8_lossy(&tail.unwrap_or_default()).into_owned();
        let lines: Vec<&str> = tail.lines().filter(|l| !l.trim().is_empty()).collect();
        lines[lines.len().saturating_sub(n)..].join("\n")
    }
}

/// An engine process, either started by us or forked from one that was. Dropping it kills
/// it.
#[derive(Debug)]
pub struct Process {
    pub channel: Channel,
    /// A query that has been received but not answered.
    pub pending: Option<Query>,
    /// Nothing has been heard from it since it was started or woken up.
    pub silent: bool,
    pid: i32,
    /// Only for the first process: forks are children of the engine.
    child: Option<Child>,
    running: bool,
}

impl Process {
    /// Starts an engine on `main`, relative to `dir`.
    pub fn start(engine: &Path, dir: &Path, main: &str) -> io::Result<(Self, Messages)> {
        let (ours, theirs) = UnixStream::pair()?;
        let fd = theirs.as_raw_fd();
        let (messages, log) = io::pipe()?;
        let mut command = Command::new(engine);
        command
            .args(["-texlive", "-texpresso", main])
            .current_dir(dir)
            .env("TEXPRESSO_FD", fd.to_string())
            .stdin(Stdio::null())
            .stdout(log.try_clone()?)
            .stderr(log);
        // Otherwise the system frameworks abort in forked processes.
        #[cfg(target_os = "macos")]
        command.env("OBJC_DISABLE_INITIALIZE_FORK_SAFETY", "YES");
        // SAFETY: only makes an async-signal-safe system call. `theirs` is open in the child,
        // which is a copy of this process.
        unsafe {
            command.pre_exec(move || {
                let fd = rustix::fd::BorrowedFd::borrow_raw(fd);
                rustix::io::fcntl_setfd(fd, rustix::io::FdFlags::empty())?;
                Ok(())
            });
        }
        let child = command.spawn()?;
        // Also closes our copies of the pipe.
        drop(command);
        drop(theirs);
        let messages = Messages::follow(messages)?;
        let channel = Channel::connect(ours).map_err(io::Error::other)?;
        let process = Process {
            channel,
            pending: None,
            silent: true,
            pid: child.id() as i32,
            child: Some(child),
            running: true,
        };
        Ok((process, messages))
    }

    /// A process that the engine has forked.
    pub fn forked(pid: i32, channel: Channel) -> Self {
        Process {
            channel,
            pending: None,
            silent: true,
            pid,
            child: None,
            running: true,
        }
    }

    pub fn is_running(&self) -> bool {
        self.running
    }

    /// Stops the process; its connection is closed as if it had crashed.
    pub fn kill(&mut self) {
        if let Some(child) = &mut self.child {
            let _ = child.kill();
        } else if let Some(pid) = rustix::process::Pid::from_raw(self.pid) {
            // Its parent, an older snapshot, collects it and wakes up.
            let _ = rustix::process::kill_process(pid, rustix::process::Signal::KILL);
        }
    }

    /// The process has closed its connection, so it has ended by itself.
    pub fn ended(&mut self) {
        self.running = false;
        if let Some(child) = &mut self.child {
            let _ = child.wait();
        }
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        if self.running {
            self.kill();
            self.ended();
        }
    }
}
