//! CosmicFace main binary: config → catalog → store → upstream → queue/worker → HTTP server.

use std::sync::Arc;

use anyhow::Context;
use clap::{Parser, Subcommand};
use cf_core::{Catalog, Config};

use cf_jobs::{EventBus, Queue, WorkerPool};
use cf_storage::{LocalStore, BlobStore};
use tracing::info;

#[derive(Parser)]
#[command(name = "cosmicface", version, about = "A Hugging Face mirror on your own network")]
struct Cli {
    /// Config file (default: ~/.config/cosmicface/cosmicface.toml)
    #[arg(short, long, global = true)]
    config: Option<std::path::PathBuf>,

    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Rebuilds the catalog from the manifest/meta JSON files in the store.
    Reindex,
    /// Cleans up leftover `_tmp` files.
    CleanupTmp {
        /// Age limit (seconds); default 86400 (1 day).
        #[arg(long, default_value_t = 86400)]
        max_age: i64,
    },
    /// Produces the Argon2 digest of the dashboard password (reads the password from stdin).
    /// For setting `COSMICFACE_ADMIN_PASSWORD_HASH` in Docker/Coolify.
    HashPassword,
    /// Resets a user's dashboard password to a new random one (recovery flow).
    /// Prints the new password once; safe to run while the server is up.
    ResetPassword {
        /// Username (default: admin).
        #[arg(default_value = "admin")]
        username: String,
    },
    /// Runs the server (default).
    Serve,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,tower_http=warn,sqlx=warn,hyper=warn,reqwest=warn,h2=warn".into()),
        )
        .init();

    let cli = Cli::parse();
    // Docker/Coolify: the config path can also be given via the environment.
    let config_path = cli.config.clone().or_else(|| {
        std::env::var("COSMICFACE_CONFIG")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .map(std::path::PathBuf::from)
    });
    let mut config = Config::load(config_path.as_deref())?;
    config.apply_env()?;

    // Pure helper command: runs without opening the store/catalog.
    if matches!(cli.command, Some(Command::HashPassword)) {
        use std::io::Read;
        let mut pw = String::new();
        std::io::stdin().read_to_string(&mut pw)?;
        let hash = cf_auth::Auth::hash_password(pw.trim_end_matches(['\r', '\n']))?;
        println!("{hash}");
        return Ok(());
    }

    // Password reset: opens only the catalog — no storage root creation, no store
    // init, no seed. Safe to run while the server is up (no job recovery).
    if let Some(Command::ResetPassword { username }) = cli.command {
        let base = std::env::current_dir()?;
        let root = config.storage_root(&base);
        let db_path = config.db_path(&root);
        anyhow::ensure!(
            db_path.is_file(),
            "catalog database not found at {} — check COSMICFACE_DB_PATH / storage config",
            db_path.display()
        );
        let catalog = Catalog::open(&db_path).await?;
        let name = username.trim().to_lowercase();
        let password = cf_auth::reset_password(&catalog, &name).await?;
        // The password goes to stdout only — never through tracing.
        println!("Password reset for user \"{name}\".");
        println!("New password: {password}");
        println!("Sign in with it and change it under account settings.");
        println!("Existing sessions of this user are signed out; API tokens keep working.");
        return Ok(());
    }

    let base = std::env::current_dir()?;
    let root = config.storage_root(&base);
    std::fs::create_dir_all(&root)?;

    // Store backend (Phase 1: local).
    let store = Arc::new(LocalStore::new(root.clone()));
    store.init().await.context("store folders could not be prepared")?;

    // Catalog. If an old database from the rename remains, it is moved.
    let db_path = config.db_path(&root);
    if !db_path.exists() {
        let (_, legacy) = cf_core::Config::legacy_paths();
        if let Some(old) = legacy.iter().find(|p| p.is_file()) {
            if let Some(parent) = db_path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            match std::fs::rename(old, &db_path) {
                Ok(_) => tracing::info!(from = %old.display(), "old catalog database moved"),
                Err(e) => tracing::warn!("old database could not be moved: {e}"),
            }
        }
    }
    let catalog = Catalog::open(&db_path).await?;
    // Return unfinished jobs to the queue — only when the server starts: maintenance
    // commands like `reindex` must not reset a running server's jobs and cause duplicate downloads.
    if matches!(cli.command, None | Some(Command::Serve)) {
        catalog.recover_running_jobs().await?;
    }

    // Upstream client.
    // Dashboard password: if the environment variable is set it takes precedence
    // over the digest in the configuration (for passing the password via ENV in
    // Docker/Coolify). The plain password is hashed on every startup.
    seed_admin(&catalog, &config).await?;
    let auth = cf_auth::Auth::open(
        catalog.clone(),
        config.auth.require_tokens,
        config.auth.api_tokens.clone(),
    )
    .await?;

    let client = Arc::new(
        cf_upstream::Client::new(
            &config.upstream.endpoint,
            config.upstream.token.clone(),
            config.upstream.proxy.as_deref(),
            &config.upstream.user_agent,
        )?,
    );

    let events = Arc::new(EventBus::new(catalog.clone()));
    let queue = Arc::new(Queue::new(catalog.clone(), events.clone()));
    let workers = Arc::new(WorkerPool::new(
        queue.clone(),
        catalog.clone(),
        store.clone(),
        client.clone(),
        events.clone(),
        config.jobs.concurrency,
        config.jobs.segments,
        config.bandwidth_bytes(),
    ));

    // Run the command.
    match cli.command.unwrap_or(Command::Serve) {
        // Handled early above; never reached here.
        Command::HashPassword => unreachable!(),
        Command::ResetPassword { .. } => unreachable!(),
        Command::Reindex => {
            let report = cf_storage::reindex::reindex(&catalog, store.as_ref()).await?;
            println!(
                "reindex: {} repos, {} revisions, {} files, {} (skipped {} without stored files, removed {} stale)",
                report.repos,
                report.revisions,
                report.files,
                cf_core::util::human_size(report.bytes),
                report.skipped,
                report.removed
            );
        }
        Command::CleanupTmp { max_age } => {
            let freed = store.cleanup_tmp(max_age).await?;
            println!("cleaned up: {}", cf_core::util::human_size(freed));
        }
        Command::Serve => {
            let handles = workers.clone().spawn();
            let app = build_app(
                catalog.clone(),
                store.clone(),
                events.clone(),
                queue.clone(),
                client.clone(),
                Arc::new(config.clone()),
                auth,
            )
            .await?;
            let addr = format!("{}:{}", config.server.host, config.server.port);
            let listener = tokio::net::TcpListener::bind(&addr).await?;
            info!("CosmicFace listening: http://{addr}");
            // Signals when the shutdown signal arrives: open SSE connections (live panel)
            // never end, so graceful shutdown could wait forever; after 10 s the
            // connections are dropped without waiting (before Docker's SIGKILL at 30 s).
            let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
            let server = axum::serve(listener, app.into_make_service_with_connect_info::<std::net::SocketAddr>())
                .with_graceful_shutdown(async move {
                    // Ctrl+C or SIGTERM (docker stop / Coolify redeploy).
                    #[cfg(unix)]
                    let term = async {
                        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
                        {
                            Ok(mut sig) => {
                                sig.recv().await;
                            }
                            Err(e) => {
                                tracing::warn!("SIGTERM could not be watched: {e}");
                                std::future::pending::<()>().await;
                            }
                        }
                    };
                    #[cfg(not(unix))]
                    let term = std::future::pending::<()>();

                    tokio::select! {
                        _ = tokio::signal::ctrl_c() => {}
                        _ = term => {}
                    }
                    info!("shutting down…");
                    workers.shutdown();
                    let _ = stop_tx.send(());
                });
            tokio::select! {
                r = server => r?,
                _ = async {
                    if stop_rx.await.is_ok() {
                        tokio::time::sleep(std::time::Duration::from_secs(10)).await;
                    } else {
                        std::future::pending::<()>().await;
                    }
                } => {
                    tracing::warn!("open connections did not close within 10 s; exiting without waiting");
                }
            }
            for h in handles {
                h.abort();
            }
        }
    }
    Ok(())
}

/// Creates the first admin (when the user table is empty).
///
/// Source order: `COSMICFACE_ADMIN_PASSWORD` / `_HASH` (plain or PHC) →
/// `auth.admin_password_hash` from the old configuration. Username: `admin`
/// (changeable via `COSMICFACE_ADMIN_USERNAME`).
async fn seed_admin(catalog: &Catalog, config: &Config) -> anyhow::Result<()> {
    if catalog.count_users().await? > 0 {
        return Ok(());
    }
    let nonempty = |k: &str| std::env::var(k).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
    let hash = if let Some(pw) = nonempty("COSMICFACE_ADMIN_PASSWORD") {
        anyhow::ensure!(pw.chars().count() >= 8, "COSMICFACE_ADMIN_PASSWORD must be at least 8 characters");
        Some(cf_auth::Auth::hash_password_async(&pw).await?)
    } else if let Some(h) = nonempty("COSMICFACE_ADMIN_PASSWORD_HASH") {
        Some(h)
    } else {
        config.auth.admin_password_hash.clone().filter(|h| !h.trim().is_empty())
    };
    let Some(hash) = hash else {
        tracing::info!("no users — the panel will ask you to create an admin on first open");
        return Ok(());
    };
    let username = nonempty("COSMICFACE_ADMIN_USERNAME").unwrap_or_else(|| "admin".into());
    catalog.create_user(&username, &hash, cf_core::model::Role::Admin).await?;
    tracing::info!(user = %username, "admin account created (from environment/config password)");
    Ok(())
}

/// Merges all routers: web (SSR + dashboard API) + HF API + Ollama registry.
async fn build_app(
    catalog: Arc<Catalog>,
    store: Arc<LocalStore>,
    events: Arc<EventBus>,
    queue: Arc<Queue>,
    client: Arc<cf_upstream::Client>,
    config: Arc<Config>,
    auth: Arc<cf_auth::Auth>,
) -> anyhow::Result<axum::Router> {
    let updates = Arc::new(cf_maint::Updater {
        catalog: catalog.clone(),
        store: store.clone(),
        client: client.clone(),
        config: config.clone(),
    });
    // Daily silent check (warning only; no downloads). Off when 0.
    cf_maint::updates::spawn_scheduled(updates.clone(), events.clone(), config.updates.check_every_hours);
    let web_state = Arc::new(cf_web::app::WebState {
        catalog: catalog.clone(),
        store: store.clone(),
        events: events.clone(),
        queue: queue.clone(),
        upstream: client.clone(),
        config: config.clone(),
        auth: auth.clone(),
        maint: Arc::new(cf_maint::Maint {
            catalog: catalog.clone(),
            store: store.clone(),
            queue: queue.clone(),
            events: events.clone(),
            config: config.clone(),
        }),
        updates,
    });
    let hf_state = Arc::new(cf_hfapi::api::ApiState {
        catalog: catalog.clone(),
        store: store.clone(),
        events: events.clone(),
        queue: queue.clone(),
        auth: auth.clone(),
    });
    let ollama_state = Arc::new(cf_ollama::registry::ApiState {
        catalog: catalog.clone(),
        store: store.clone(),
        events: events.clone(),
        queue: queue.clone(),
        configs: Default::default(),
        auth: auth.clone(),
    });

    // Priority: /v2 (Ollama), then /api + resolve (HF), web last.
    // Routes use different prefixes to avoid clashes in Axum; resolve
    // `/{repo}/resolve/...` differs from the web routes (`/`, `/queue`, `/settings`,
    // `/dash/...`, `/assets/...`).
    let app = axum::Router::new()
        .merge(cf_ollama::router(ollama_state))
        .merge(cf_hfapi::router(hf_state))
        .merge(cf_web::router(web_state));

    Ok(app)
}
