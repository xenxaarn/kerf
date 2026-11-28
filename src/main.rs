use anyhow::{Context, Result};
use clap::Parser;

#[derive(Parser)]
#[command(
    name = "kerf",
    about = "Kerf — unreleased Wayland compositor development"
)]
struct Cli {
    /// Run the native libseat/DRM backend (requires the udev feature).
    #[arg(long, conflicts_with = "probe_hardware")]
    native: bool,
    /// Wayland socket filename; defaults to the first free wayland-1..63.
    #[arg(long)]
    socket: Option<String>,
    /// Print read-only hardware prerequisites as JSON; requires the udev feature.
    #[arg(long, conflicts_with_all = ["socket", "config", "check_config", "print_default_config"])]
    probe_hardware: bool,
    /// Seat identifier used only by --probe-hardware (default: seat0).
    #[arg(long, requires = "probe_hardware")]
    seat: Option<String>,
    /// Tracing filter; RUST_LOG overrides this value.
    #[arg(long, default_value = "info")]
    log: String,
    /// Config file; defaults to $XDG_CONFIG_HOME/kerf/config.toml or ~/.config/kerf/config.toml.
    #[arg(long)]
    config: Option<std::path::PathBuf>,
    /// Validate startup config without opening a display or socket.
    #[arg(long)]
    check_config: bool,
    /// Print built-in defaults as TOML and exit.
    #[arg(long, conflicts_with_all = ["config", "check_config"])]
    print_default_config: bool,
}
fn main() -> Result<()> {
    let cli = Cli::parse();
    // Probe before logging/config/graphics initialization: stdout remains JSON
    // and this diagnostic neither opens a compositor socket nor acquires a VT.
    if cli.probe_hardware {
        let report = kerf::backend::udev::probe(cli.seat.as_deref().unwrap_or("seat0"))?;
        println!("{}", serde_json::to_string_pretty(&report)?);
        anyhow::ensure!(
            report.blockers.is_empty(),
            "hardware prerequisites are blocked; see JSON report"
        );
        return Ok(());
    }
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .or_else(|_| tracing_subscriber::EnvFilter::try_new(&cli.log))
        .context("invalid tracing filter")?;
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .try_init()
        .map_err(|error| anyhow::anyhow!("initialize logging: {error}"))?;
    if let Some(name) = &cli.socket {
        kerf::config::validate_socket_name(name)?;
    }
    if cli.print_default_config {
        print!(
            "{}",
            toml::to_string_pretty(&kerf::config::Config::default())?
        );
        return Ok(());
    }
    let xdg = std::env::var_os("XDG_CONFIG_HOME").map(std::path::PathBuf::from);
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    let path = cli
        .config
        .clone()
        .or_else(|| kerf::config::default_path(xdg.as_deref(), home.as_deref()));
    let config = match &path {
        Some(path) => kerf::config::Config::load(path, cli.config.is_some())?,
        None => kerf::config::Config::default(),
    };
    if cli.check_config {
        println!("Configuration valid (missing default file uses built-in defaults)");
        return Ok(());
    }
    tracing::info!(path = ?path, "Startup configuration resolved");
    if cli.native {
        #[cfg(feature = "udev")]
        return kerf::backend::udev::runtime::run(cli.socket.as_deref(), config, path);
        #[cfg(not(feature = "udev"))]
        anyhow::bail!("native backend requires a build with --features udev");
    }
    kerf::backend::winit::run_with_source(cli.socket.as_deref(), config, path)
}
