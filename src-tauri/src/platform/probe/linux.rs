//! Linux process tracking over X11/EWMH (`/proc`, `_NET_ACTIVE_WINDOW`,
//! `_NET_WM_PID`, `_NET_WM_NAME`/`WM_NAME`, and `XScreenSaverQueryInfo`).
//!
//! Pure Wayland clients cannot inspect other windows, so native Wayland windows
//! remain invisible (`Experimental` capability); `XWayland` windows are tracked via X11.

use std::sync::Mutex;

use x11rb::connection::Connection;
use x11rb::errors::ReplyError;
use x11rb::protocol::ErrorKind;
use x11rb::protocol::screensaver::ConnectionExt as ScreensaverExt;
use x11rb::protocol::xproto::{Atom, AtomEnum, ConnectionExt as _, Window};
use x11rb::rust_connection::RustConnection;

use super::{FocusedWindow, Presence, ProbeError, RunningProcess, SystemProbe};

/// A reply for a window that no longer exists is "no window", not a probe
/// failure: the window manager can destroy a window between the
/// `_NET_ACTIVE_WINDOW` read and the property query on it. Anything else
/// stays an error.
fn reply_or_gone<T>(result: Result<T, ReplyError>) -> Result<Option<T>, ProbeError> {
    match result {
        Ok(reply) => Ok(Some(reply)),
        Err(ReplyError::X11Error(err)) if err.error_kind == ErrorKind::Window => Ok(None),
        Err(err) => Err(ProbeError::Failed(err.to_string())),
    }
}

/// Atoms this probe asks for, resolved once at connect time.
struct Atoms {
    active_window: Atom,
    wm_pid: Atom,
    wm_name: Atom,
    utf8_string: Atom,
}

/// The Linux probe. Holds one X connection for the life of the service.
///
/// `RustConnection` is not `Sync`, so it sits behind a mutex: the tracker polls
/// from one async task, but `SystemProbe` requires `Send + Sync` and a future
/// caller must not be able to interleave two requests on one socket.
pub struct LinuxProbe {
    connection: Mutex<RustConnection>,
    root: Window,
    atoms: Atoms,
}

impl std::fmt::Debug for LinuxProbe {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LinuxProbe").finish_non_exhaustive()
    }
}

impl LinuxProbe {
    /// Connect to the display named by `DISPLAY`.
    ///
    /// # Errors
    /// [`ProbeError::NoDisplay`] when there is no reachable X server, which is
    /// the honest answer on a pure Wayland session with no `XWayland`.
    pub fn new() -> Result<Self, ProbeError> {
        let (connection, screen) = RustConnection::connect(None).map_err(|err| {
            ProbeError::NoDisplay(format!(
                "no X11 display is reachable ({err}). On Wayland this needs XWayland, \
                 which most visual novels already run through"
            ))
        })?;
        let root = connection
            .setup()
            .roots
            .get(screen)
            .map(|screen| screen.root)
            .ok_or_else(|| ProbeError::NoDisplay("the X display has no root window".to_owned()))?;

        let intern = |name: &str| -> Result<Atom, ProbeError> {
            connection
                .intern_atom(false, name.as_bytes())
                .map_err(|err| ProbeError::Failed(err.to_string()))?
                .reply()
                .map(|reply| reply.atom)
                .map_err(|err| ProbeError::Failed(err.to_string()))
        };

        let atoms = Atoms {
            active_window: intern("_NET_ACTIVE_WINDOW")?,
            wm_pid: intern("_NET_WM_PID")?,
            wm_name: intern("_NET_WM_NAME")?,
            utf8_string: intern("UTF8_STRING")?,
        };

        Ok(Self {
            connection: Mutex::new(connection),
            root,
            atoms,
        })
    }

    /// The window the window manager says is active.
    fn active_window(&self, connection: &RustConnection) -> Result<Option<Window>, ProbeError> {
        let reply = connection
            .get_property(
                false,
                self.root,
                self.atoms.active_window,
                AtomEnum::WINDOW,
                0,
                1,
            )
            .map_err(|err| ProbeError::Failed(err.to_string()))?
            .reply()
            .map_err(|err| ProbeError::Failed(err.to_string()))?;
        // A window manager that does not implement EWMH leaves this unset, which
        // is a real state (no focus) rather than an error.
        Ok(reply
            .value32()
            .and_then(|mut values| values.next())
            .filter(|window| *window != 0))
    }

    /// The process that owns `window`, from `_NET_WM_PID`.
    fn window_pid(
        &self,
        connection: &RustConnection,
        window: Window,
    ) -> Result<Option<u32>, ProbeError> {
        let cookie = connection
            .get_property(false, window, self.atoms.wm_pid, AtomEnum::CARDINAL, 0, 1)
            .map_err(|err| ProbeError::Failed(err.to_string()))?;
        let Some(reply) = reply_or_gone(cookie.reply())? else {
            return Ok(None);
        };
        Ok(reply.value32().and_then(|mut values| values.next()))
    }

    /// Reads window caption from UTF-8 `_NET_WM_NAME`, falling back to Latin-1 `WM_NAME`.
    /// UTF-8 is preferred so Japanese chapter titles are not mangled.
    /// `None` when the window is gone before the caption can be read.
    fn window_title(
        &self,
        connection: &RustConnection,
        window: Window,
    ) -> Result<Option<String>, ProbeError> {
        let cookie = connection
            .get_property(
                false,
                window,
                self.atoms.wm_name,
                self.atoms.utf8_string,
                0,
                u32::MAX,
            )
            .map_err(|err| ProbeError::Failed(err.to_string()))?;
        let Some(utf8) = reply_or_gone(cookie.reply())? else {
            return Ok(None);
        };
        if !utf8.value.is_empty()
            && let Ok(text) = String::from_utf8(utf8.value)
        {
            return Ok(Some(text));
        }

        let cookie = connection
            .get_property(
                false,
                window,
                AtomEnum::WM_NAME,
                AtomEnum::STRING,
                0,
                u32::MAX,
            )
            .map_err(|err| ProbeError::Failed(err.to_string()))?;
        let Some(legacy) = reply_or_gone(cookie.reply())? else {
            return Ok(None);
        };
        // Latin-1 is a byte-per-character encoding, so this is lossless for it.
        Ok(Some(
            legacy.value.iter().map(|byte| char::from(*byte)).collect(),
        ))
    }
}

impl SystemProbe for LinuxProbe {
    fn list_processes(&self) -> Result<Vec<RunningProcess>, ProbeError> {
        let focused = self.focused_pid().unwrap_or(None);
        let mut processes = Vec::new();
        let entries =
            std::fs::read_dir("/proc").map_err(|err| ProbeError::Failed(err.to_string()))?;
        for entry in entries.flatten() {
            let Some(pid) = entry
                .file_name()
                .to_str()
                .and_then(|name| name.parse::<u32>().ok())
            else {
                continue;
            };
            // `/proc/<pid>/exe` is a symlink to the binary. It is unreadable for
            // other users' processes, which is not an error: those cannot be the
            // reader's game either.
            let Ok(path) = std::fs::read_link(format!("/proc/{pid}/exe")) else {
                continue;
            };
            let Some(exe_name) = path
                .file_name()
                .and_then(|name| name.to_str())
                .map(super::normalize_path)
            else {
                continue;
            };
            processes.push(RunningProcess {
                pid,
                exe_name,
                exe_path: Some(path.to_string_lossy().into_owned()),
                focused: focused == Some(pid),
            });
        }
        Ok(processes)
    }

    fn focused_pid(&self) -> Result<Option<u32>, ProbeError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| ProbeError::Failed("the X connection lock was poisoned".to_owned()))?;
        let Some(window) = self.active_window(&connection)? else {
            return Ok(None);
        };
        self.window_pid(&connection, window)
    }

    fn focused_window(&self) -> Result<Option<FocusedWindow>, ProbeError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| ProbeError::Failed("the X connection lock was poisoned".to_owned()))?;
        let Some(window) = self.active_window(&connection)? else {
            return Ok(None);
        };
        // Read the pid first: a window that belongs to no process is not the
        // game, and its caption is not worth reporting.
        let Some(pid) = self.window_pid(&connection, window)? else {
            return Ok(None);
        };
        let Some(title) = self.window_title(&connection, window)? else {
            return Ok(None);
        };
        Ok(Some(FocusedWindow { pid, title }))
    }

    fn presence(&self) -> Result<Presence, ProbeError> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| ProbeError::Failed("the X connection lock was poisoned".to_owned()))?;
        let info = connection
            .screensaver_query_info(self.root)
            .map_err(|err| ProbeError::Failed(err.to_string()))?
            .reply()
            .map_err(|err| ProbeError::Failed(err.to_string()))?;
        Ok(Presence {
            idle_for_ms: i64::from(info.ms_since_user_input),
        })
    }

    fn is_running(&self, pid: u32) -> Result<bool, ProbeError> {
        Ok(process_is_running(pid))
    }
}

/// Whether `pid` names a process that is actually still running.
///
/// `/proc/<pid>` exists for zombies too, and a game the app launched stays a
/// zombie until it is reaped (the launcher drops the child handle), so
/// existence alone would report a closed game as still playing and its run
/// would never end. The state field in `/proc/<pid>/stat` is `Z` for a
/// zombie (and `X` for a process being torn down); anything else counts as
/// running. A missing stat file means the process is already gone.
fn process_is_running(pid: u32) -> bool {
    let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else {
        return false;
    };
    // comm is parenthesised and may itself contain spaces or parens; the
    // state is the first field after the closing paren.
    let Some(close) = stat.rfind(')') else {
        return false;
    };
    let state = stat[close + 1..].trim_start().chars().next();
    !matches!(state, Some('Z' | 'X') | None)
}

#[cfg(test)]
mod tests {
    use x11rb::errors::ReplyError;
    use x11rb::x11_utils::X11Error;

    use super::*;

    /// A window destroyed between the focus read and the property query
    /// answers `BadWindow`: that is "no window", not a probe failure.
    #[test]
    fn a_destroyed_window_is_no_window_not_a_probe_error() {
        let gone = ReplyError::X11Error(X11Error {
            error_kind: ErrorKind::Window,
            error_code: 3,
            sequence: 0,
            bad_value: 0,
            minor_opcode: 0,
            major_opcode: 0,
            extension_name: None,
            request_name: None,
        });
        assert_eq!(reply_or_gone::<u32>(Err(gone)).expect("gone"), None);

        // Any other X11 error is still a failure.
        let other = ReplyError::X11Error(X11Error {
            error_kind: ErrorKind::Value,
            error_code: 2,
            sequence: 0,
            bad_value: 0,
            minor_opcode: 0,
            major_opcode: 0,
            extension_name: None,
            request_name: None,
        });
        assert!(reply_or_gone::<u32>(Err(other)).is_err());

        assert_eq!(reply_or_gone(Ok(42_u32)).expect("reply"), Some(42));
    }

    /// A child that exited but was never reaped is a zombie: it must not
    /// count as running, or a game launched from the app would never
    /// register as closed and its run would never end.
    #[test]
    fn a_zombie_child_is_not_running() {
        let mut child = std::process::Command::new("/bin/true")
            .spawn()
            .expect("spawn /bin/true");
        let pid = child.id();
        // Deliberately do NOT wait on the child: it exits at once and stays
        // a zombie under this test process until the test ends.
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert!(
            !process_is_running(pid),
            "an unreaped zombie must not count as running"
        );
        // Reap it so the test process does not carry the zombie out.
        let _ = child.wait();
    }

    /// A live process counts as running, and a reaped one does not.
    #[test]
    fn a_live_process_is_running_until_it_is_reaped() {
        let mut child = std::process::Command::new("/bin/sleep")
            .arg("30")
            .spawn()
            .expect("spawn /bin/sleep");
        let pid = child.id();
        assert!(
            process_is_running(pid),
            "a live sleep must count as running"
        );
        let _ = child.kill();
        let _ = child.wait();
        assert!(
            !process_is_running(pid),
            "a reaped child must not count as running"
        );
    }

    /// The probe must refuse to exist without a display rather than claim
    /// tracking works. A Wayland session with no `XWayland` is exactly that case.
    #[test]
    fn a_missing_display_is_reported_as_such() {
        // Only meaningful when the test host has no DISPLAY (CI, headless).
        if std::env::var_os("DISPLAY").is_some() {
            return;
        }
        match LinuxProbe::new() {
            Err(ProbeError::NoDisplay(message)) => {
                assert!(
                    message.contains("X11"),
                    "the reason should say what is missing"
                );
            }
            Err(other) => panic!("expected NoDisplay, got {other:?}"),
            Ok(_) => panic!("a probe must not connect without a display"),
        }
    }

    /// `/proc` scanning is the part that can be tested anywhere.
    #[test]
    fn the_process_list_includes_this_test_binary() {
        let Ok(probe) = LinuxProbe::new() else {
            return;
        };
        let processes = probe.list_processes().expect("list processes");
        assert!(
            processes
                .iter()
                .any(|process| process.pid == std::process::id()),
            "the running test process should be listed"
        );
        assert!(
            processes
                .iter()
                .all(|process| !process.exe_name.contains('/')),
            "exe_name is a file name, not a path"
        );
    }
}
