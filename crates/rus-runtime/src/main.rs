//! RUS Runtime - ROS 2 compatible Rust robotics runtime.
//!
//! This is the main entry point for the runtime binary.

use anyhow::{Context, Result};
use clap::Parser;
use rus_config::Manifest;
use rus_runtime::Runtime;
use std::path::PathBuf;
use tracing::{error, info};

/// RUS Runtime CLI arguments.
#[derive(Parser, Debug)]
#[command(name = "rus-runtime")]
#[command(about = "ROS 2 compatible Rust robotics runtime")]
#[command(version)]
struct Args {
    /// Path to the robot manifest file (robot.toml).
    #[arg(short, long, default_value = "robot.toml")]
    config: PathBuf,

    /// Log level (trace, debug, info, warn, error).
    #[arg(short, long, default_value = "info")]
    log_level: String,

    /// Enable structured JSON logging.
    #[arg(long)]
    structured: bool,

    /// Validate configuration and exit.
    #[arg(long)]
    validate: bool,

    /// Print configuration and exit.
    #[arg(long)]
    print_config: bool,
}

fn main() -> Result<()> {
    let args = Args::parse();

    // Initialize logging
    let log_config = rus_logging::LogConfig {
        level: args.log_level.clone(),
        structured: args.structured,
        audit_path: None,
    };
    rus_logging::init_logging(&log_config)?;

    info!(
        version = env!("CARGO_PKG_VERSION"),
        "RUS Runtime starting"
    );

    // Load manifest
    let manifest = if args.config.exists() {
        Manifest::from_file(&args.config)
            .with_context(|| format!("Failed to load manifest from {:?}", args.config))?
    } else {
        info!(
            path = ?args.config,
            "Config file not found, using defaults"
        );
        Manifest::minimal("rus_robot")
    };

    // Handle --validate flag
    if args.validate {
        match rus_config::validate_config(&manifest) {
            Ok(()) => {
                println!("Configuration is valid.");
                return Ok(());
            }
            Err(e) => {
                eprintln!("Configuration validation failed: {}", e);
                std::process::exit(1);
            }
        }
    }

    // Handle --print-config flag
    if args.print_config {
        let toml = manifest.to_toml()?;
        println!("{}", toml);
        return Ok(());
    }

    // Build and run the runtime
    let result = run_runtime(manifest);

    if let Err(ref e) = result {
        error!(error = %e, "Runtime exited with error");
    }

    result
}

/// Build and run the runtime with the given manifest.
fn run_runtime(manifest: Manifest) -> Result<()> {
    // Create the tokio runtime for the main thread
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("rus-main")
        .build()
        .context("Failed to create tokio runtime")?;

    // Create the RUS runtime outside the async context to avoid nested runtime issues
    let mut runtime = Runtime::new(manifest)
        .context("Failed to create runtime")?;

    // Run the async part
    rt.block_on(async {
        run_async(&mut runtime).await
    })?;

    // Runtime is dropped here, outside async context
    drop(runtime);

    Ok(())
}

/// Async runtime main loop.
async fn run_async(runtime: &mut Runtime) -> Result<()> {
    // Set up signal handlers
    let cancel_token = runtime.cancel_token().clone();

    // Handle Ctrl+C (SIGINT)
    let ctrl_c_token = cancel_token.clone();
    tokio::spawn(async move {
        if let Ok(()) = tokio::signal::ctrl_c().await {
            info!("Received Ctrl+C, initiating shutdown");
            ctrl_c_token.cancel();
        }
    });

    // Handle SIGTERM (Unix only)
    #[cfg(unix)]
    {
        let term_token = cancel_token.clone();
        tokio::spawn(async move {
            let mut sigterm = tokio::signal::unix::signal(
                tokio::signal::unix::SignalKind::terminate()
            ).expect("Failed to register SIGTERM handler");

            sigterm.recv().await;
            info!("Received SIGTERM, initiating shutdown");
            term_token.cancel();
        });
    }

    // Run the runtime
    runtime.run().await?;

    info!("Runtime exited cleanly");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_args_parsing() {
        let args = Args::parse_from(["rus-runtime"]);
        assert_eq!(args.config, PathBuf::from("robot.toml"));
        assert_eq!(args.log_level, "info");
        assert!(!args.structured);
    }

    #[test]
    fn test_args_with_options() {
        let args = Args::parse_from([
            "rus-runtime",
            "-c", "custom.toml",
            "-l", "debug",
            "--structured",
        ]);
        assert_eq!(args.config, PathBuf::from("custom.toml"));
        assert_eq!(args.log_level, "debug");
        assert!(args.structured);
    }
}
