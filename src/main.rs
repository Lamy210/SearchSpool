use clap::{Parser, Subcommand};
use searchspool::config::Config;
use searchspool::engine::Engine;
use searchspool::model::{Category, Mode};

#[derive(Parser)]
#[command(
    name = "searchspool",
    version,
    about = "Fast, light, local-first Web search MCP server"
)]
struct Cli {
    #[command(subcommand)]
    cmd: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Serve MCP over stdio (default)
    Serve,
    /// Serve MCP over Streamable HTTP (requires --features http; loopback default)
    #[command(name = "serve-http")]
    ServeHttp {
        #[arg(long, default_value = "127.0.0.1:8765")]
        addr: String,
    },
    /// One-shot web search (prints compact results)
    Search {
        query: Vec<String>,
        #[arg(long, default_value = "8")]
        count: usize,
        #[arg(long)]
        category: Option<String>,
        #[arg(long)]
        lang: Option<String>,
        #[arg(long)]
        mode: Option<String>,
        #[arg(long = "doc-version")]
        doc_version: Option<String>,
    },
    /// One-shot fetch (prints extracted, budget-trimmed text)
    Fetch {
        url: String,
        #[arg(long)]
        query: Option<String>,
        #[arg(long)]
        max_tokens: Option<usize>,
    },
    /// Benchmark harness (offline sections deterministic; --golden/--load-agents/--task/--live-search use the configured backend)
    Bench {
        #[arg(long = "live-search")]
        live_search: Option<String>,
        #[arg(long = "soak-secs")]
        soak_secs: Option<u64>,
        #[arg(long = "golden")]
        golden: Option<String>,
        #[arg(long = "load-agents")]
        load_agents: Option<usize>,
        #[arg(long = "bigdb")]
        bigdb_mb: Option<u64>,
        #[arg(long = "task")]
        task: Option<String>,
        #[arg(long = "fts-compare")]
        fts_compare: bool,
    },
    /// Environment/doctor checks (backends, cache, daemon, reachability)
    Doctor,
    /// Print/write MCP client config snippets (OpenCode/Claude)
    Setup {
        #[arg(long = "searxng-url")]
        searxng_url: Option<String>,
        #[arg(long = "write-opencode")]
        write_opencode: Option<std::path::PathBuf>,
        #[arg(long = "write-claude")]
        write_claude: Option<std::path::PathBuf>,
        /// Overwrite existing snippet target files
        #[arg(long)]
        force: bool,
    },
    /// Manage the shared HTTP daemon (start/stop/status/restart)
    Daemon {
        #[command(subcommand)]
        cmd: DaemonCmd,
    },
    /// Install/uninstall an OS service definition (launchd/systemd user)
    Service {
        #[command(subcommand)]
        cmd: ServiceCmd,
    },
    /// JSON metrics snapshot (no secrets, no queries recorded).
    /// Engine counters are per-process; when the daemon is running its
    /// live health counters are included under `daemon_health`.
    Stats {
        #[arg(long, default_value = "127.0.0.1:8765")]
        addr: String,
    },
    /// Cache statistics
    CacheStats,
    /// Delete expired cache + search entries
    Prune,
}

#[derive(Subcommand)]
enum DaemonCmd {
    /// Start daemon detached (serve-http)
    Start {
        #[arg(long, default_value = "127.0.0.1:8765")]
        addr: String,
    },
    /// Stop the running daemon (SIGTERM, then SIGKILL after 5s)
    Stop,
    /// Show daemon status
    Status,
    /// Restart the daemon
    Restart {
        #[arg(long, default_value = "127.0.0.1:8765")]
        addr: String,
    },
}

#[derive(Subcommand)]
enum ServiceCmd {
    /// Generate and install the service definition for the current user
    Install {
        /// launchd | systemd
        #[arg(long, default_value = "launchd")]
        target: String,
        #[arg(long, default_value = "127.0.0.1:8765")]
        addr: String,
        #[arg(long = "home-dir", hide = true)]
        home_dir: Option<std::path::PathBuf>,
        /// Also load/enable the service now (launchctl bootstrap / systemctl --user enable --now)
        #[arg(long)]
        load: bool,
    },
    /// Remove the installed service definition
    Uninstall {
        #[arg(long, default_value = "launchd")]
        target: String,
        #[arg(long = "home-dir", hide = true)]
        home_dir: Option<std::path::PathBuf>,
    },
}

fn init_logging() {
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::util::SubscriberInitExt;
    let filter =
        tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into());
    // Logs MUST go to stderr: stdout is the MCP stdio transport.
    let _ = tracing_subscriber::registry()
        .with(filter)
        .with(tracing_subscriber::fmt::layer().with_writer(std::io::stderr))
        .try_init();
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    init_logging();
    let cfg = Config::from_env();
    let cmd = cli.cmd.unwrap_or(Cmd::Serve);

    match cmd {
        Cmd::Serve => {
            use rmcp::ServiceExt;
            let engine = Engine::build(cfg)?;
            tracing::info!(backends = ?engine.backend_names(), "searchspool stdio serving");
            let server = searchspool::mcp::SearchSpoolServer::new(engine);
            let service = server.serve(rmcp::transport::stdio()).await?;
            service.waiting().await?;
        }
        Cmd::ServeHttp { addr } => {
            serve_http(cfg, addr).await?;
        }
        Cmd::Search {
            query,
            count,
            category,
            lang,
            mode,
            doc_version,
        } => {
            let engine = Engine::build(cfg)?;
            let q = query.join(" ");
            let out = engine
                .web_search(
                    &q,
                    Some(count),
                    Category::parse(category.as_deref()),
                    lang.as_deref(),
                    Mode::parse(mode.as_deref()),
                    None,
                    doc_version.as_deref(),
                )
                .await
                .map_err(|e| anyhow::anyhow!(e))?;
            eprintln!("[cache_hit={} tokens~{}]", out.cache_hit, out.tokens_est);
            println!("{}", out.text);
        }
        Cmd::Fetch {
            url,
            query,
            max_tokens,
        } => {
            let engine = Engine::build(cfg)?;
            let out = engine
                .web_fetch(&url, query.as_deref(), max_tokens, None)
                .await
                .map_err(|e| anyhow::anyhow!(e))?;
            eprintln!(
                "[{} tokens~{} total~{}]",
                if out.from_cache { "cached" } else { "fresh" },
                out.tokens_est,
                out.total_tokens_est
            );
            println!("{}", out.text);
        }
        Cmd::Bench {
            live_search,
            soak_secs,
            golden,
            load_agents,
            bigdb_mb,
            task,
            fts_compare,
        } => {
            // Isolated throwaway cache so bench never pollutes the real one.
            let mut cfg = cfg;
            cfg.cache_dir =
                std::env::temp_dir().join(format!("searchspool-bench-{}", std::process::id()));
            let engine = Engine::build_in_memory(cfg)?;
            searchspool::bench::run_bench(
                engine,
                live_search.as_deref(),
                soak_secs,
                golden.as_deref(),
                load_agents,
                bigdb_mb,
                task.as_deref(),
                fts_compare,
            )
            .await?
        }
        Cmd::Doctor => {
            let mut checks = searchspool::daemon::doctor_checks(&cfg);
            if !cfg.searxng_urls.is_empty() {
                let client = reqwest::Client::builder()
                    .timeout(std::time::Duration::from_secs(3))
                    .no_proxy()
                    .build()
                    .unwrap_or_default();
                for url in &cfg.searxng_urls {
                    let host = url::Url::parse(url)
                        .ok()
                        .and_then(|u| u.host_str().map(|h| h.to_string()))
                        .unwrap_or_else(|| "configured".into());
                    let (status, detail) =
                        searchspool::daemon::searxng_reachable(&client, url).await;
                    checks.push(searchspool::daemon::DoctorCheck {
                        name: format!("searxng_reachable:{host}"),
                        status: status.to_string(),
                        detail,
                    });
                }
            }
            // Escalate: SearXNG warnings become a fail only when NO healthy
            // backend path remains (another reachable instance or a keyed API).
            let healthy_elsewhere = cfg.brave_api_key.is_some()
                || cfg.tavily_api_key.is_some()
                || cfg.mojeek_api_key.is_some()
                || cfg.marginalia_api_key.is_some()
                || cfg.enable_mwmbl
                || cfg.mwmbl_api_key.is_some()
                || checks
                    .iter()
                    .filter(|c| c.name.starts_with("searxng_reachable:"))
                    .any(|c| c.status == "pass");
            if !healthy_elsewhere {
                for c in checks.iter_mut() {
                    if c.name.starts_with("searxng_reachable:") && c.status == "warn" {
                        c.status = "fail".into();
                        c.detail.push_str(" (no other healthy backend)");
                        break;
                    }
                }
            }
            let mut failed = 0;
            for c in &checks {
                if c.status == "fail" {
                    failed += 1;
                }
                println!("[{}] {}: {}", c.status, c.name, c.detail);
            }
            if failed > 0 {
                std::process::exit(1);
            }
        }
        Cmd::Setup {
            searxng_url,
            write_opencode,
            write_claude,
            force,
        } => {
            let oc = searchspool::daemon::opencode_snippet();
            let mut cl = searchspool::daemon::claude_snippet();
            if let Some(u) = &searxng_url {
                // Never write userinfo credentials into snippets: strip them
                // (with a warning) and keep the OpenCode {env:} reference.
                let display = match url::Url::parse(u) {
                    Ok(mut parsed) => {
                        let has_query = parsed.query().map(|q| !q.is_empty()).unwrap_or(false);
                        if !parsed.username().is_empty()
                            || parsed.password().is_some()
                            || has_query
                            || parsed.fragment().is_some()
                        {
                            eprintln!("warning: --searxng-url credentials/query stripped for snippets — store secrets only in the server environment");
                            let _ = parsed.set_username("");
                            let _ = parsed.set_password(None);
                            parsed.set_query(None);
                            parsed.set_fragment(None);
                        }
                        parsed.to_string().trim_end_matches('/').to_string()
                    }
                    Err(_) => u.clone(),
                };
                cl = cl.replace("http://127.0.0.1:8888", &display);
                eprintln!("note: export SEARCHSPOOL_SEARXNG_URL in the server environment (address: {display})");
            }
            let write_snippet = |path: &std::path::Path, content: &str| -> anyhow::Result<()> {
                if path.exists() && !force {
                    anyhow::bail!(
                        "refusing to overwrite existing {} (pass --force)",
                        path.display()
                    );
                }
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                std::fs::write(path, content)?;
                println!("wrote {}", path.display());
                Ok(())
            };
            match &write_opencode {
                Some(path) => write_snippet(path, &oc)?,
                None => println!("--- OpenCode (opencode.jsonc) ---\n{oc}"),
            }
            match &write_claude {
                Some(path) => write_snippet(path, &cl)?,
                None => println!("--- Claude Code / Cursor (mcpServers) ---\n{cl}"),
            }
            println!("Or register directly: opencode mcp add searchspool --env SEARCHSPOOL_SEARXNG_URL=http://127.0.0.1:8888 -- searchspool");
        }
        Cmd::Daemon { cmd } => {
            use searchspool::daemon::{daemon_start, daemon_status, daemon_stop, DaemonStatus};
            match cmd {
                DaemonCmd::Start { addr } => {
                    let pid =
                        daemon_start(&addr, &cfg.cache_dir).map_err(|e| anyhow::anyhow!(e))?;
                    println!(
                        "searchspool daemon started pid={pid} addr={addr} log={}",
                        searchspool::daemon::log_path(&cfg.cache_dir).display()
                    );
                }
                DaemonCmd::Stop => {
                    daemon_stop(&cfg.cache_dir).map_err(|e| anyhow::anyhow!(e))?;
                    println!("searchspool daemon stopped");
                }
                DaemonCmd::Status => match daemon_status(&cfg.cache_dir) {
                    DaemonStatus::Running(pid) => println!("running pid={pid}"),
                    DaemonStatus::Stale(pid) => println!("stale (pid {pid} not alive)"),
                    DaemonStatus::Stopped => println!("not running"),
                },
                DaemonCmd::Restart { addr } => {
                    let _ = daemon_stop(&cfg.cache_dir);
                    let pid =
                        daemon_start(&addr, &cfg.cache_dir).map_err(|e| anyhow::anyhow!(e))?;
                    println!("searchspool daemon restarted pid={pid} addr={addr}");
                }
            }
        }
        Cmd::Service { cmd } => {
            let home = std::env::var("HOME")
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|_| std::path::PathBuf::from("."));
            match cmd {
                ServiceCmd::Install {
                    target,
                    addr,
                    home_dir,
                    load,
                } => {
                    let home = home_dir.unwrap_or(home);
                    let binary = std::env::current_exe()?;
                    if !searchspool::daemon::binary_supports_http(&binary) {
                        eprintln!("warning: this binary does not appear built with --features http; the service will fail to start — rebuild with `cargo build --release --features http`");
                    }
                    let envs = searchspool::daemon::collect_service_env();
                    let path = searchspool::daemon::install_service(
                        &target,
                        &home,
                        &binary,
                        &addr,
                        &cfg.cache_dir,
                        &envs,
                    )
                    .map_err(|e| anyhow::anyhow!(e))?;
                    println!(
                        "installed {} service definition: {}",
                        target,
                        path.display()
                    );
                    if load {
                        match target.as_str() {
                            "launchd" => {
                                let uid_out = std::process::Command::new("id")
                                    .arg("-u")
                                    .output()
                                    .map_err(|e| anyhow::anyhow!("id -u: {e}"))?;
                                let uid =
                                    String::from_utf8_lossy(&uid_out.stdout).trim().to_string();
                                if uid.is_empty() || !uid.chars().all(|c| c.is_ascii_digit()) {
                                    anyhow::bail!("could not determine uid via `id -u`");
                                }
                                let st = std::process::Command::new("launchctl")
                                    .args([
                                        "bootstrap",
                                        &format!("gui/{uid}"),
                                        &path.to_string_lossy(),
                                    ])
                                    .status()
                                    .map_err(|e| anyhow::anyhow!("launchctl: {e}"))?;
                                if !st.success() {
                                    anyhow::bail!(
                                        "launchctl bootstrap gui/{uid} {} failed: {st}",
                                        path.display()
                                    );
                                }
                                println!("launchd service loaded (gui/{uid})");
                            }
                            "systemd" => {
                                let st = std::process::Command::new("systemctl")
                                    .args(["--user", "daemon-reload"])
                                    .status()
                                    .map_err(|e| anyhow::anyhow!("systemctl: {e}"))?;
                                if !st.success() {
                                    anyhow::bail!("systemctl --user daemon-reload failed: {st}");
                                }
                                let st2 = std::process::Command::new("systemctl")
                                    .args(["--user", "enable", "--now", "searchspool"])
                                    .status()
                                    .map_err(|e| anyhow::anyhow!("systemctl: {e}"))?;
                                if !st2.success() {
                                    anyhow::bail!(
                                        "systemctl --user enable --now searchspool failed: {st2}"
                                    );
                                }
                                println!("systemd user service enabled and started");
                            }
                            _ => {}
                        }
                    } else if target == "launchd" {
                        println!(
                            "load with: launchctl bootstrap gui/$(id -u) {}",
                            path.display()
                        );
                    } else {
                        println!("load with: systemctl --user daemon-reload && systemctl --user enable --now searchspool");
                    }
                }
                ServiceCmd::Uninstall { target, home_dir } => {
                    let home = home_dir.unwrap_or(home);
                    let path = searchspool::daemon::uninstall_service(&target, &home)
                        .map_err(|e| anyhow::anyhow!(e))?;
                    println!("removed {}", path.display());
                }
            }
        }
        Cmd::Stats { addr } => {
            let cache_dir = cfg.cache_dir.clone();
            let engine = Engine::build(cfg)?;
            let daemon_running = matches!(
                searchspool::daemon::daemon_status(&cache_dir),
                searchspool::daemon::DaemonStatus::Running(_)
            );
            let daemon_health: Option<serde_json::Value> = if daemon_running {
                let client = reqwest::Client::builder()
                    .timeout(std::time::Duration::from_secs(2))
                    .no_proxy()
                    .build()
                    .unwrap_or_default();
                match client.get(format!("http://{addr}/healthz")).send().await {
                    Ok(resp) => resp.json().await.ok(),
                    Err(_) => None,
                }
            } else {
                None
            };
            let snap = engine.metrics_snapshot();
            let mut v = serde_json::to_value(&snap)?;
            if let Some(obj) = v.as_object_mut() {
                obj.insert("daemon_running".into(), serde_json::json!(daemon_running));
                obj.insert(
                    "daemon_health".into(),
                    daemon_health.unwrap_or(serde_json::Value::Null),
                );
                obj.insert(
                    "note".into(),
                    serde_json::json!(
                        "engine counters are per-process (this CLI process unless daemon_health is present); cache/db figures are shared on-disk state"
                    ),
                );
            }
            println!("{}", serde_json::to_string_pretty(&v)?);
        }
        Cmd::CacheStats => {
            let engine = Engine::build(cfg)?;
            let s = engine.stats();
            println!(
                "pages={} searches={} db_bytes={} live_bytes={} wal_bytes={} expired_searches={} backends={}",
                s.pages,
                s.searches,
                s.db_bytes,
                s.live_bytes,
                s.wal_bytes,
                s.expired_searches,
                engine.backend_names().join(",")
            );
        }
        Cmd::Prune => {
            let engine = Engine::build(cfg)?;
            engine.prune();
            println!("pruned expired entries");
        }
    }
    Ok(())
}

#[cfg(feature = "http")]
async fn serve_http(cfg: Config, addr: String) -> anyhow::Result<()> {
    use axum::response::IntoResponse as _;
    use rmcp::transport::streamable_http_server::{
        session::local::LocalSessionManager, StreamableHttpServerConfig, StreamableHttpService,
    };
    use std::net::SocketAddr;

    let bind: SocketAddr = addr.parse()?;
    let is_loopback = bind.ip().is_loopback();
    let token = std::env::var("SEARCHSPOOL_HTTP_TOKEN")
        .ok()
        .filter(|s| !s.is_empty());
    if !is_loopback && token.is_none() {
        anyhow::bail!("refusing non-loopback bind without SEARCHSPOOL_HTTP_TOKEN (set a bearer token or bind 127.0.0.1)");
    }
    let allowed_hosts: Vec<String> = {
        let mut v = vec![
            bind.to_string(),
            format!("localhost:{}", bind.port()),
            format!("127.0.0.1:{}", bind.port()),
            format!("[::1]:{}", bind.port()),
        ];
        if let Ok(extra) = std::env::var("SEARCHSPOOL_HTTP_ALLOWED_HOSTS") {
            v.extend(extra.split(',').map(|s| s.trim().to_string()));
        }
        v
    };
    // Singleton lock (Runtime lane): only one daemon per cache dir.
    // Held until axum exits; removed on drop if the pid still matches.
    let _daemon_lock =
        searchspool::daemon::DaemonLock::acquire(&cfg.cache_dir).map_err(|e| anyhow::anyhow!(e))?;
    let engine = Engine::build(cfg)?;
    let ct = tokio_util::sync::CancellationToken::new();
    let engine_for_service = engine.clone();
    let service = StreamableHttpService::new(
        move || {
            Ok(searchspool::mcp::SearchSpoolServer::new(
                engine_for_service.clone(),
            ))
        },
        LocalSessionManager::default().into(),
        StreamableHttpServerConfig::default().with_cancellation_token(ct.child_token()),
    );
    // Host/Origin allowlist + bearer token (DNS-rebinding guard). The
    // decision logic lives in mcp::http_request_allowed (unit-tested);
    // here we only map it to 401 vs 403 preserving prior behaviour:
    // bad host/origin -> 403, missing/wrong token -> 401 (when host ok).
    let host_allowed = allowed_hosts.clone();
    let guard = move |req: axum::extract::Request, next: axum::middleware::Next| {
        let allowed = allowed_hosts.clone();
        let token = token.clone();
        async move {
            let host = req
                .headers()
                .get(axum::http::header::HOST)
                .and_then(|v| v.to_str().ok())
                .map(|s| s.to_string());
            let origin = req
                .headers()
                .get(axum::http::header::ORIGIN)
                .and_then(|v| v.to_str().ok())
                .map(|s| s.to_string());
            let auth = req
                .headers()
                .get(axum::http::header::AUTHORIZATION)
                .and_then(|v| v.to_str().ok())
                .map(|s| s.to_string());
            let host_origin_ok = searchspool::mcp::http_request_allowed(
                host.as_deref(),
                origin.as_deref(),
                None,
                &allowed,
                None,
            );
            if !host_origin_ok {
                return axum::http::StatusCode::FORBIDDEN.into_response();
            }
            if !searchspool::mcp::http_request_allowed(
                host.as_deref(),
                origin.as_deref(),
                auth.as_deref(),
                &allowed,
                token.as_deref(),
            ) {
                return axum::http::StatusCode::UNAUTHORIZED.into_response();
            }
            next.run(req).await
        }
    };
    // Health endpoint: Host/Origin-guarded (no token — liveness only),
    // served from atomics (no DB lock, no process spawn, no URLs).
    let health_engine = engine.clone();
    let health = move || {
        let e = health_engine.clone();
        async move { axum::Json(e.health_snapshot()) }
    };
    let host_guard = move |req: axum::extract::Request, next: axum::middleware::Next| {
        let allowed = host_allowed.clone();
        async move {
            let host = req
                .headers()
                .get(axum::http::header::HOST)
                .and_then(|v| v.to_str().ok());
            let origin = req
                .headers()
                .get(axum::http::header::ORIGIN)
                .and_then(|v| v.to_str().ok());
            if searchspool::mcp::http_request_allowed(host, origin, None, &allowed, None) {
                next.run(req).await
            } else {
                axum::http::StatusCode::FORBIDDEN.into_response()
            }
        }
    };
    let router = axum::Router::new()
        .route("/healthz", axum::routing::get(health))
        .layer(axum::middleware::from_fn(host_guard))
        .merge(
            axum::Router::new()
                .route_service("/mcp", service)
                .layer(axum::middleware::from_fn(guard)),
        );
    let listener = tokio::net::TcpListener::bind(bind).await?;
    tracing::info!(%bind, loopback = is_loopback, "searchspool streamable-http serving at /mcp");
    #[cfg(unix)]
    let mut sigterm = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    axum::serve(listener, router)
        .with_graceful_shutdown(async move {
            #[cfg(unix)]
            {
                tokio::select! {
                    _ = tokio::signal::ctrl_c() => {}
                    _ = sigterm.recv() => {}
                }
            }
            #[cfg(not(unix))]
            {
                let _ = tokio::signal::ctrl_c().await;
            }
            ct.cancel();
        })
        .await?;
    Ok(())
}

#[cfg(not(feature = "http"))]
async fn serve_http(_cfg: Config, _addr: String) -> anyhow::Result<()> {
    anyhow::bail!("Streamable HTTP transport requires building with --features http (cargo build --features http)")
}
