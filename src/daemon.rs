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
use std::io::{Read, Write};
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

/// Singleton lock guard: held for the daemon's lifetime; removes the
/// lock file on drop if it still contains our pid.
#[derive(Debug)]
pub struct DaemonLock {
    path: PathBuf,
    pid: u32,
}

impl DaemonLock {
    pub fn acquire(cache_dir: &Path) -> Result<Self, String> {
        std::fs::create_dir_all(cache_dir).map_err(|e| format!("create cache dir: {e}"))?;
        let path = lock_path(cache_dir);
        for _attempt in 0..2 {
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(mut f) => {
                    let pid = std::process::id();
                    let _ = writeln!(f, "{pid}");
                    let _ = f.sync_all();
                    return Ok(Self { path, pid });
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    match read_pid_file(&path) {
                        Some(pid) if pid_alive(pid) => {
                            return Err(format!(
                                "daemon already running (pid {pid}, lock {})",
                                path.display()
                            ));
                        }
                        Some(_stale) => {
                            let _ = std::fs::remove_file(&path);
                            continue;
                        }
                        None => {
                            // Unreadable/empty lock: treat as stale.
                            let _ = std::fs::remove_file(&path);
                            continue;
                        }
                    }
                }
                Err(e) => return Err(format!("open lock file: {e}")),
            }
        }
        Err("could not acquire daemon lock (contended)".into())
    }
}

impl Drop for DaemonLock {
    fn drop(&mut self) {
        if read_pid_file(&self.path) == Some(self.pid) {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

pub fn daemon_status(cache_dir: &Path) -> DaemonStatus {
    match read_pid_file(&pid_path(cache_dir)).or_else(|| read_pid_file(&lock_path(cache_dir))) {
        Some(pid) if pid_alive(pid) => DaemonStatus::Running(pid),
        Some(pid) => DaemonStatus::Stale(pid),
        None => DaemonStatus::Stopped,
    }
}

/// Start the daemon detached (serve-http), logging to daemon.log.
/// Returns the child pid. The child itself acquires the singleton lock.
pub fn daemon_start(addr: &str, cache_dir: &Path) -> Result<u32, String> {
    match daemon_status(cache_dir) {
        DaemonStatus::Running(pid) => return Err(format!("daemon already running (pid {pid})")),
        DaemonStatus::Stale(_) => {
            let _ = std::fs::remove_file(lock_path(cache_dir));
            let _ = std::fs::remove_file(pid_path(cache_dir));
        }
        DaemonStatus::Stopped => {}
    }
    std::fs::create_dir_all(cache_dir).map_err(|e| format!("create cache dir: {e}"))?;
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
    let child = cmd.spawn().map_err(|e| format!("spawn daemon: {e}"))?;
    let pid = child.id();
    let _ = std::fs::write(pid_path(cache_dir), format!("{pid}\n"));
    // Give it a moment to acquire the lock / bind; fail loudly if it died.
    for _ in 0..20 {
        if pid_alive(pid) {
            // check lock ownership settled
            if read_pid_file(&lock_path(cache_dir)) == Some(pid) {
                return Ok(pid);
            }
        } else {
            return Err(format!(
                "daemon exited immediately; see {}",
                log_path(cache_dir).display()
            ));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    // Still alive but lock not visible: treat as started (bounded wait).
    if pid_alive(pid) {
        Ok(pid)
    } else {
        Err(format!(
            "daemon exited immediately; see {}",
            log_path(cache_dir).display()
        ))
    }
}

pub fn daemon_stop(cache_dir: &Path) -> Result<(), String> {
    let pid = match daemon_status(cache_dir) {
        DaemonStatus::Running(p) => p,
        DaemonStatus::Stale(_) => {
            let _ = std::fs::remove_file(lock_path(cache_dir));
            let _ = std::fs::remove_file(pid_path(cache_dir));
            return Ok(());
        }
        DaemonStatus::Stopped => return Err("daemon is not running".into()),
    };
    signal_pid(pid, "TERM")?;
    for _ in 0..50 {
        if !pid_alive(pid) {
            let _ = std::fs::remove_file(pid_path(cache_dir));
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    signal_pid(pid, "KILL")?;
    let _ = std::fs::remove_file(pid_path(cache_dir));
    Ok(())
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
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
            k.replace('"', ""),
            v.replace('"', "")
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

pub fn install_service(
    target: &str,
    home: &Path,
    binary: &Path,
    addr: &str,
    cache_dir: &Path,
    envs: &[(String, String)],
) -> Result<PathBuf, String> {
    let log = log_path(cache_dir);
    let (path, content) = match target {
        "launchd" => {
            let p = home.join("Library/LaunchAgents/com.lamy210.searchspool.plist");
            (p, launchd_plist(binary, addr, envs, &log))
        }
        "systemd" => {
            let p = home.join(".config/systemd/user/searchspool.service");
            (p, systemd_unit(binary, addr, envs, &log))
        }
        other => {
            return Err(format!(
                "unknown service target '{other}' (use launchd|systemd)"
            ))
        }
    };
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("create {}: {e}", parent.display()))?;
    }
    std::fs::write(&path, content).map_err(|e| format!("write {}: {e}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(path)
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
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(path),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            Err(format!("not installed: {}", path.display()))
        }
        Err(e) => Err(format!("remove {}: {e}", path.display())),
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
            let probe = cfg.cache_dir.join(".doctor-probe");
            match std::fs::write(&probe, "ok") {
                Ok(()) => {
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

pub async fn searxng_reachable(client: &reqwest::Client, base: &str) -> (bool, String) {
    let url = format!("{}/healthz", base.trim_end_matches('/'));
    match tokio::time::timeout(Duration::from_secs(2), client.get(&url).send()).await {
        Ok(Ok(resp)) => (true, format!("HTTP {}", resp.status().as_u16())),
        Ok(Err(e)) => (
            false,
            format!(
                "request failed ({})",
                if e.is_timeout() {
                    "timeout"
                } else {
                    "connect error"
                }
            ),
        ),
        Err(_) => (false, "timed out after 2s".into()),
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
        let d = std::env::temp_dir().join(format!(
            "searchspool-daemon-test-{}-{tag}",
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
        let second = DaemonLock::acquire(&dir).unwrap();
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
