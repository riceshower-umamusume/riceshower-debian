use crate::apps;
use crate::cli::{Cli, Command};
use crate::distro;
use crate::manifest::{self, DistroManifest, Manifest};
use crate::process::{SudoRunner, SystemRunner};
use crate::state;
use anyhow::{Context, Result};
mod build;
mod config;
mod doctor;
mod install;
mod uninstall;
mod update;
mod version;
mod wizard;

use build::build_component;
use build::build_tool;
use doctor::doctor;
use install::{install_plan, InstallOptions};
use uninstall::uninstall_plan;
use update::update_plan;
use wizard::wizard;


pub(super) fn install_package_managers(
    requested: &[crate::package_managers::ManagerId],
    dry_run: bool,
    distro: &DistroManifest,
) -> Result<()> {
    let state_path = state::state_path();
    let sudo = SudoRunner::new(SystemRunner);
    let writer = crate::deploy::SudoWriter { runner: &sudo };
    crate::package_managers::install_with_package_callback(
        requested,
        dry_run,
        &SystemRunner,
        |packages| {
            crate::deploy::record_new_packages(
                &state_path,
                packages,
                &distro.id,
                &writer,
            )
        },
    )
}

pub fn run(cli: Cli) -> Result<()> {
    let Cli {
        manifest_dir,
        dotfiles_dir,
        profiles_dir,
        apps_dir,
        dry_run,
        yes,
        command,
        ..
    } = cli;
    let manifest = manifest::load(&manifest_dir)
        .with_context(|| format!("loading manifest from {}", manifest_dir.display()))?;
    let Some(command) = command else {
        return wizard(
            &manifest,
            dry_run,
            yes,
            &dotfiles_dir,
            &profiles_dir,
            &apps_dir,
        );
    };
    match command {
        Command::Wizard => wizard(
            &manifest,
            dry_run,
            yes,
            &dotfiles_dir,
            &profiles_dir,
            &apps_dir,
        ),
        Command::Config => config::config(&dotfiles_dir, dry_run),
        Command::Hardware => config::hardware_command(),
        Command::PackageManagers { managers } => {
            let selected = if managers.is_empty() {
                crate::package_managers::default_selection()
            } else {
                crate::package_managers::parse_selection(&managers)?
            };
            let os = distro::read_os_release()?;
            let distro_id = distro::detect_distro(&os);
            let distro = require_distro(&manifest, &distro_id)?;
            install_package_managers(&selected, dry_run, distro)
        }
        Command::ListApps => apps::print(&apps_dir),
        Command::InstallApp { id } => apps::install(&apps_dir, &id, dry_run, &SystemRunner),
        Command::Build {
            component,
            tool,
            commit,
            deploy,
        } => {
            if let Some(tool) = tool {
                build_tool(&manifest, &tool, commit.as_deref(), dry_run, deploy)
            } else {
                let component = component.context("build requires a component or --tool")?;
                build_component(&manifest, &component, commit.as_deref(), dry_run)
            }
        }
        Command::ListComponents => list_components(&manifest),
        Command::Boot { disk, efi_dir } => {
            let os = distro::read_os_release()?;
            let distro_id = distro::detect_distro(&os);
            let distro = require_distro(&manifest, &distro_id)?;
            crate::boot::boot(distro, disk.as_deref(), &efi_dir, dry_run, yes)
        }
        Command::ConfigureGreeter => {
            crate::greetd::configure(&crate::process::SudoRunner::new(SystemRunner), dry_run)
        }
        Command::Doctor => {
            let os = distro::read_os_release()?;
            let distro_id = distro::detect_distro(&os);
            let distro = manifest.distros.get(&distro_id);
            doctor(&manifest, &distro_id, distro, &os)
        }
        Command::Install {
            components,
            greeter,
            latest,
            zapret2,
            profiles,
        } => {
            let os = distro::read_os_release()?;
            let distro_id = distro::detect_distro(&os);
            let distro = require_distro(&manifest, &distro_id)?;
            install_plan(
                &manifest,
                distro,
                &os,
                dry_run,
                &dotfiles_dir,
                &profiles_dir,
                InstallOptions {
                    requested: &components,
                    profiles: &profiles,
                    no_greeter: !greeter,
                    latest,
                    yes,
                    cloudflare_dns: true,
                    zapret2,
                },
            )?;
            install_package_managers(
                &crate::package_managers::default_selection(),
                dry_run,
                distro,
            )
        }
        Command::Update { latest, profiles } => {
            let os = distro::read_os_release()?;
            let distro_id = distro::detect_distro(&os);
            let distro = require_distro(&manifest, &distro_id)?;
            let saved = state::load(&state::state_path())?
                .context("no installed RiceShower state was found; run install first")?;
            let requested = update::installed_ecosystem_components(&saved, &manifest);
            if requested.is_empty() {
                anyhow::bail!("no installed ecosystem components were found to update");
            }
            let update_profiles = update::selected_profiles(&saved.profiles, &profiles);
            let no_greeter = !requested.iter().any(|id| id == "noctalia-greeter");
            update_plan(
                &manifest, distro, &os, &requested, dry_run, latest, no_greeter,
            )?;
            install_plan(
                &manifest,
                distro,
                &os,
                dry_run,
                &dotfiles_dir,
                &profiles_dir,
                InstallOptions {
                    requested: &requested,
                    profiles: &update_profiles,
                    no_greeter,
                    latest,
                    yes,
                    cloudflare_dns: crate::dns::is_installed(),
                    zapret2: crate::zapret::is_installed(),
                },
            )
        }
        Command::Repair => {
            let os = distro::read_os_release()?;
            let distro_id = distro::detect_distro(&os);
            let distro = require_distro(&manifest, &distro_id)?;
            let saved = state::load(&state::state_path())?
                .context("no installed RiceShower state was found; nothing to repair")?;
            let requested = update::installed_ecosystem_components(&saved, &manifest);
            if requested.is_empty() {
                anyhow::bail!("no installed ecosystem components were found to repair");
            }
            let repair_profiles = update::selected_profiles(&saved.profiles, &[]);
            let no_greeter = !requested.iter().any(|id| id == "noctalia-greeter");
            install_plan(
                &manifest,
                distro,
                &os,
                dry_run,
                &dotfiles_dir,
                &profiles_dir,
                InstallOptions {
                    requested: &requested,
                    profiles: &repair_profiles,
                    no_greeter,
                    latest: false,
                    yes: true,
                    cloudflare_dns: crate::dns::is_installed(),
                    zapret2: crate::zapret::is_installed(),
                },
            )
        }
        Command::Uninstall { purge } => {
            let os = distro::read_os_release()?;
            let distro_id = distro::detect_distro(&os);
            let distro = require_distro(&manifest, &distro_id)?;
            uninstall_plan(distro, dry_run, purge)
        }
    }
}

fn require_distro<'a>(manifest: &'a Manifest, distro_id: &str) -> Result<&'a DistroManifest> {
    manifest
        .distros
        .get(distro_id)
        .with_context(|| format!("distro '{distro_id}' is not in the manifest"))
}

fn list_components(manifest: &Manifest) -> Result<()> {
    println!("{} {}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));
    println!(
        "{} components from {}",
        manifest.components.len(),
        manifest.root.display()
    );
    for id in &manifest.ecosystem.components {
        if let Some(component) = manifest.components.get(id) {
            println!(
                "{:<28} {:<24} {} ({})",
                component.id, component.name, component.repo, component.build_system
            );
        }
    }
    Ok(())
}
