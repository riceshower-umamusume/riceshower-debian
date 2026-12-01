use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(
    name = "noctalia-setup",
    version,
    about = "Unified installer and lifecycle manager for the Noctalia ecosystem"
)]
pub struct Cli {
    #[arg(long, global = true, default_value = "manifest", value_name = "DIR")]
    pub manifest_dir: PathBuf,

    #[arg(long, global = true)]
    pub dry_run: bool,

    #[arg(long, short = 'y', global = true)]
    pub yes: bool,

    #[arg(long, global = true, default_value = "dotfiles", value_name = "DIR")]
    pub dotfiles_dir: PathBuf,

    #[arg(long, global = true, default_value = "apps", value_name = "DIR")]
    pub apps_dir: PathBuf,

    #[arg(long, global = true, default_value = "profiles", value_name = "DIR")]
    pub profiles_dir: PathBuf,

    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    Wizard,
    Install {
        #[arg(long, value_delimiter = ',')]
        components: Vec<String>,
        #[arg(long)]
        greeter: bool,
        #[arg(long)]
        latest: bool,
        #[arg(long)]
        zapret2: bool,
        #[arg(long = "profile", value_delimiter = ',')]
        profiles: Vec<String>,
    },
    Update {
        #[arg(long)]
        latest: bool,
        #[arg(long = "profile", value_delimiter = ',')]
        profiles: Vec<String>,
    },
    ConfigureGreeter,
    Doctor,
    Repair,
    Uninstall {
        #[arg(long)]
        purge: bool,
    },
    Build {
        component: Option<String>,
        #[arg(long)]
        tool: Option<String>,
        #[arg(long)]
        commit: Option<String>,
        #[arg(long)]
        deploy: bool,
    },
    Config,
    Hardware,
    PackageManagers {
        #[arg(long, value_delimiter = ',')]
        managers: Vec<String>,
    },
    ListApps,
    InstallApp {
        id: String,
    },
    ListComponents,
    Boot {
        #[arg(long)]
        disk: Option<PathBuf>,
        #[arg(long, default_value = "/boot/efi")]
        efi_dir: PathBuf,
    },
}

#[cfg(test)]
mod tests {
    use super::Cli;
    use clap::CommandFactory;

    #[test]
    fn cli_help_preserves_descriptions_without_doc_comments() {
        let help = Cli::command().render_long_help().to_string();
        assert!(help.contains("Directory containing ecosystem.toml, components/ and distros/"));
        assert!(help.contains("Launch the interactive component/profile/app installation wizard"));
        assert!(help.contains("Install or repair GRUB on the root disk (BIOS or UEFI)"));
        assert!(help.contains("EFI System Partition mount point used on UEFI"));
    }
}
