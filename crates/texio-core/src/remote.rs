//! Whether the remote of a project has commits that are missing here. Only asks and compares:
//! nothing is fetched, so the repository stays as it is.

use std::ffi::OsString;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::git::{command, git, line};

/// No answer by then is no answer.
const PATIENCE: Duration = Duration::from_secs(20);

/// A branch of a remote that is ahead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ahead {
    /// For display, e.g. “origin/main”.
    pub name: String,
    commit: String,
    /// The local branch that follows it.
    branch: String,
}

/// What a pull would take: the branch that the current one follows, else the one of the same
/// name at “origin”.
struct Upstream {
    branch: String,
    remote: String,
    /// `refs/heads/…` at the remote
    reference: String,
}

impl Upstream {
    fn of(folder: &Path) -> Option<Self> {
        let branch = current_branch(folder)?;
        let config = |key: &str| {
            let key = format!("branch.{branch}.{key}");
            git(folder, ["config", "--get", &key]).map(line)
        };
        let (remote, reference) = match (config("remote"), config("merge")) {
            (Some(remote), Some(merge)) => (remote, merge),
            _ => ("origin".into(), format!("refs/heads/{branch}")),
        };
        // “.” is a branch of this very repository; the rest would be taken for an option
        (remote != "." && !remote.starts_with('-')).then_some(Self {
            branch,
            remote,
            reference,
        })
    }

    fn name(&self) -> String {
        let branch = self.reference.trim_start_matches("refs/heads/");
        // an address instead of a name: long, and there may be a password in it
        if self.remote.contains([':', '/', '\\']) {
            branch.to_string()
        } else {
            format!("{}/{branch}", self.remote)
        }
    }
}

fn current_branch(folder: &Path) -> Option<String> {
    git(folder, ["symbolic-ref", "--quiet", "--short", "HEAD"]).map(line)
}

fn contains(folder: &Path, commit: &str) -> bool {
    git(folder, ["merge-base", "--is-ancestor", commit, "HEAD"]).is_some()
}

impl Ahead {
    /// Asks the remote (takes a while). `None` if there is nothing new, and also if there is no
    /// remote, no network or no way in without asking the user.
    pub fn look(folder: &Path) -> Option<Self> {
        let upstream = Upstream::of(folder)?;
        let mut ask = command(folder);
        ask.args(["-c", "credential.interactive=false", "ls-remote", "--"])
            .args([&upstream.remote, &upstream.reference]);
        ask_nobody(&mut ask, folder);
        let answer = run_for(&mut ask, PATIENCE)?;
        let commit = commit_of(&answer, &upstream.reference)?;
        (!contains(folder, &commit)).then(|| Self {
            name: upstream.name(),
            commit,
            branch: upstream.branch,
        })
    }

    /// Still true after something happened in the repository? Does not ask the remote.
    pub fn still(&self, folder: &Path) -> bool {
        current_branch(folder).as_ref() == Some(&self.branch) && !contains(folder, &self.commit)
    }
}

/// `ls-remote` also lists names that merely end like this.
fn commit_of(listing: &str, reference: &str) -> Option<String> {
    listing.lines().find_map(|l| {
        let (commit, name) = l.split_once('\t')?;
        (name == reference).then(|| commit.to_string())
    })
}

/// No questions for passwords, passphrases or unknown servers.
fn ask_nobody(cmd: &mut Command, folder: &Path) {
    cmd.env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ASKPASS", "")
        .env("GCM_INTERACTIVE", "never");
    let own = std::env::var("GIT_SSH_COMMAND").ok();
    let ssh = match own.or_else(|| git(folder, ["config", "core.sshCommand"]).map(line)) {
        Some(ssh) => ssh,
        None if std::env::var_os("GIT_SSH").is_some() => return,
        None => "ssh".into(),
    };
    if let Some(quiet) = quiet_ssh(&ssh) {
        cmd.env("GIT_SSH_COMMAND", quiet);
    }
}

/// Other programs than OpenSSH know other options.
fn quiet_ssh(ssh: &str) -> Option<OsString> {
    let program = ssh.split_whitespace().next()?.trim_matches(['"', '\'']);
    let name = program.rsplit(['/', '\\']).next()?;
    ["ssh", "ssh.exe"]
        .contains(&name)
        .then(|| format!("{ssh} -o BatchMode=yes -o ConnectTimeout=10").into())
}

/// The output of a successful run, unless it takes too long. For short outputs.
fn run_for(cmd: &mut Command, patience: Duration) -> Option<String> {
    let mut child = cmd.stdout(Stdio::piped()).spawn().ok()?;
    let start = Instant::now();
    while child.try_wait().ok()?.is_none() {
        if start.elapsed() > patience {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    let out = child.wait_with_output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_answer() {
        let listing = "aaa\trefs/heads/main\nbbb\trefs/heads/old/refs/heads/x\nccc\trefs/heads/x\n";
        assert_eq!(commit_of(listing, "refs/heads/x").as_deref(), Some("ccc"));
        assert_eq!(commit_of(listing, "refs/heads/y"), None);
        assert_eq!(commit_of("", "refs/heads/x"), None);
    }

    #[test]
    fn keeps_the_own_ssh_command() {
        let quiet = |s| quiet_ssh(s).map(|s| s.into_string().unwrap());
        let options = "-o BatchMode=yes -o ConnectTimeout=10";
        assert_eq!(quiet("ssh"), Some(format!("ssh {options}")));
        assert_eq!(
            quiet("/usr/bin/ssh -i ~/.ssh/work"),
            Some(format!("/usr/bin/ssh -i ~/.ssh/work {options}"))
        );
        assert_eq!(quiet("plink -batch"), None);
        assert_eq!(quiet(""), None);
    }

    #[test]
    fn gives_up_after_a_while() {
        let mut slow = Command::new("git");
        slow.args(["cat-file", "--batch"])
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .stdin(Stdio::piped())
            .stderr(Stdio::null());
        let start = Instant::now();
        assert_eq!(run_for(&mut slow, Duration::from_millis(100)), None);
        assert!(start.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn notices_commits_of_others() {
        let dir = tempfile::tempdir().unwrap();
        let run = |at: &str, args: &[&str]| {
            let mut all = vec!["-c", "user.name=t", "-c", "user.email=t@example.org"];
            all.extend(["-c", "commit.gpgsign=false"]);
            all.extend(["-c", "core.hooksPath=/nonexistent"]);
            all.extend(["-c", "init.defaultBranch=main", "-c", "pull.rebase=false"]);
            all.extend(args);
            git(&dir.path().join(at), all).is_some()
        };
        let commit = |at: &str, name: &str| {
            std::fs::write(dir.path().join(at).join(name), name).unwrap();
            run(at, &["add", "."]) && run(at, &["commit", "-qm", name])
        };
        if !run("", &["init", "-q", "--bare", "server"]) {
            return; // no git here
        }
        assert!(run("", &["clone", "-q", "server", "a"]));
        assert!(run("a", &["checkout", "-qB", "main"]));
        let a = dir.path().join("a");
        let look = || Ahead::look(&a);
        // nothing anywhere yet, and then no such branch at the remote
        assert_eq!(look(), None);
        assert!(commit("a", "1.tex"));
        assert_eq!(look(), None);

        // (the branch does not follow one: the one of the same name at origin counts)
        assert!(run("a", &["push", "-q", "origin", "main"]));
        assert_eq!(look(), None);
        assert!(run("", &["clone", "-q", "-b", "main", "server", "b"]));
        assert!(commit("b", "2.tex") && run("b", &["push", "-q"]));
        let ahead = look().unwrap();
        assert_eq!(ahead.name, "origin/main");
        assert!(ahead.still(&a));
        // nothing was fetched
        assert!(git(&a, ["cat-file", "-e", &ahead.commit]).is_none());

        // fetching alone does not bring the changes
        assert!(run("a", &["fetch", "-q"]) && ahead.still(&a) && look().is_some());
        assert!(commit("a", "3.tex") && ahead.still(&a));
        assert!(run("a", &["checkout", "-qb", "other"]) && !ahead.still(&a));
        assert!(run("a", &["checkout", "-q", "main"]));
        assert!(run("a", &["pull", "-q", "--no-edit", "origin", "main"]));
        assert!(!ahead.still(&a));
        assert_eq!(look(), None); // only this side has something new

        assert!(run("a", &["checkout", "-q", "--detach"]));
        assert_eq!(look(), None);
        assert!(run("a", &["checkout", "-q", "main"]));
        assert!(run("a", &["remote", "remove", "origin"]));
        assert_eq!(look(), None);
        assert_eq!(Ahead::look(dir.path()), None);
    }
}
