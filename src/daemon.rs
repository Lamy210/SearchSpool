//! Shared-daemon lifecycle helpers: singleton lock, start/stop/status,
//! OS service file generation (launchd/systemd), doctor checks, and
//! client-config snippet generation.
//!
//! Trust boundary: the HTTP daemon serves MCP over loopback (or a
//! token-guarded non-loopback bind). It is a SINGLE-USER tool: all
//! clients of one daemon share one cache namespace (policy fingerprint)
//! and one lock. Never expose it across trust boundaries without the
//! bearer token + TLS-terminating proxy (see docs/security.md).

use crate::config::Config;
use std::fs::OpenOptions;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[cfg(unix)]
fn pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    std::process::Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn pid_alive(_pid: u32) -> bool {
    false
}

fn signal_pid(pid: u32, sig: &str) -> Result<(), String> {
    #[cfg(unix)]
    {
        let st = std::process::Command::new("kill")
            .args([&format!("-{sig}"), &pid.to_string()])
            .output()
            .map_err(|e| format!("kill failed: {e}"))?;
        if st.status.success() {
            Ok(())
        } else {
            Err(format!("kill -{sig} {pid} exited {}", st.status))
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (pid, sig);
        Err("daemon signals require unix".into())
    }
}

pub fn lock_path(cache_dir: &Path) -> PathBuf {
    cache_dir.join("daemon.lock")
}
pub fn pid_path(cache_dir: &Path) -> PathBuf {
    cache_dir.join("daemon.pid")
}
pub fn log_path(cache_dir: &Path) -> PathBuf {
    cache_dir.join("daemon.log")
}

fn read_pid_file(path: &Path) -> Option<u32> {
    let mut s = String::new();
    std::fs::File::open(path)
        .ok()?
        .read_to_string(&mut s)
        .ok()?;
    s.trim().parse().ok()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DaemonStatus {
    Running(u32),
    Stale(u32),
    Stopped,
}

/// Singleton lock guard based on flock(2): the kernel arbitrates, so
/// two starters can never both hold the lock (no pid-text TOCTOU) and a
/// stale lock file is harmless (the flock is free once the holder dies).
/// The lock file is NEVER unlinked (unlinking a held lock splits the
/// namespace); it persists with the holder pid as advisory information.
#[derive(Debug)]
#[allow(dead_code)] // fields are held for lifetime (flock fd + path), not read
pub struct DaemonLock {
    path: PathBuf,
    #[allow(dead_code)]
    pid: u32,
    #[cfg(unix)]
    file: Option<std::fs::File>,
}

#[cfg(unix)]
fn try_flock(file: &std::fs::File) -> bool {
    use std::os::unix::io::AsRawFd;
    // SAFETY: fd is owned by `file` for the call duration.
    // Retry on EINTR: under signal-heavy load (parallel test harnesses,
    // terminal signals) flock(2) can return EINTR, which must not be
    // misread as "lock held" (observed as an intermittent daemon-lock
    // test flake + a possible spurious "already running" at startup).
    for _ in 0..1000 {
        let ret = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
        if ret == 0 {
            return true;
        }
        let eintr = std::io::Error::last_os_error().raw_os_error() == Some(libc::EINTR);
        if !eintr {
            return false;
        }
    }
    false
}

#[cfg(unix)]
fn unlock_file(file: &std::fs::File) {
    use std::os::unix::io::AsRawFd;
    unsafe {
        libc::flock(file.as_raw_fd(), libc::LOCK_UN);
    }
}

impl DaemonLock {
    #[allow(clippy::needless_return)] // cfg-block tail structure
    pub fn acquire(cache_dir: &Path) -> Result<Self, String> {
        std::fs::create_dir_all(cache_dir).map_err(|e| format!("create cache dir: {e}"))?;
        let path = lock_path(cache_dir);
        #[cfg(unix)]
        {
            use std::io::{Seek, SeekFrom, Write};
            let mut f = OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(&path)
                .map_err(|e| format!("open lock file: {e}"))?;
            if !try_flock(&f) {
                let holder = read_pid_file(&path);
                return Err(match holder {
                    Some(pid) => format!(
                        "daemon already running (pid {pid}, lock {})",
                        path.display()
                    ),
                    None => format!("daemon already running (lock {})", path.display()),
                });
            }
            let pid = std::process::id();
            let _ = f.set_len(0);
            let _ = f.seek(SeekFrom::Start(0));
            let _ = writeln!(f, "{pid}");
            let _ = f.sync_all();
            return Ok(Self {
                path,
                pid,
                file: Some(f),
            });
        }
        #[cfg(not(unix))]
        {
            // Supported platforms are macOS/Linux; elsewhere the lock is a
            // documented no-op (serve-http still binds exclusively by port).
            let _ = &path;
            Ok(Self {
                path,
                pid: std::process::id(),
                file: None,
            })
        }
    }
}

// Drop: closing the fd releases the flock. The lock file is deliberately
// left in place (see struct docs) — pid content is advisory only.

/// Probe lock state without disturbing a holder: Some(pid) when the lock
/// is held (pid advisory, may be 0 if unreadable), None when free/absent.
fn lock_holder_pid(cache_dir: &Path) -> Option<Option<u32>> {
    #[cfg(unix)]
    {
        let path = lock_path(cache_dir);
        let f = OpenOptions::new().read(true).write(true).open(&path).ok()?;
        if try_flock(&f) {
            unlock_file(&f);
            Some(None)
        } else {
            Some(Some(read_pid_file(&path).unwrap_or(0)))
        }
    }
    #[cfg(not(unix))]
    {
        let _ = cache_dir;
        None
    }
}

pub fn daemon_status(cache_dir: &Path) -> DaemonStatus {
    match lock_holder_pid(cache_dir) {
        Some(Some(pid)) => DaemonStatus::Running(pid),
        Some(None) => match read_pid_file(&pid_path(cache_dir)) {
            Some(pid) if pid_alive(pid) => DaemonStatus::Stale(pid),
            _ => DaemonStatus::Stopped,
        },
        None => DaemonStatus::Stopped,
    }
}

/// Identity check before signalling: the pid's command line must look
/// like our daemon (both tokens present). Guards against pid reuse
/// turning `daemon stop` into killing an unrelated process.
fn process_identity_ok(pid: u32) -> bool {
    #[cfg(unix)]
    {
        let cmdline = std::fs::read_to_string(format!("/proc/{pid}/cmdline"))
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                std::process::Command::new("ps")
                    .args(["-o", "command=", "-p", &pid.to_string()])
                    .output()
                    .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
                    .unwrap_or_default()
            });
        let c = cmdline.to_lowercase();
        c.contains("searchspool") && c.contains("serve-http")
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        false
    }
}

/// Start the daemon detached (serve-http), logging to daemon.log.
/// Returns the child pid once it provably holds the singleton lock.
pub fn daemon_start(addr: &str, cache_dir: &Path) -> Result<u32, String> {
    if let DaemonStatus::Running(pid) = daemon_status(cache_dir) {
        return Err(format!("daemon already running (pid {pid})"));
    }
    std::fs::create_dir_all(cache_dir).map_err(|e| format!("create cache dir: {e}"))?;
    // Stale pidfile cleanup only — NEVER delete the lock file itself.
    let _ = std::fs::remove_file(pid_path(cache_dir));
    let exe = std::env::current_exe().map_err(|e| format!("current exe: {e}"))?;
    let log = OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path(cache_dir))
        .map_err(|e| format!("open daemon.log: {e}"))?;
    let log_err = log.try_clone().map_err(|e| format!("clone log: {e}"))?;
    let mut cmd = std::process::Command::new(exe);
    cmd.args(["serve-http", "--addr", addr])
        .env("SEARCHSPOOL_CACHE_DIR", cache_dir)
        .stdin(std::process::Stdio::null())
        .stdout(log)
        .stderr(log_err);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let mut child = cmd.spawn().map_err(|e| format!("spawn daemon: {e}"))?;
    let pid = child.id();
    // Success requires the child to provably hold the lock (its pid in
    // the lock file) — merely being alive is not enough.
    for _ in 0..30 {
        if read_pid_file(&lock_path(cache_dir)) == Some(pid) {
            let _ = std::fs::write(pid_path(cache_dir), format!("{pid}\n"));
            return Ok(pid);
        }
        match child.try_wait() {
            Ok(Some(_status)) => {
                return Err(format!(
                    "daemon exited immediately; see {}",
                    log_path(cache_dir).display()
                ));
            }
            Ok(None) => {}
            Err(_) => {}
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = signal_pid(pid, "TERM");
    Err(format!(
        "daemon did not acquire lock within 3s; see {}",
        log_path(cache_dir).display()
    ))
}

pub fn daemon_stop(cache_dir: &Path) -> Result<(), String> {
    let pid = match daemon_status(cache_dir) {
        DaemonStatus::Running(p) => p,
        DaemonStatus::Stale(_) => {
            let _ = std::fs::remove_file(pid_path(cache_dir));
            return Ok(());
        }
        DaemonStatus::Stopped => return Err("daemon is not running".into()),
    };
    if pid == 0 || !process_identity_ok(pid) {
        return Err(format!(
            "refusing to signal pid {pid}: identity check failed (not a searchspool serve-http process)"
        ));
    }
    signal_pid(pid, "TERM")?;
    for _ in 0..50 {
        if !pid_alive(pid) {
            let _ = std::fs::remove_file(pid_path(cache_dir));
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    signal_pid(pid, "KILL")?;
    for _ in 0..20 {
        if !pid_alive(pid) {
            let _ = std::fs::remove_file(pid_path(cache_dir));
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(format!("daemon pid {pid} did not exit after SIGKILL"))
}

fn xml_escape(s: &str) -> String {
    let cleaned: String = s
        .chars()
        .filter(|c| !c.is_control() || *c == '\t')
        .collect();
    cleaned
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub fn launchd_plist(binary: &Path, addr: &str, envs: &[(String, String)], log: &Path) -> String {
    let mut env_xml = String::new();
    for (k, v) in envs {
        env_xml.push_str(&format!(
            "\t\t<key>{}</key>\n\t\t<string>{}</string>\n",
            xml_escape(k),
            xml_escape(v)
        ));
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n\t<key>Label</key>\n\t<string>com.lamy210.searchspool</string>\n\t<key>ProgramArguments</key>\n\t<array>\n\t\t<string>{}</string>\n\t\t<string>serve-http</string>\n\t\t<string>--addr</string>\n\t\t<string>{}</string>\n\t</array>\n\t<key>RunAtLoad</key>\n\t<true/>\n\t<key>KeepAlive</key>\n\t<true/>\n\t<key>EnvironmentVariables</key>\n\t<dict>\n{}\t</dict>\n\t<key>StandardOutPath</key>\n\t<string>{}</string>\n\t<key>StandardErrorPath</key>\n\t<string>{}</string>\n</dict>\n</plist>\n",
        xml_escape(&binary.display().to_string()),
        xml_escape(addr),
        env_xml,
        xml_escape(&log.display().to_string()),
        xml_escape(&log.display().to_string()),
    )
}

pub fn systemd_unit(binary: &Path, addr: &str, envs: &[(String, String)], log: &Path) -> String {
    let mut env_lines = String::new();
    for (k, v) in envs {
        env_lines.push_str(&format!(
            "Environment=\"{}={}\"\n",
            k.replace(['"', '\\'], ""),
            v.replace('\\', "\\\\").replace('"', "\\\"")
        ));
    }
    format!(
        "[Unit]\nDescription=SearchSpool local search MCP daemon\nAfter=network-online.target\n\n[Service]\nType=simple\nExecStart={} serve-http --addr {}\n{}\nRestart=always\nStandardOutput=append:{}\nStandardError=append:{}\n\n[Install]\nWantedBy=default.target\n",
        binary.display(),
        addr,
        env_lines,
        log.display(),
        log.display(),
    )
}

pub fn collect_service_env() -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = std::env::vars()
        .filter(|(k, _)| {
            k.starts_with("SEARCHSPOOL_") || k == "BRAVE_SEARCH_API_KEY" || k == "TAVILY_API_KEY"
        })
        .collect();
    out.sort();
    out
}

fn credentialed_url(v: &str) -> bool {
    // Userinfo OR any query/fragment (base URLs should have neither;
    // a query can hide api_key-style secrets textually).
    url::Url::parse(v)
        .map(|u| {
            !u.username().is_empty()
                || u.password().is_some()
                || !u.query().unwrap_or("").is_empty()
                || u.fragment().is_some()
        })
        .unwrap_or(false)
}

/// Secret-bearing env vars must never land in the (comparatively exposed)
/// unit/plist definitions on systemd; they go to a separate 0600 file
/// referenced via EnvironmentFile.
fn is_secret_env(k: &str, v: &str) -> bool {
    matches!(
        k,
        "SEARCHSPOOL_HTTP_TOKEN"
            | "BRAVE_SEARCH_API_KEY"
            | "SEARCHSPOOL_BRAVE_API_KEY"
            | "TAVILY_API_KEY"
            | "SEARCHSPOOL_TAVILY_API_KEY"
    ) || (k == "SEARCHSPOOL_SEARXNG_URL" && credentialed_url(v))
}

fn sanitize_value(v: &str) -> String {
    v.chars().filter(|c| *c != '\n' && *c != '\r').collect()
}

/// Write a file created with owner-only permissions where supported:
/// the mode is set at open(2) time (no world-readable window), and any
/// failure to enforce it is propagated.
fn write_private_file(path: &Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("create {}: {e}", parent.display()))?;
    }
    let mut opts = OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts
        .open(path)
        .map_err(|e| format!("write {}: {e}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        f.set_permissions(std::fs::Permissions::from_mode(0o600))
            .map_err(|e| format!("chmod 0600 {}: {e}", path.display()))?;
    }
    use std::io::Write as _;
    f.write_all(content.as_bytes())
        .map_err(|e| format!("write {}: {e}", path.display()))
}

pub fn install_service(
    target: &str,
    home: &Path,
    binary: &Path,
    addr: &str,
    cache_dir: &Path,
    envs: &[(String, String)],
) -> Result<PathBuf, String> {
    let log = log_path(cache_dir);
    // Always pin the cache dir into the service env (unless already set)
    // so the daemon's DB/log location matches the install-time config.
    let mut all_envs: Vec<(String, String)> = envs.to_vec();
    if !all_envs.iter().any(|(k, _)| k == "SEARCHSPOOL_CACHE_DIR") {
        all_envs.push((
            "SEARCHSPOOL_CACHE_DIR".to_string(),
            cache_dir.display().to_string(),
        ));
    }
    type EnvList = Vec<(String, String)>;
    let (public_envs, secret_envs): (EnvList, EnvList) = all_envs
        .into_iter()
        .partition(|(k, v)| !is_secret_env(k, v));
    let clean = |envs: &[(String, String)]| -> Vec<(String, String)> {
        envs.iter()
            .map(|(k, v)| (k.clone(), sanitize_value(v)))
            .collect()
    };
    let addr = sanitize_value(addr);
    match target {
        "launchd" => {
            // launchd has no EnvironmentFile concept: secrets stay in the
            // plist, which is created atomically with mode 0600.
            let p = home.join("Library/LaunchAgents/com.lamy210.searchspool.plist");
            let content = launchd_plist(
                binary,
                &addr,
                &clean(&[public_envs, secret_envs].concat()),
                &log,
            );
            write_private_file(&p, &content)?;
            Ok(p)
        }
        "systemd" => {
            let p = home.join(".config/systemd/user/searchspool.service");
            let mut content = systemd_unit(binary, &addr, &clean(&public_envs), &log);
            if !secret_envs.is_empty() {
                let secrets_path = home.join(".config/searchspool/secrets.env");
                let mut sec = String::new();
                for (k, v) in &secret_envs {
                    sec.push_str(&format!("{}={}\n", k, sanitize_value(v)));
                }
                write_private_file(&secrets_path, &sec)?;
                content = content.replacen(
                    "[Install]",
                    "EnvironmentFile=-%h/.config/searchspool/secrets.env\n\n[Install]",
                    1,
                );
            }
            write_private_file(&p, &content)?;
            Ok(p)
        }
        other => Err(format!(
            "unknown service target '{other}' (use launchd|systemd)"
        )),
    }
}

pub fn uninstall_service(target: &str, home: &Path) -> Result<PathBuf, String> {
    let path = match target {
        "launchd" => home.join("Library/LaunchAgents/com.lamy210.searchspool.plist"),
        "systemd" => home.join(".config/systemd/user/searchspool.service"),
        other => {
            return Err(format!(
                "unknown service target '{other}' (use launchd|systemd)"
            ))
        }
    };
    if target == "systemd" {
        let _ = std::fs::remove_file(home.join(".config/searchspool/secrets.env"));
    }
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(path),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            Err(format!("not installed: {}", path.display()))
        }
        Err(e) => Err(format!("remove {}: {e}", path.display())),
    }
}

/// Probe whether a binary was built with `--features http` by running
/// `serve-http` with an unparseable addr (fails fast in both builds, but
/// with distinguishable errors). Used to warn before installing a
/// service definition that would crash-loop.
pub fn binary_supports_http(binary: &Path) -> bool {
    let out = std::process::Command::new(binary)
        .args(["serve-http", "--addr", "256.256.256.256:99999"])
        .output();
    match out {
        Ok(o) => {
            let err = String::from_utf8_lossy(&o.stderr).to_string()
                + &String::from_utf8_lossy(&o.stdout);
            !err.contains("--features http")
        }
        Err(_) => false,
    }
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct DoctorCheck {
    pub name: String,
    pub status: String, // pass | warn | fail
    pub detail: String,
}

pub fn doctor_checks(cfg: &Config) -> Vec<DoctorCheck> {
    let mut out: Vec<DoctorCheck> = Vec::new();
    let mk = |name: &str, status: &str, detail: String| DoctorCheck {
        name: name.to_string(),
        status: status.to_string(),
        detail,
    };
    out.push(mk("version", "pass", env!("CARGO_PKG_VERSION").to_string()));
    // Cache dir writable probe
    match std::fs::create_dir_all(&cfg.cache_dir) {
        Ok(()) => {
            let probe = cfg
                .cache_dir
                .join(format!(".doctor-probe-{}", std::process::id()));
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&probe)
            {
                Ok(_f) => {
                    let _ = std::fs::remove_file(&probe);
                    out.push(mk("cache_dir", "pass", cfg.cache_dir.display().to_string()));
                }
                Err(e) => out.push(mk("cache_dir", "fail", format!("not writable: {e}"))),
            }
        }
        Err(e) => out.push(mk(
            "cache_dir",
            "fail",
            format!("cannot create {}: {e}", cfg.cache_dir.display()),
        )),
    }
    // Backends configured?
    let mut any_backend = false;
    if cfg.searxng_urls.is_empty() {
        out.push(mk(
            "searxng",
            "warn",
            "not configured (SEARCHSPOOL_SEARXNG_URL)".into(),
        ));
    } else {
        any_backend = true;
        out.push(mk(
            "searxng",
            "pass",
            format!("{} instance(s) configured", cfg.searxng_urls.len()),
        ));
    }
    match &cfg.brave_api_key {
        Some(_) => {
            any_backend = true;
            out.push(mk(
                "brave",
                "pass",
                "API key configured (value hidden)".into(),
            ));
        }
        None => out.push(mk("brave", "warn", "no API key (optional)".into())),
    }
    match &cfg.tavily_api_key {
        Some(_) => {
            any_backend = true;
            out.push(mk(
                "tavily",
                "pass",
                "API key configured (value hidden)".into(),
            ));
        }
        None => out.push(mk("tavily", "warn", "no API key (optional)".into())),
    }
    // Change-008 engines (values hidden).
    for (name, key, hint) in [
        ("mojeek", &cfg.mojeek_api_key, "SEARCHSPOOL_MOJEEK_API_KEY"),
        (
            "marginalia",
            &cfg.marginalia_api_key,
            "SEARCHSPOOL_MARGINALIA_API_KEY",
        ),
        ("mwmbl", &cfg.mwmbl_api_key, "SEARCHSPOOL_ENABLE_MWMBL=1"),
    ] {
        match key {
            Some(_) => {
                any_backend = true;
                out.push(mk(name, "pass", "configured (value hidden)".into()));
            }
            None => out.push(mk(name, "warn", format!("not configured ({hint})"))),
        }
    }
    if cfg.enable_mwmbl && cfg.mwmbl_api_key.is_none() {
        any_backend = true;
    }
    // Tor transport (ADR-0015): validity only (no probe — the external
    // daemon is operator-managed; fetch-time failure is fail-closed).
    match &cfg.tor_socks5h {
        None => out.push(mk("tor", "pass", "disabled (default)".into())),
        Some(a) if crate::fetch::tor_proxy_valid(a) => out.push(mk(
            "tor",
            "pass",
            "configured (socks5h loopback; external tor daemon required)".into(),
        )),
        Some(_) => out.push(mk(
            "tor",
            "fail",
            "invalid SEARCHSPOOL_TOR_SOCKS5H (need socks5h://127.0.0.1:<port>); fetches will fail closed"
                .into(),
        )),
    }
    }
    if cfg.allow_unofficial_scrape {
        any_backend = true;
        out.push(mk(
            "ddg_unofficial",
            "warn",
            "ENABLED via SEARCHSPOOL_ALLOW_UNOFFICIAL_SCRAPE (unofficial, may be blocked)".into(),
        ));
    } else {
        out.push(mk("ddg_unofficial", "pass", "disabled (default)".into()));
    }
    if !any_backend {
        out.push(mk(
            "backend",
            "fail",
            "no search backend configured — searches will error until one is set (see README)"
                .into(),
        ));
    } else {
        out.push(mk(
            "backend",
            "pass",
            "at least one backend configured".into(),
        ));
    }
    // Daemon lock state
    match daemon_status(&cfg.cache_dir) {
        DaemonStatus::Running(pid) => {
            out.push(mk("daemon", "pass", format!("running (pid {pid})")))
        }
        DaemonStatus::Stale(pid) => out.push(mk(
            "daemon",
            "warn",
            format!("stale lock/pidfile for dead pid {pid}"),
        )),
        DaemonStatus::Stopped => out.push(mk(
            "daemon",
            "warn",
            "not running (stdio spawn by MCP client is normal)".into(),
        )),
    }
    out.push(mk(
        "robots",
        if cfg.respect_robots { "pass" } else { "warn" },
        if cfg.respect_robots {
            "respect_robots=on".into()
        } else {
            "respect_robots=OFF (SEARCHSPOOL_RESPECT_ROBOTS=0)".into()
        },
    ));
    out.push(mk(
        "private_addrs",
        if cfg.allow_private_addrs {
            "warn"
        } else {
            "pass"
        },
        if cfg.allow_private_addrs {
            "allow_private_addrs=ON (dev only — SSRF guard weakened)".into()
        } else {
            "allow_private_addrs=off".into()
        },
    ));
    out
}

pub async fn searxng_reachable(client: &reqwest::Client, base: &str) -> (&'static str, String) {
    let url = format!("{}/healthz", base.trim_end_matches('/'));
    match tokio::time::timeout(Duration::from_secs(2), client.get(&url).send()).await {
        Ok(Ok(resp)) => {
            let code = resp.status().as_u16();
            if resp.status().is_success() {
                ("pass", format!("HTTP {code}"))
            } else {
                // Server responded but not healthy (bot wall, auth, 5xx):
                // warn here; doctor escalates to fail only when no other
                // healthy backend path exists.
                ("warn", format!("HTTP {code} (reachable but not healthy)"))
            }
        }
        Ok(Err(e)) => (
            "fail",
            format!(
                "request failed ({})",
                if e.is_timeout() {
                    "timeout"
                } else {
                    "connect error"
                }
            ),
        ),
        Err(_) => ("fail", "timed out after 2s".into()),
    }
}

pub fn opencode_snippet() -> String {
    "{\n  \"$schema\": \"https://opencode.ai/config.json\",\n  \"mcp\": {\n    \"servers\": {\n      \"searchspool\": {\n        \"type\": \"local\",\n        \"command\": [\"searchspool\"],\n        \"environment\": {\n          \"SEARCHSPOOL_SEARXNG_URL\": \"{env:SEARCHSPOOL_SEARXNG_URL}\"\n        }\n      }\n    }\n  }\n}\n".to_string()
}

pub fn claude_snippet() -> String {
    "{\n  \"mcpServers\": {\n    \"searchspool\": {\n      \"command\": \"searchspool\",\n      \"env\": {\n        \"SEARCHSPOOL_SEARXNG_URL\": \"http://127.0.0.1:8888\"\n      }\n    }\n  }\n}\n".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn temp_dir(tag: &str) -> PathBuf {
        // Uniquified per call (pid + counter + timestamp): pid-only keys
        // collide after pid reuse / leftover dirs from crashed runs,
        // the suspected daemon-lock flake source (Lane A investigation:
        // 23 consecutive local runs passed; kernel flock arbitration
        // itself verified sound). Never share a lock dir across runs.
        use std::sync::atomic::{AtomicU64, Ordering};
        static CTR: AtomicU64 = AtomicU64::new(0);
        let n = CTR.fetch_add(1, Ordering::Relaxed);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let d = std::env::temp_dir().join(format!(
            "searchspool-daemon-test-{}-{tag}-{n}-{nanos}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    #[test]
    fn singleton_lock_blocks_second_holder_and_recovers_stale() {
        let dir = temp_dir("lock");
        let _first = DaemonLock::acquire(&dir).unwrap();
        let err = DaemonLock::acquire(&dir).unwrap_err();
        assert!(err.contains("already running"), "{err}");
        // Stale: write a dead pid, remove held guard by dropping.
        drop(_first);
        std::fs::write(lock_path(&dir), "99999999\n").unwrap();
        // Kernel lock teardown after close is normally synchronous, but
        // under full-suite parallel load this acquire intermittently
        // (~5% of runs, never isolated) still observed the lock held
        // briefly — retry with a bounded grace window (test-only;
        // production acquire surfaces the error for the caller to retry).
        let mut second = None;
        for _ in 0..50 {
            match DaemonLock::acquire(&dir) {
                Ok(g) => {
                    second = Some(g);
                    break;
                }
                Err(_) => std::thread::sleep(std::time::Duration::from_millis(10)),
            }
        }
        let second = second.expect("acquire after drop must succeed within grace window");
        drop(second);
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn service_files_contain_binary_addr_and_env_names() {
        let dir = temp_dir("svc");
        let bin = Path::new("/usr/local/bin/searchspool");
        let envs = vec![(
            "SEARCHSPOOL_SEARXNG_URL".to_string(),
            "http://127.0.0.1:8888".to_string(),
        )];
        let p = install_service("launchd", &dir, bin, "127.0.0.1:8765", &dir, &envs).unwrap();
        let content = std::fs::read_to_string(&p).unwrap();
        assert!(
            content.contains("searchspool")
                && content.contains("serve-http")
                && content.contains("127.0.0.1:8765")
        );
        assert!(content.contains("SEARCHSPOOL_SEARXNG_URL"));
        let s = install_service("systemd", &dir, bin, "127.0.0.1:8765", &dir, &envs).unwrap();
        let content = std::fs::read_to_string(&s).unwrap();
        assert!(content.contains("ExecStart=") && content.contains("WantedBy=default.target"));
        let removed = uninstall_service("systemd", &dir).unwrap();
        assert!(!removed.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn systemd_secrets_split_into_atomic_0600_file() {
        let dir = temp_dir("secrets");
        let bin = Path::new("/usr/local/bin/searchspool");
        let envs = vec![
            (
                "SEARCHSPOOL_HTTP_TOKEN".to_string(),
                "s3cr3t-token-value".to_string(),
            ),
            (
                "SEARCHSPOOL_SEARXNG_URL".to_string(),
                "http://127.0.0.1:8888".to_string(),
            ),
        ];
        let unit_path =
            install_service("systemd", &dir, bin, "127.0.0.1:8765", &dir, &envs).unwrap();
        let unit = std::fs::read_to_string(&unit_path).unwrap();
        assert!(
            !unit.contains("s3cr3t-token-value"),
            "secret must not be in unit: {unit}"
        );
        assert!(unit.contains("EnvironmentFile="), "{unit}");
        let sec_path = dir.join(".config/searchspool/secrets.env");
        let sec = std::fs::read_to_string(&sec_path).unwrap();
        assert!(
            sec.contains("SEARCHSPOOL_HTTP_TOKEN=s3cr3t-token-value"),
            "{sec}"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&sec_path).unwrap().permissions().mode();
            assert_eq!(
                mode & 0o777,
                0o600,
                "secrets.env must be 0600, got {mode:o}"
            );
            let umode = std::fs::metadata(&unit_path).unwrap().permissions().mode();
            assert_eq!(umode & 0o777, 0o600, "unit must be 0600, got {umode:o}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn snippets_use_env_refs_not_secret_values() {
        let oc = opencode_snippet();
        assert!(oc.contains("{env:SEARCHSPOOL_SEARXNG_URL}"));
        assert!(claude_snippet().contains("mcpServers"));
    }
    #[test]
    fn doctor_flags_missing_backend() {
        let cfg = Config::default();
        let checks = doctor_checks(&cfg);
        assert!(
            checks
                .iter()
                .any(|c| c.name == "backend" && c.status == "fail"),
            "{checks:?}"
        );
        let cfg2 = Config {
            searxng_urls: vec!["http://127.0.0.1:8888".into()],
            ..Default::default()
        };
        let checks2 = doctor_checks(&cfg2);
        assert!(
            checks2
                .iter()
                .any(|c| c.name == "backend" && c.status == "pass"),
            "{checks2:?}"
        );
        assert!(checks2
            .iter()
            .any(|c| c.name == "searxng" && c.status == "pass"));
    }
}
