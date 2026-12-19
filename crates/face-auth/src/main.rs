//! PAM authentication helper, invoked via `pam_exec.so`.
//!
//! Exit 0 authenticates the user; any other status falls through to the next
//! module in the stack (normally a password prompt). Everything this process
//! reads from its environment is attacker-influenced except `PAM_USER`, which
//! `pam_exec` sets from the PAM handle itself.

use face_auth_core::i18n::{Locale, Messages};
use face_auth_core::storage::EmbeddingStore;
use face_auth_core::{user, FaceAuth, FaceAuthConfig, ScanEvent};
use std::env;
use std::fs::{self, OpenOptions};
use std::io::{IsTerminal, Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use tracing_subscriber::{fmt, EnvFilter};

/// Status values consumed by the GNOME Shell scan indicator.
const STATUS_SCANNING: &str = "scanning";
const STATUS_OK: &str = "ok";
const STATUS_FAIL: &str = "fail";
const STATUS_CANCELLED: &str = "cancelled";

/// Brief visual hold after Polkit face approval so the native GNOME Polkit
/// dialog can complete its green Face ID checkmark morph before dismissing.
const POLKIT_OK_HOLD: Duration = Duration::from_millis(480);

/// Three-dot wave moving left to right across the status line.
const DOT_FRAMES: [&str; 6] = [".  ", ".. ", "...", " ..", "  .", "   "];
const DOT_FRAME_INTERVAL: Duration = Duration::from_millis(220);

/// Interactive terminal status indicator shown when invoked from a terminal
/// PAM service (e.g. `sudo`). Because `pam_exec.so` redirects stdout/stderr to
/// `/dev/null` by default, we open `/dev/tty` (falling back to a validated
/// `PAM_TTY` pts/tty device) directly while skipping graphical PAM services
/// such as GDM or swaylock.
struct StatusDisplay {
    tty: Arc<Mutex<std::fs::File>>,
    message: Arc<Mutex<&'static str>>,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

fn is_graphical_service(service: &str) -> bool {
    let lower = service.to_ascii_lowercase();
    ["gdm", "sddm", "lightdm", "swaylock", "greetd", "polkit", "hyprlock"]
        .iter()
        .any(|prefix| lower.starts_with(prefix))
}

fn is_safe_tty_path(path: &str) -> bool {
    if let Some(rest) = path.strip_prefix("/dev/pts/") {
        return !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit());
    }
    if let Some(rest) = path.strip_prefix("/dev/tty") {
        return !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit());
    }
    false
}

fn open_interactive_tty() -> Option<std::fs::File> {
    if let Ok(service) = env::var("PAM_SERVICE") {
        if is_graphical_service(&service) {
            return None;
        }
    }

    // 1. Prefer the process's controlling terminal when present.
    if let Ok(file) = OpenOptions::new()
        .write(true)
        .custom_flags(libc::O_NOCTTY)
        .open("/dev/tty")
    {
        if file.is_terminal() {
            return Some(file);
        }
    }

    // 2. Fallback to PAM_TTY only if it names a real pts/tty node (never
    //    following symlinks).
    if let Ok(pam_tty) = env::var("PAM_TTY") {
        let candidate = if pam_tty.starts_with('/') {
            pam_tty
        } else {
            format!("/dev/{pam_tty}")
        };
        if is_safe_tty_path(&candidate) {
            if let Ok(file) = OpenOptions::new()
                .write(true)
                .custom_flags(libc::O_NOFOLLOW | libc::O_NOCTTY)
                .open(&candidate)
            {
                if file.is_terminal() {
                    return Some(file);
                }
            }
        }
    }

    None
}

impl StatusDisplay {
    fn start(initial_message: &'static str) -> Option<Self> {
        let file = open_interactive_tty()?;
        let tty = Arc::new(Mutex::new(file));
        let message = Arc::new(Mutex::new(initial_message));
        let stop = Arc::new(AtomicBool::new(false));
        let tty_bg = Arc::clone(&tty);
        let msg_bg = Arc::clone(&message);
        let stop_bg = Arc::clone(&stop);

        let handle = thread::spawn(move || {
            let mut frame_idx = 0usize;
            while !stop_bg.load(Ordering::Acquire) {
                let text = msg_bg.lock().map(|g| *g).unwrap_or(initial_message);
                let frame = DOT_FRAMES[frame_idx % DOT_FRAMES.len()];
                if let Ok(mut out) = tty_bg.lock() {
                    let _ = write!(out, "\r\x1b[2K{text} {frame}");
                    let _ = out.flush();
                }
                frame_idx = frame_idx.wrapping_add(1);
                thread::sleep(DOT_FRAME_INTERVAL);
            }
        });

        Some(Self {
            tty,
            message,
            stop,
            handle: Some(handle),
        })
    }

    fn set_message(&self, text: &'static str) {
        if let Ok(mut guard) = self.message.lock() {
            *guard = text;
        }
    }

    fn stop_thread(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }

    fn finish(mut self, final_message: &str) {
        self.stop_thread();
        if let Ok(mut out) = self.tty.lock() {
            let _ = writeln!(out, "\r\x1b[2K{final_message}");
            let _ = out.flush();
        }
    }
}

impl Drop for StatusDisplay {
    fn drop(&mut self) {
        if self.handle.is_some() {
            self.stop_thread();
            if let Ok(mut out) = self.tty.lock() {
                let _ = write!(out, "\r\x1b[2K");
                let _ = out.flush();
            }
        }
    }
}

fn finish_display(display: Option<StatusDisplay>, message: &str) {
    if let Some(d) = display {
        d.finish(message);
    }
}

/// Publish scan state to `/run/user/<uid>/face-auth-status` for the GNOME
/// Shell scan indicator (lock screen, Polkit dialog, and sudo modal dialog).
///
/// This process runs as root while the target directory belongs to the user,
/// so the write must not follow a symlink: without `O_NOFOLLOW` a user could
/// point `face-auth-status` at `/etc/shadow` and have root truncate it on
/// their next unlock attempt. `O_NOFOLLOW` fails rather than following.
///
/// The file stays root-owned; the extension can still unlink it, because
/// removing a directory entry needs write permission on the directory (which
/// the user owns), not on the file.
fn write_status(
    info: &user::UserInfo,
    status: &str,
    service: &str,
    command: Option<&str>,
) {
    let dir = PathBuf::from(format!("/run/user/{}", info.uid));
    if !dir.is_dir() {
        return;
    }
    let path = dir.join("face-auth-status");

    let mut payload = String::from(status);
    if !service.is_empty() {
        payload.push_str("\nservice=");
        payload.push_str(service);
    }
    if let Some(cmd) = command {
        if !cmd.is_empty() {
            payload.push_str("\ncommand=");
            payload.push_str(cmd);
        }
    }

    let result = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o644)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&path)
        .and_then(|mut f| f.write_all(payload.as_bytes()));

    if let Err(e) = result {
        tracing::debug!("could not write scan status to {}: {e}", path.display());
    }
}

fn cancel_marker_path(info: &user::UserInfo) -> PathBuf {
    PathBuf::from(format!("/run/user/{}/face-auth-cancel", info.uid))
}

fn clear_cancel_marker(info: &user::UserInfo) {
    let path = cancel_marker_path(info);
    if let Ok(meta) = fs::symlink_metadata(&path) {
        if meta.file_type().is_file() {
            let _ = fs::remove_file(&path);
        }
    }
}

fn is_cancelled(info: &user::UserInfo) -> bool {
    let path = cancel_marker_path(info);
    match fs::symlink_metadata(&path) {
        Ok(meta) => meta.file_type().is_file() && meta.uid() == info.uid,
        Err(_) => false,
    }
}

fn pam_service() -> String {
    env::var("PAM_SERVICE")
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase()
}

fn is_virtual_console_tty() -> bool {
    let Ok(pam_tty) = env::var("PAM_TTY") else {
        return false;
    };
    let trimmed = pam_tty.trim();
    let rest = trimmed
        .strip_prefix("/dev/tty")
        .or_else(|| trimmed.strip_prefix("tty"));
    matches!(rest, Some(r) if !r.is_empty() && r.bytes().all(|b| b.is_ascii_digit()))
}

fn parse_proc_stat(stat: &str) -> Option<(&str, u32)> {
    let lparen = stat.find('(')?;
    let rparen = stat.rfind(')')?;
    if rparen <= lparen {
        return None;
    }
    let comm = &stat[lparen + 1..rparen];
    let after = stat.get(rparen + 2..)?;
    let mut fields = after.split_whitespace();
    let _state = fields.next()?;
    let ppid: u32 = fields.next()?.parse().ok()?;
    Some((comm, ppid))
}

fn ancestor_is_sshd() -> bool {
    let mut pid = unsafe { libc::getppid() } as u32;
    for _ in 0..32 {
        if pid <= 1 {
            break;
        }
        let Ok(stat) = fs::read_to_string(format!("/proc/{pid}/stat")) else {
            break;
        };
        let Some((comm, ppid)) = parse_proc_stat(&stat) else {
            break;
        };
        if comm == "sshd" || comm == "sshd-session" {
            return true;
        }
        if ppid == pid {
            break;
        }
        pid = ppid;
    }
    false
}

fn parse_gnome_ext_marker(contents: &str) -> Option<(u32, &str)> {
    let mut lines = contents.lines();
    let pid: u32 = lines.next()?.trim().parse().ok()?;
    let mode = lines.next().map(str::trim).unwrap_or("user");
    Some((pid, mode))
}

/// Returns true when the user has a live, unlocked GNOME Shell session running
/// the authFace extension and this PAM invocation is on a local graphical
/// terminal (not SSH and not a raw Linux VT).
fn has_active_gnome_desktop(info: &user::UserInfo) -> bool {
    if is_virtual_console_tty() || ancestor_is_sshd() {
        return false;
    }

    let path = PathBuf::from(format!("/run/user/{}/face-auth-gnome-ext", info.uid));
    let Ok(mut file) = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&path)
    else {
        return false;
    };

    let Ok(meta) = file.metadata() else {
        return false;
    };
    if !meta.file_type().is_file() || meta.uid() != info.uid || meta.len() > 128 {
        return false;
    }

    let mut buf = String::new();
    if file.read_to_string(&mut buf).is_err() {
        return false;
    }
    let Some((pid, mode)) = parse_gnome_ext_marker(&buf) else {
        return false;
    };
    if mode != "user" {
        return false;
    }

    let Ok(comm) = fs::read_to_string(format!("/proc/{pid}/comm")) else {
        return false;
    };
    comm.trim().starts_with("gnome-shell")
}

/// Extract a short, sanitized display command from a `sudo` parent process's
/// `/proc/<ppid>/cmdline` so the GNOME sudo Face ID dialog can show what is
/// being elevated (mirroring Polkit's "Authentication is needed to run ...").
fn parse_sudo_cmdline(raw: &[u8]) -> Option<String> {
    let args: Vec<String> = raw
        .split(|&b| b == 0)
        .filter(|s| !s.is_empty())
        .map(|s| String::from_utf8_lossy(s).into_owned())
        .collect();
    let first = args.first()?;
    let prog = first.rsplit('/').next().unwrap_or(first);
    if prog != "sudo" {
        return None;
    }

    let mut i = 1;
    while i < args.len() {
        let arg = args[i].as_str();
        if arg == "--" {
            i += 1;
            break;
        }
        if !arg.starts_with('-') || arg == "-" {
            break;
        }
        // Options that consume a following argument.
        if matches!(
            arg,
            "-u" | "-g" | "-C" | "-D" | "-h" | "-p" | "-r" | "-R" | "-t" | "-T" | "-U"
                | "--user"
                | "--group"
                | "--chdir"
                | "--host"
                | "--prompt"
                | "--role"
                | "--chroot"
                | "--type"
                | "--command-timeout"
                | "--other-user"
        ) {
            i += 2;
        } else {
            i += 1;
        }
    }

    if i >= args.len() {
        return None;
    }

    let joined = args[i..].join(" ");
    let sanitized: String = joined
        .chars()
        .filter(|c| !c.is_control())
        .take(72)
        .collect();
    let trimmed = sanitized.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn extract_sudo_command(service: &str) -> Option<String> {
    if service != "sudo" && service != "sudo-i" {
        return None;
    }
    let ppid = unsafe { libc::getppid() } as u32;
    let raw = fs::read(format!("/proc/{ppid}/cmdline")).ok()?;
    parse_sudo_cmdline(&raw)
}

/// Refuse to authenticate a session that is not physically at this machine.
///
/// The camera is attached to the console. Without this, a remote `sudo` over
/// SSH triggers the local IR sensor, and whoever happens to be sitting at the
/// desk authenticates the remote attacker.
fn reject_remote_session() -> Result<(), String> {
    let Ok(rhost) = env::var("PAM_RHOST") else {
        return Ok(());
    };
    let rhost = rhost.trim();
    let local = rhost.is_empty()
        || rhost == "localhost"
        || rhost == "localhost.localdomain"
        || rhost == "::1"
        || rhost.starts_with("127.");
    if local {
        Ok(())
    } else {
        Err(format!("remote session from {rhost}"))
    }
}

/// A routine authentication outcome: no match, or a session this tool declines
/// to handle. Logged below the default level, because `pam_exec` relays our
/// stderr to the terminal and this would otherwise print on every failed sudo.
fn fail_auth(msg: &str) -> ! {
    tracing::info!("{msg}");
    std::process::exit(1)
}

/// A misconfiguration: PAM did not supply a user, the config is broken, a model
/// is missing, the camera is unusable. These are rare, actionable, and useless
/// if silent — an admin has to be able to see them without setting RUST_LOG.
fn fail_setup(msg: &str) -> ! {
    tracing::error!("{msg}");
    std::process::exit(1)
}

/// Interactive verification against a stored template. Prints a human-readable
/// result and exits 0 on a match, 1 otherwise.
fn run_verify(name: &str) -> ! {
    if unsafe { libc::geteuid() } != 0 {
        eprintln!("--verify reads root-owned templates; re-run with sudo or pkexec");
        std::process::exit(2);
    }
    let info = match user::lookup(name) {
        Ok(info) => info,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };
    let config = match FaceAuthConfig::load_for_auth(&info.name) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("config error: {e}");
            std::process::exit(2);
        }
    };
    let window = config.scan_duration_ms();
    let interval = config.scan_interval_ms();
    let mut auth = match FaceAuth::new(config) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("init error: {e}");
            std::process::exit(2);
        }
    };
    match auth.authenticate_scan(&info.name, window, interval) {
        Ok(true) => {
            println!("match");
            std::process::exit(0);
        }
        Ok(false) => {
            println!("no match");
            std::process::exit(1);
        }
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    }
}

fn main() {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("face_auth_core=error,face_auth=error"));
    fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .init();

    let t0 = Instant::now();

    // `--verify <user>` is the settings GUI's "Test Authentication" path. It
    // reads the same root-owned templates the PAM path does, so it requires
    // root; it grants nothing a root caller did not already have.
    let argv: Vec<String> = env::args().skip(1).collect();
    if !argv.is_empty() {
        match argv.as_slice() {
            [flag, name] if flag == "--verify" => run_verify(name),
            _ => {
                eprintln!("usage: face-auth            (PAM mode, reads PAM_USER)");
                eprintln!("       face-auth --verify USER  (test a stored face, requires root)");
                std::process::exit(2);
            }
        }
    }

    // PAM_USER is the only authoritative identity here. USER, LOGNAME and
    // `id -un` are environment strings or the *invoking* account, not the
    // account being authenticated, and trusting them lets the wrong template
    // decide the answer.
    let username = match env::var("PAM_USER") {
        Ok(u) if !u.is_empty() => u,
        _ => fail_setup("PAM_USER is not set; refusing to guess which account to authenticate"),
    };

    // Resolve through NSS, which also rejects anything that is not a real,
    // well-formed account name before it becomes a path component.
    let info = match user::lookup(&username) {
        Ok(info) => info,
        Err(e) => fail_setup(&format!("cannot authenticate '{username}': {e}")),
    };

    if let Err(reason) = reject_remote_session() {
        fail_auth(&format!("refusing face authentication for {reason}"));
    }

    // System config only, plus a strictly-narrowing overlay from the user.
    let config = match FaceAuthConfig::load_for_auth(&info.name) {
        Ok(c) => c,
        Err(e) => fail_setup(&format!("config error: {e}")),
    };

    let scan_duration = config.scan_duration_ms();
    let scan_interval = config.scan_interval_ms();
    let max_attempts = config.max_attempts();

    // If the user has not enrolled a face yet, fall back to password
    // immediately without loading ONNX models or printing misleading messages.
    if let Err(e) = EmbeddingStore::load(&info.name, &config.embeddings_dir()) {
        tracing::debug!(user = %info.name, error = %e, "no usable face templates; skipping");
        fail_auth(&format!("no enrolled face templates for '{}'", info.name));
    }

    let service = pam_service();
    let sudo_cmd = extract_sudo_command(&service);
    let use_gnome_sudo_dialog =
        (service == "sudo" || service == "sudo-i") && has_active_gnome_desktop(&info);

    let messages: Messages = Locale::detect().messages();
    let display = if use_gnome_sudo_dialog {
        None
    } else {
        StatusDisplay::start(messages.scanning)
    };

    clear_cancel_marker(&info);
    write_status(&info, STATUS_SCANNING, &service, sudo_cmd.as_deref());

    let mut auth = match FaceAuth::new(config) {
        Ok(a) => a,
        Err(e) => {
            write_status(&info, STATUS_FAIL, &service, sudo_cmd.as_deref());
            finish_display(display, messages.failed);
            fail_setup(&format!("init error: {e}"));
        }
    };

    tracing::debug!(
        user = %info.name,
        service = %service,
        use_gnome_sudo_dialog,
        window_ms = scan_duration,
        interval_ms = scan_interval,
        max_attempts,
        setup = ?t0.elapsed(),
        "starting scan"
    );

    let result = auth.authenticate_scan_cancellable(
        &info.name,
        scan_duration,
        scan_interval,
        max_attempts,
        &mut |event| match event {
            ScanEvent::AttemptFailed { attempt, .. } => {
                write_status(
                    &info,
                    &format!("retry:{attempt}"),
                    &service,
                    sudo_cmd.as_deref(),
                );
                if let Some(d) = display.as_ref() {
                    d.set_message(messages.retry);
                }
            }
        },
        &|| is_cancelled(&info),
    );
    tracing::debug!(total = ?t0.elapsed(), "scan finished");

    if is_cancelled(&info) {
        clear_cancel_marker(&info);
        write_status(&info, STATUS_CANCELLED, &service, sudo_cmd.as_deref());
        fail_auth(&format!("face scan cancelled by user for '{}'", info.name));
    }

    match result {
        Ok(true) => {
            write_status(&info, STATUS_OK, &service, sudo_cmd.as_deref());
            if service.starts_with("polkit") {
                thread::sleep(POLKIT_OK_HOLD);
            }
            finish_display(display, messages.success);
            std::process::exit(0);
        }
        Ok(false) => {
            write_status(&info, STATUS_FAIL, &service, sudo_cmd.as_deref());
            finish_display(display, messages.failed);
            fail_auth(&format!("face not recognised for '{}'", info.name));
        }
        Err(e) => {
            write_status(&info, STATUS_FAIL, &service, sudo_cmd.as_deref());
            finish_display(display, messages.failed);
            fail_setup(&format!("face authentication error: {e}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_tty_paths() {
        assert!(is_safe_tty_path("/dev/pts/0"));
        assert!(is_safe_tty_path("/dev/pts/12"));
        assert!(is_safe_tty_path("/dev/tty1"));
        assert!(!is_safe_tty_path("/dev/tty"));
        assert!(!is_safe_tty_path("/dev/pts/../null"));
        assert!(!is_safe_tty_path("/etc/passwd"));
        assert!(!is_safe_tty_path(":0"));
    }

    #[test]
    fn skips_graphical_pam_services() {
        assert!(is_graphical_service("gdm-password"));
        assert!(is_graphical_service("swaylock"));
        assert!(is_graphical_service("polkit-1"));
        assert!(!is_graphical_service("sudo"));
        assert!(!is_graphical_service("sudo-i"));
        assert!(!is_graphical_service("login"));
    }

    #[test]
    fn parses_sudo_command_from_cmdline() {
        assert_eq!(
            parse_sudo_cmdline(b"sudo\0dnf\0upgrade\0"),
            Some("dnf upgrade".to_string())
        );
        assert_eq!(
            parse_sudo_cmdline(b"/usr/bin/sudo\0-u\0root\0-E\0/bin/bash\0"),
            Some("/bin/bash".to_string())
        );
        assert_eq!(parse_sudo_cmdline(b"sudo\0-i\0"), None);
        assert_eq!(parse_sudo_cmdline(b"bash\0-c\0ls\0"), None);
    }

    #[test]
    fn parses_gnome_ext_marker_and_proc_stat() {
        assert_eq!(parse_gnome_ext_marker("4095\nuser\n"), Some((4095, "user")));
        assert_eq!(
            parse_gnome_ext_marker("4095\nunlock-dialog\n"),
            Some((4095, "unlock-dialog"))
        );
        assert_eq!(parse_gnome_ext_marker("not-a-pid\n"), None);
        assert_eq!(
            parse_proc_stat("1234 (sshd-session) S 100 100 100"),
            Some(("sshd-session", 100))
        );
    }
}
