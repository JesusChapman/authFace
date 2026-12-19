use clap::Parser;
use face_auth_core::storage::{EmbeddingStore, DEFAULT_METADATA_DIR};
use face_auth_core::{
    delete_profile, rename_profile, sync_user_metadata, user, EnrollProgress, FaceAuth,
    FaceAuthConfig,
};
use std::io::Write;
use std::path::Path;
use tracing_subscriber::{fmt, EnvFilter};

#[derive(Parser, Debug)]
#[command(
    name = "face-enroll",
    about = "Enrol, list, rename, improve, or revoke faces for IR authentication",
    after_help = "Templates live under a root-owned directory, so this must be run with sudo."
)]
struct Args {
    #[arg(short, long, help = "Username to manage (optional with --sync-metadata)")]
    user: Option<String>,

    #[arg(long, help = "Alias for the new or renamed face profile")]
    alias: Option<String>,

    #[arg(long, help = "Target face profile ID (used with --improve)")]
    id: Option<u32>,

    #[arg(short, long, help = "Number of frames to capture", default_value = "5")]
    frames: usize,

    #[arg(long, help = "Interval between frames (ms)", default_value = "400")]
    interval: u64,

    #[arg(long, help = "Camera device path (overrides config)")]
    device: Option<String>,

    #[arg(long, help = "Similarity threshold (overrides config)")]
    threshold: Option<f32>,

    #[arg(long, help = "Model path (overrides config)")]
    model: Option<String>,

    #[arg(long, help = "Embeddings directory (overrides config)")]
    embeddings_dir: Option<String>,

    #[arg(long, help = "Append captures to an existing face profile")]
    improve: bool,

    #[arg(long, help = "Replace all stored face profiles with one fresh capture")]
    replace: bool,

    #[arg(long, value_name = "ID", help = "Permanently revoke and delete a face profile")]
    delete: Option<u32>,

    #[arg(long, value_name = "ID", help = "Rename a face profile (requires --alias)")]
    rename: Option<u32>,

    #[arg(long, help = "List enrolled face profiles for --user")]
    list: bool,

    #[arg(long, help = "Regenerate non-sensitive UI metadata mirror under /var/lib/face-auth-meta")]
    sync_metadata: bool,

    #[arg(short, long, help = "Verbose output")]
    verbose: bool,
}

fn require_root(embeddings_dir: Option<&str>, hint: &str) -> anyhow::Result<()> {
    let euid = unsafe { libc::geteuid() };
    if euid != 0 && embeddings_dir.is_none() {
        anyhow::bail!(
            "template management accesses a root-owned store; re-run with:\n\
             \n    sudo {hint}\n\
             \nOr pass --embeddings-dir to use a directory you own."
        );
    }
    Ok(())
}

fn main() -> anyhow::Result<()> {
    let args = Args::parse();

    let filter = if args.verbose {
        EnvFilter::new("face_auth_core=debug,face_enroll=debug")
    } else {
        EnvFilter::new("face_auth_core=warn,face_enroll=info")
    };
    fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .init();

    let mut config = FaceAuthConfig::load()?;
    if let Some(device) = args.device {
        config.device = Some(device);
    }
    if let Some(model) = args.model {
        config.model_path = Some(model);
    }
    if let Some(ref dir) = args.embeddings_dir {
        config.embeddings_dir = Some(dir.clone());
    }
    if let Some(threshold) = args.threshold {
        config.threshold = Some(threshold);
    }
    config.validate()?;

    let embeddings_dir = config.embeddings_dir();
    let metadata_dir = Path::new(DEFAULT_METADATA_DIR);

    // Sync metadata for one user or all enrolled users (fast, no ONNX models).
    if args.sync_metadata {
        require_root(args.embeddings_dir.as_deref(), "face-enroll --sync-metadata")?;
        if let Some(ref raw_user) = args.user {
            let info = user::lookup(raw_user)?;
            let count = sync_user_metadata(&info.name, &embeddings_dir, metadata_dir)?;
            println!("Synced metadata for '{}' ({count} face(s))", info.name);
        } else if let Ok(entries) = std::fs::read_dir(&embeddings_dir) {
            for entry in entries.flatten() {
                if !entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                    continue;
                }
                if let Some(name) = entry.file_name().to_str() {
                    if let Ok(info) = user::lookup(name) {
                        if let Ok(count) =
                            sync_user_metadata(&info.name, &embeddings_dir, metadata_dir)
                        {
                            println!("Synced metadata for '{}' ({count} face(s))", info.name);
                        }
                    }
                }
            }
        }
        return Ok(());
    }

    let raw_user = args
        .user
        .as_deref()
        .ok_or_else(|| anyhow::anyhow!("--user <USER> is required"))?;
    let info = user::lookup(raw_user)?;

    if args.list {
        require_root(
            args.embeddings_dir.as_deref(),
            &format!("face-enroll --user {} --list", info.name),
        )?;
        match EmbeddingStore::load(&info.name, &embeddings_dir) {
            Ok(store) => {
                println!(
                    "Enrolled faces for '{}' ({}/{}):",
                    info.name,
                    store.profile_count(),
                    config.max_faces()
                );
                for p in &store.profiles {
                    println!("  #{:<2}  {:<24}  ({} captures)", p.id, p.alias, p.embeddings.len());
                }
            }
            Err(e)
                if matches!(
                    e.downcast_ref::<face_auth_core::error::FaceAuthError>(),
                    Some(face_auth_core::error::FaceAuthError::NoEmbeddings)
                ) =>
            {
                println!("No enrolled faces for '{}'", info.name);
            }
            Err(e) => return Err(e),
        }
        return Ok(());
    }

    if let Some(id) = args.delete {
        require_root(
            args.embeddings_dir.as_deref(),
            &format!("face-enroll --user {} --delete {id}", info.name),
        )?;
        let removed = delete_profile(&info.name, id, &embeddings_dir)?;
        println!(
            "Revoked face #{} '{}' ({} captures removed) for '{}'",
            removed.id,
            removed.alias,
            removed.embeddings.len(),
            info.name
        );
        return Ok(());
    }

    if let Some(id) = args.rename {
        require_root(
            args.embeddings_dir.as_deref(),
            &format!("face-enroll --user {} --rename {id} --alias \"New Name\"", info.name),
        )?;
        let new_alias = args
            .alias
            .as_deref()
            .ok_or_else(|| anyhow::anyhow!("--rename requires --alias <NAME>"))?;
        rename_profile(&info.name, id, new_alias, &embeddings_dir)?;
        println!("Renamed face #{id} to '{}' for '{}'", new_alias.trim(), info.name);
        return Ok(());
    }

    if args.frames == 0 {
        anyhow::bail!("--frames must be at least 1");
    }

    require_root(
        args.embeddings_dir.as_deref(),
        &format!(
            "face-enroll --user {}{}",
            info.name,
            if args.improve { " --improve" } else { "" }
        ),
    )?;

    println!("Enrolling '{}'", info.name);
    println!("  camera:     {}", config.device());
    println!("  model:      {}", config.model_path());
    println!("  templates:  {}", embeddings_dir.display());
    println!();

    let mut auth = FaceAuth::new(config)?;

    let mut progress = |p: EnrollProgress| {
        match p {
            EnrollProgress::Capturing {
                captured,
                wanted,
                attempt,
            } => {
                println!(
                    "Capturing frame {}/{} (attempt {})...",
                    captured + 1,
                    wanted,
                    attempt
                );
            }
            EnrollProgress::NoContent => println!("  nothing in frame, retrying..."),
            EnrollProgress::NoFace => println!("  no face detected, retrying..."),
            EnrollProgress::Captured { captured, wanted } => {
                println!("  captured {captured}/{wanted}");
            }
        }
        let _ = std::io::stdout().flush();
    };

    if args.improve {
        let (id, added, total) =
            auth.improve_profile(&info.name, args.id, args.frames, args.interval, &mut progress)?;
        println!(
            "\nAdded {added} embeddings to face #{id} for '{}' ({total} captures in profile)",
            info.name
        );
    } else if args.replace {
        let (id, alias, saved) = auth.replace_all(
            &info.name,
            args.alias.as_deref(),
            args.frames,
            args.interval,
            &mut progress,
        )?;
        println!(
            "\nReplaced stored templates with face #{id} '{alias}' ({saved} captures) for '{}'",
            info.name
        );
    } else {
        let (id, alias, saved) = auth.enroll_profile(
            &info.name,
            args.alias.as_deref(),
            args.frames,
            args.interval,
            &mut progress,
        )?;
        println!(
            "\nEnrolled face #{id} '{alias}' ({saved} captures) for '{}'",
            info.name
        );
    }

    Ok(())
}
