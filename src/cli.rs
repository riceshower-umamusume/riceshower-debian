use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(
    name = "noctalia-setup",
    version,
    about = "Unified installer and lifecycle manager for the Noctalia ecosystem"
)]
pub struct Cli {
    /// Directory containing ecosystem.toml, components/ and distros/
    #[arg(long, global = true, default_value = "manifest", value_name = "DIR")]
    pub manifest_dir: PathBuf,

    /// Print the plan without changing the system
    #[arg(long, global = true)]
    pub dry_run: bool,

    /// Assume yes for interactive prompts
    #[arg(long, short = 'y', global = true)]
    pub yes: bool,

    /// Directory containing the dotfiles manifest and files
    #[arg(long, global = true, default_value = "dotfiles", value_name = "DIR")]
    pub dotfiles_dir: PathBuf,

    /// Directory containing app catalog manifests
    #[arg(long, global = true, default_value = "apps", value_name = "DIR")]
    pub apps_dir: PathBuf,

    /// Directory containing install profiles
    #[arg(long, global = true, default_value = "profiles", value_name = "DIR")]
    pub profiles_dir: PathBuf,

    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Launch the interactive component/profile/app installation wizard
    Wizard,
    /// Install selected components for the detected distribution
    Install {
        #[arg(long, value_delimiter = ',')]
        components: Vec<String>,
        #[arg(long)]
        greeter: bool,
        #[arg(long)]
        latest: bool,
        /// Install and enable the optional Zapret2 DPI bypass
        #[arg(long)]
        zapret2: bool,
        /// Install profiles (default: all)
        #[arg(long = "profile", value_delimiter = ',')]
        profiles: Vec<String>,
    },
    /// Refresh pinned source commits; installed component deployment is not implemented
    Update {
        #[arg(long)]
        latest: bool,
        /// Install profiles (default: all)
        #[arg(long = "profile", value_delimiter = ',')]
        profiles: Vec<String>,
    },
    /// Configure greetd to use an already installed Noctalia Greeter
    ConfigureGreeter,
    /// Inspect the detected distro, manifest, lockfile and state
    Doctor,
    /// Reconcile the installation with the lockfile and state
    Repair,
    /// Remove files and services created by this installer
    Uninstall {
        #[arg(long)]
        purge: bool,
    },
    /// Build and stage one component or source tool
    Build {
        component: Option<String>,
        #[arg(long)]
        tool: Option<String>,
        #[arg(long)]
        commit: Option<String>,
        /// Deploy the staged tool to /usr/local after building
        #[arg(long)]
        deploy: bool,
    },
    /// Apply user dotfiles and detected display configuration
    Config,
    /// Print detected GPU/output/mode information
    Hardware,
    /// Install or verify the selected package manager integrations
    PackageManagers {
        /// Comma-separated IDs: apt,flatpak,appimage,nix,podman,distrobox
        #[arg(long, value_delimiter = ',')]
        managers: Vec<String>,
    },
    /// List the app catalog
    ListApps,
    /// Install one app from the catalog
    InstallApp { id: String },
    /// List components from the manifest
    ListComponents,
    /// Install or repair GRUB on the root disk (BIOS or UEFI)
    Boot {
        /// Block device, e.g. /dev/nvme0n1 (default: detected root disk)
        #[arg(long)]
        disk: Option<PathBuf>,
        /// EFI System Partition mount point used on UEFI
        #[arg(long, default_value = "/boot/efi")]
        efi_dir: PathBuf,
    },
}
