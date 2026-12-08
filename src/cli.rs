use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(
    name = "riceshower",
    version,
    about = "RiceShower Debian desktop manager"
)]
pub struct Cli {
    #[arg(
        long,
        global = true,
        default_value = "manifest",
        value_name = "DIR",
        help = "Directory containing ecosystem.toml, components/ and distros/"
    )]
    pub manifest_dir: PathBuf,

    #[arg(
        long,
        global = true,
        help = "Print the plan without changing the system"
    )]
    pub dry_run: bool,

    #[arg(
        long,
        short = 'y',
        global = true,
        help = "Assume yes for interactive prompts"
    )]
    pub yes: bool,

    #[arg(
        long,
        global = true,
        default_value = "dotfiles",
        value_name = "DIR",
        help = "Directory containing the dotfiles manifest and files"
    )]
    pub dotfiles_dir: PathBuf,

    #[arg(
        long,
        global = true,
        default_value = "apps",
        value_name = "DIR",
        help = "Directory containing app catalog manifests"
    )]
    pub apps_dir: PathBuf,

    #[arg(
        long,
        global = true,
        default_value = "profiles",
        value_name = "DIR",
        help = "Directory containing install profiles"
    )]
    pub profiles_dir: PathBuf,

    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    #[command(about = "Launch the interactive component/profile/app installation wizard")]
    Wizard,
    #[command(
        about = "Install selected components for the detected distribution; Noctalia Greeter is included by default"
    )]
    Install {
        #[arg(long, value_delimiter = ',')]
        components: Vec<String>,
        #[arg(long, hide = true, conflicts_with = "no_greeter")]
        greeter: bool,
        #[arg(
            long,
            help = "Skip Noctalia Greeter setup (included by default)",
            conflicts_with = "greeter"
        )]
        no_greeter: bool,
        #[arg(long)]
        latest: bool,
        #[arg(long, help = "Install and enable the optional Zapret2 DPI bypass")]
        zapret2: bool,
        #[arg(
            long,
            value_delimiter = ',',
            help = "Comma-separated IDs: apt,flatpak,appimage,nix,kiri (default: all)"
        )]
        managers: Vec<String>,
        #[arg(
            long = "profile",
            value_delimiter = ',',
            help = "Install profiles (default: all)"
        )]
        profiles: Vec<String>,
    },
    #[command(
        about = "Resolve upstream refs, build and deploy installed components, then persist successful pins"
    )]
    Update {
        #[arg(long)]
        latest: bool,
        #[arg(
            long = "profile",
            value_delimiter = ',',
            help = "Install profiles (default: all)"
        )]
        profiles: Vec<String>,
    },
    #[command(about = "Configure greetd to use an already installed Noctalia Greeter")]
    ConfigureGreeter,
    #[command(about = "Inspect the detected distro, manifest, lockfile and state")]
    Doctor,
    #[command(about = "Reconcile the installation with the lockfile and state")]
    Repair,
    #[command(about = "Remove files and services created by this installer")]
    Uninstall {
        #[arg(long)]
        purge: bool,
    },
    #[command(about = "Build and stage one component or source tool")]
    Build {
        component: Option<String>,
        #[arg(long)]
        tool: Option<String>,
        #[arg(long)]
        commit: Option<String>,
        #[arg(long, help = "Deploy the staged tool to /usr/local after building")]
        deploy: bool,
    },
    #[command(about = "Apply user dotfiles and detected display configuration")]
    Config,
    #[command(about = "Print detected GPU/output/mode information")]
    Hardware,
    #[command(about = "Install or verify the selected package manager integrations")]
    PackageManagers {
        #[arg(
            long,
            value_delimiter = ',',
            help = "Comma-separated IDs: apt,flatpak,appimage,nix,kiri"
        )]
        managers: Vec<String>,
    },
    #[command(about = "List the app catalog")]
    ListApps,
    #[command(about = "Install one app from the catalog")]
    InstallApp { id: String },
    #[command(about = "List components from the manifest")]
    ListComponents,
    #[command(about = "Install or repair GRUB on the root disk (BIOS or UEFI)")]
    Boot {
        #[arg(
            long,
            help = "Block device, e.g. /dev/nvme0n1 (default: detected root disk)"
        )]
        disk: Option<PathBuf>,
        #[arg(
            long,
            default_value = "/boot/efi",
            help = "EFI System Partition mount point used on UEFI"
        )]
        efi_dir: PathBuf,
    },
}

#[cfg(test)]
mod tests {
    use super::{Cli, Command};
    use clap::{CommandFactory, Parser};

    #[test]
    fn install_accepts_explicit_package_manager_selection() {
        let parsed =
            Cli::try_parse_from(["riceshower", "install", "--managers", "flatpak,nix"]).unwrap();
        match parsed.command {
            Some(Command::Install { managers, .. }) => {
                assert_eq!(managers, vec!["flatpak", "nix"]);
            }
            _ => panic!("expected install command"),
        }
    }

    #[test]
    fn install_accepts_explicit_no_greeter_opt_out() {
        let parsed = Cli::try_parse_from(["riceshower", "install", "--no-greeter"]);
        assert!(
            parsed.is_ok(),
            "install must offer --no-greeter because the greeter is enabled by default"
        );
    }

    #[test]
    fn cli_help_preserves_descriptions_without_doc_comments() {
        let help = Cli::command().render_long_help().to_string();
        assert!(help.contains("Directory containing ecosystem.toml, components/ and distros/"));
        assert!(help.contains("Launch the interactive component/profile/app installation wizard"));
        assert!(help.contains("Install or repair GRUB on the root disk (BIOS or UEFI)"));
        let mut command = Cli::command();
        let boot_help = command
            .find_subcommand_mut("boot")
            .unwrap()
            .clone()
            .render_long_help()
            .to_string();
        assert!(boot_help.contains("EFI System Partition mount point used on UEFI"));
    }
}
