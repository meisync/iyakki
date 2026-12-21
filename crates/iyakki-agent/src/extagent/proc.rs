//! The one place the external-agent code starts and stops a vendor CLI: no shell, an argument array, a cut-down
//! environment plus the variables given (an API key travels only here), its own process group (so Stop reaches
//! everything it started), capped output read as bytes (so a non-UTF-8 byte never stops a run) and a wait that always
//! reaps the child (no zombies).

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use iyakki_core_local::starters_launch::{Launch, Stream};
use std::process::Child;
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// One line longer than this is cut (a vendor CLI never needs more, and an endless line must not eat memory).
pub const LINE_CAP: usize = 4 * 1024 * 1024;
/// The captured error output kept for the run log.
pub const STDERR_CAP: usize = 64 * 1024;

pub struct Spawned {
    pub child: Child,
    pub lines: Receiver<Vec<u8>>,
    pub stderr: Arc<Mutex<Vec<u8>>>,
    /// Signalled when the reader of the error output has seen the end of the pipe (everything the child wrote is in `stderr`).
    pub stderr_done: Receiver<()>,
    pub pid: u32,
}

/// Variables of the person's environment a vendor CLI needs to find its own login and its runtime (never a token of ours).
const PASS: [&str; 14] = ["PATH", "HOME", "LANG", "LC_ALL", "TERM", "USER", "LOGNAME", "TMPDIR", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_STATE_HOME", "XDG_CACHE_HOME", "CLAUDE_CONFIG_DIR", "COPILOT_HOME"];

/// The POSIX shells a vendor CLI may use for its own shell tool, best first (Claude Code's Bash tool refuses to start without one: "No suitable shell found").
const SHELLS: [&str; 6] = ["/bin/bash", "/usr/bin/bash", "/bin/zsh", "/usr/bin/zsh", "/bin/sh", "/usr/bin/sh"];

/// Does the shell file exist on this image (a full path)?
pub fn shell_exists(p: &str) -> bool {
    if let Some(answer) = test_shell_override(p) {
        return answer;
    }
    Path::new(p).is_file()
}

/// The first of [`SHELLS`] that `exists` (a full path); `None` when the image has none.
pub fn posix_shell(exists: impl Fn(&str) -> bool) -> Option<&'static str> {
    SHELLS.iter().copied().find(|p| exists(p))
}

/// `path` (the PATH of this process, if any) with `/usr/bin` and `/bin` added at the end when they are not in it, so the shell and the usual tools are found. The folders the
/// person's own PATH names stay first and in order.
pub fn path_with_base(path: Option<&str>) -> String {
    let mut dirs: Vec<&str> = path.unwrap_or("").split(':').filter(|d| !d.is_empty()).collect();
    for base in ["/usr/bin", "/bin"] {
        if !dirs.contains(&base) {
            dirs.push(base);
        }
    }
    dirs.join(":")
}

/// The script a private `bash` shim holds (KI-34201). Claude Code keeps SHELL only when its path contains `bash` or `zsh`; on an image with only BusyBox `sh` this named
/// file passes that test and runs `/bin/sh`. Leading bash-only options are dropped (`--norc`, `--noprofile`, `--login`, `--posix`, `-l`, `-i`, `--rcfile F`, `-O opt`,
/// `+O opt`; in a bundle like `-lc` the `l` and `i` letters), `-c`, `-s`, `-e`, `-x` and the like are kept, stdin and the other arguments pass through unchanged.
/// What cannot work: bash-only syntax in the lines themselves (`[[ ]]`, arrays, `declare -f`, `shopt`, process substitution, `${x//a/b}`) and an option after the command word.
const SHIM_SCRIPT: &str = "#!/bin/sh
# IYAKKI shell shim: Claude Code insists on a shell named bash or zsh; this image has only BusyBox sh.
flags=
while [ $# -gt 0 ]; do
  case \"$1\" in
    --) break;;
    --norc|--noprofile|--login|--posix|--noediting|--restricted|-l|-i|-li|-il) shift;;
    --rcfile|--init-file|-O|+O) shift; [ $# -gt 0 ] && shift;;
    -[a-zA-Z]*)
      f=`printf '%s' \"${1#-}\" | tr -d 'li'`
      [ -n \"$f\" ] && flags=\"$flags -$f\"
      shift;;
    --*) shift;;
    *) break;;
  esac
done
exec /bin/sh $flags \"$@\"
";

/// A private folder of one run holding the `bash` shim: made `0700`, the file `0755`, removed when this is dropped. Nothing global and nothing on the image.
pub struct ShimDir {
    dir: PathBuf,
    pub bash: PathBuf,
}

impl ShimDir {
    /// Make `<parent>/iyakki-sh-<pid>-<random>/bash` that execs `real_sh` (`/bin/sh`).
    pub fn create(parent: &Path, real_sh: &str) -> std::io::Result<ShimDir> {
        use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
        let mut r = [0u8; 6];
        let _ = iyakki_sec::random_fill(&mut r);
        let dir = parent.join(format!("iyakki-sh-{}-{}", std::process::id(), r.iter().map(|x| format!("{x:02x}")).collect::<String>()));
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir)?;
        let bash = dir.join("bash");
        let made = (|| {
            let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o755).open(&bash)?;
            f.write_all(SHIM_SCRIPT.replace("/bin/sh $flags", &format!("{real_sh} $flags")).as_bytes())?;
            // a umask must not narrow or widen what was asked
            std::fs::set_permissions(&bash, std::os::unix::fs::PermissionsExt::from_mode(0o755))
        })();
        if let Err(e) = made {
            let _ = std::fs::remove_dir_all(&dir);
            return Err(e);
        }
        Ok(ShimDir { dir, bash })
    }
}

impl Drop for ShimDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// `Some(sh)` when the best shell of this image is a plain `sh` whose name Claude Code would drop (no `bash`, no `zsh` in it): the run then needs a [`ShimDir`].
pub fn shim_needed(exists: impl Fn(&str) -> bool) -> Option<&'static str> {
    posix_shell(exists).filter(|p| !p.contains("bash") && !p.contains("zsh"))
}

pub fn spawn(argv: &[String], cwd: &Path, env: &[(String, String)], stdin: Option<&[u8]>, shim: Option<&Path>) -> Result<Spawned, std::io::Error> {
    let prog = argv.first().ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "no command"))?;
    let mut launch = Launch::new(prog).args(&argv[1..]).cwd(cwd).stdin(if stdin.is_some() { Stream::Piped } else { Stream::Null }).stdout(Stream::Piped).stderr(Stream::Piped).env_clear().pass_env(PASS).env("NO_COLOR", "1");
    for (k, v) in env {
        launch = launch.env(k, v);
    }
    // KI-32001: the child's own shell tool needs SHELL (a POSIX shell that exists here) and a PATH that reaches it; both are set unless the variables given said otherwise. Nothing
    // else of this process's environment is passed, and what the child may run is still the agent's own policy.
    if !env.iter().any(|(k, _)| k == "SHELL") {
        if let Some(shim) = shim {
            let s = shim.display().to_string();
            launch = launch.env("SHELL", &s).env("CLAUDE_CODE_SHELL", &s);
        } else if let Some(sh) = posix_shell(shell_exists) {
            // CLAUDE_CODE_SHELL is the CLI's own override of its shell search, but the CLI keeps it (and SHELL) only when the path contains `bash` or `zsh` (KI-34201):
            // on a BusyBox image `/bin/sh` is dropped without a word and Bash fails with 'No suitable shell found'; this stays for an image that has one of them
            launch = launch.env("SHELL", sh).env("CLAUDE_CODE_SHELL", sh);
        }
    }
    let shim_dir = shim.and_then(|p| p.parent()).map(|d| d.display().to_string());
    if !env.iter().any(|(k, _)| k == "PATH") {
        let base = path_with_base(std::env::var("PATH").ok().as_deref());
        // the shim's private folder first, for this child only
        launch = launch.env("PATH", match &shim_dir {
            Some(d) if !env.iter().any(|(k, _)| k == "SHELL") => format!("{d}:{base}"),
            _ => base,
        });
    }
    // its own process group: the group id is the child's pid, so one kill reaches the whole tree
    let mut cmd = launch.own_group().into_command();
    let mut child = crate::wsexec::spawn_exec(&mut cmd)?;
    let pid = child.id();
    if let (Some(data), Some(mut si)) = (stdin, child.stdin.take()) {
        let data = data.to_vec();
        std::thread::spawn(move || {
            let _ = si.write_all(&data);
        });
    }
    let (tx, rx) = channel::<Vec<u8>>();
    if let Some(out) = child.stdout.take() {
        std::thread::spawn(move || {
            let mut r = BufReader::new(out);
            loop {
                let mut buf = Vec::new();
                match r.by_ref().take(LINE_CAP as u64).read_until(b'\n', &mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        if buf.last() == Some(&b'\n') {
                            buf.pop();
                        } else {
                            // cut at the cap: drop the rest of this line
                            let mut sink = Vec::new();
                            let _ = r.read_until(b'\n', &mut sink);
                        }
                        if buf.last() == Some(&b'\r') {
                            buf.pop();
                        }
                        if tx.send(buf).is_err() {
                            break;
                        }
                    }
                }
            }
        });
    }
    let stderr = Arc::new(Mutex::new(Vec::new()));
    let (dtx, stderr_done) = channel::<()>();
    if let Some(mut er) = child.stderr.take() {
        let sink = stderr.clone();
        std::thread::spawn(move || {
            let mut chunk = [0u8; 4096];
            while let Ok(n) = er.read(&mut chunk) {
                if n == 0 {
                    break;
                }
                let mut g = sink.lock().unwrap_or_else(|e| e.into_inner());
                if g.len() < STDERR_CAP {
                    let take = n.min(STDERR_CAP - g.len());
                    g.extend_from_slice(&chunk[..take]);
                }
            }
            let _ = dtx.send(());
        });
    }
    Ok(Spawned { child, lines: rx, stderr, stderr_done, pid })
}

/// Stop the whole process group: SIGTERM, then SIGKILL after `grace` if anything is still there; the child is reaped.
pub fn kill_group(child: &mut Child, grace: Duration) {
    let pgid = child.id() as i32;
    // SAFETY: signalling a process group we created; a stale id at worst finds no process
    unsafe {
        libc::kill(-pgid, libc::SIGTERM);
    }
    let end = Instant::now() + grace;
    while Instant::now() < end {
        if iyakki_core_api::child_status(child).is_over() {
            // the leader is gone; members that ignore TERM are killed below
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    unsafe {
        libc::kill(-pgid, libc::SIGKILL);
    }
    let _ = child.wait();
}

/// Is any process of this group still alive? (Tests use it to prove Stop reached the children.)
pub fn group_alive(pgid: u32) -> bool {
    // SAFETY: signal 0 only checks existence
    unsafe { libc::kill(-(pgid as i32), 0) == 0 }
}

pub fn stderr_text(s: &Arc<Mutex<Vec<u8>>>) -> String {
    String::from_utf8_lossy(&s.lock().unwrap_or_else(|e| e.into_inner())).into_owned()
}

// Test hooks stay at the end of the file: BOUNDARY.md's checker ignores everything after the first test-only attribute,
// so the process code above must come first (a hook in the middle hid the whole file from it).

/// Test hook: the shells that "exist" on the pretend image (the Mac that runs the tests has bash).
#[cfg(test)]
pub static TEST_SHELLS: Mutex<Option<Vec<&'static str>>> = Mutex::new(None);

#[cfg(test)]
fn test_shell_override(p: &str) -> Option<bool> {
    TEST_SHELLS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|v| v.contains(&p))
}

#[cfg(not(test))]
fn test_shell_override(_p: &str) -> Option<bool> {
    None
}
