use super::version::require_supported_version;
use crate::build;
use crate::deploy;
use crate::manifest::{DistroManifest, Manifest};
use crate::plan::resolve_install_plan;
use crate::preflight;
use crate::private;
use crate::process::{Runner, SudoRunner, SystemRunner};
use crate::profile;
use crate::source;
use crate::source::resolve_commit;
use crate::state;
use crate::system;
use anyhow::{bail, Context, Result};
use std::collections::BTreeMap;
use std::io::IsTerminal;
use std::path::Path;
use std::time::Duration;

pub(super) struct InstallOptions<'a> {
    pub requested: &'a [String],
    pub profiles: &'a [String],
    pub no_greeter: bool,
    pub latest: bool,
    pub yes: bool,
}

fn zapret_packages() -> &'static [&'static str] {
    &[
        "build-essential",
        "bind9-dnsutils",
        "ca-certificates",
        "curl",
        "git",
        "iproute2",
        "iputils-ping",
        "kmod",
        "libcap-dev",
        "libluajit-5.1-dev",
        "libmnl-dev",
        "libnetfilter-queue-dev",
        "libnfnetlink-dev",
        "libsystemd-dev",
        "netcat-openbsd",
        "nftables",
        "openssl",
        "pkg-config",
        "procps",
        "zlib1g-dev",
    ]
}

fn requested_components(requested: &[String], no_greeter: bool) -> Vec<String> {
    let mut selected = requested.to_vec();
    if !no_greeter && !selected.iter().any(|id| id == "noctalia-greeter") {
        selected.push("noctalia-greeter".to_string());
    }
    selected
}

fn gpu_packages_for_devices(devices: &[crate::hardware::GpuDevice]) -> Vec<String> {
    crate::hardware::recommended_packages_for_devices(devices)
        .into_iter()
        .map(str::to_string)
        .collect()
}

pub(super) fn source_tool_build_packages(
    tools: &BTreeMap<String, crate::manifest::ComponentManifest>,
    ordered_tools: &[String],
    distro: &DistroManifest,
) -> Result<Vec<String>> {
    let mut packages = Vec::new();
    for id in ordered_tools {
        let tool = tools
            .get(id)
            .with_context(|| format!("source tool '{id}' disappeared"))?;
        for dependency in tool.build_tools.iter().chain(&tool.build_dependencies) {
            let package = distro.package_map.get(dependency).with_context(|| {
                format!(
                    "distro '{}' has no package mapping for source-tool dependency '{dependency}' ({id})",
                    distro.id
                )
            })?;
            packages.push(package.clone());
        }
    }
    packages.sort();
    packages.dedup();
    Ok(packages)
}

fn network_packages(cloudflare_dns: bool, zapret2: bool) -> Vec<String> {
    let mut packages = Vec::new();
    if cloudflare_dns {
        packages.extend([
            "bind9-dnsutils".to_string(),
            "ca-certificates".to_string(),
            "dnscrypt-proxy".to_string(),
            "dnsmasq-base".to_string(),
            "systemd-resolved".to_string(),
        ]);
    }
    if zapret2 {
        packages.extend(
            zapret_packages()
                .iter()
                .map(|package| (*package).to_string()),
        );
    }
    packages.sort();
    packages.dedup();
    packages
}

fn install_network_packages(
    distro: &DistroManifest,
    cloudflare_dns: bool,
    zapret2: bool,
    sudo: &SudoRunner<SystemRunner>,
) -> Result<Vec<String>> {
    let packages = network_packages(cloudflare_dns, zapret2);
    if packages.is_empty() {
        return Ok(Vec::new());
    }
    println!("final stage: installing DNS and Zapret dependencies...");
    let newly_installed = deploy::install_packages(distro, &packages, sudo)?;
    let writer = deploy::SudoWriter { runner: sudo };
    deploy::record_new_packages(&state::state_path(), &newly_installed, &distro.id, &writer)?;
    Ok(newly_installed)
}

fn verify_dns_after_zapret(sudo: &SudoRunner<SystemRunner>) -> Result<()> {
    let check = SystemRunner.run_with_timeout(
        "resolvectl",
        &["query", "example.com"],
        Duration::from_secs(12),
    )?;
    if check.success {
        return Ok(());
    }
    let disabled = sudo.run(
        "systemctl",
        &["disable", "--now", "riceshower-zapret2.service"],
    )?;
    if !disabled.success {
        bail!(
            "DNS resolution failed after Zapret2 started, and Zapret2 could not be disabled safely: {}",
            disabled.stderr.trim()
        );
    }
    let recovery = SystemRunner.run_with_timeout(
        "resolvectl",
        &["query", "example.com"],
        Duration::from_secs(12),
    )?;
    if recovery.success {
        bail!("DNS resolution failed after Zapret2 started; Zapret2 was disabled automatically to preserve DNS connectivity");
    }
    bail!("DNS resolution still fails after Zapret2 was disabled; inspect systemd-resolved and RiceShower DNS service logs")
}

pub(super) fn finish_network_features(
    distro: &DistroManifest,
    cloudflare_dns: bool,
    zapret2: bool,
    dry_run: bool,
) -> Result<()> {
    if !cloudflare_dns && !zapret2 {
        println!("network features: skipped");
        return Ok(());
    }
    println!("final stage: installing and configuring DNS and DPI-bypass features...");
    let sudo = SudoRunner::new(SystemRunner);
    let mut newly_installed = Vec::new();
    if dry_run {
        let packages = network_packages(cloudflare_dns, zapret2);
        println!(
            "dry-run: would install final-stage network packages: {}",
            packages.join(", ")
        );
    } else {
        newly_installed = install_network_packages(distro, cloudflare_dns, zapret2, &sudo)?;
    }
    if cloudflare_dns {
        let preserve_default_dnscrypt = !newly_installed
            .iter()
            .any(|package| package == "dnscrypt-proxy")
            && crate::dns::default_dnscrypt_was_configured(&sudo);
        let default_proxy_config_preexisting = crate::dns::default_proxy_config_existed(&sudo);
        let resolv_backup = if dry_run {
            None
        } else {
            crate::dns::backup_resolv_conf(&sudo)?
        };
        crate::dns::configure_cloudflare(
            &sudo,
            dry_run,
            resolv_backup.as_deref(),
            preserve_default_dnscrypt,
            default_proxy_config_preexisting,
        )?;
    }
    if zapret2 {
        crate::zapret::install(&sudo, dry_run)?;
        if cloudflare_dns && !dry_run {
            verify_dns_after_zapret(&sudo)?;
        }
    }
    Ok(())
}

pub(super) fn install_plan(
    manifest: &Manifest,
    distro: &DistroManifest,
    os: &BTreeMap<String, String>,
    dry_run: bool,
    dotfiles_dir: &Path,
    profiles_dir: &Path,
    options: InstallOptions<'_>,
) -> Result<()> {
    let version = require_supported_version(distro, os)?;
    let requested = requested_components(options.requested, options.no_greeter);
    let resolved = resolve_install_plan(manifest, distro, &requested, options.no_greeter)?;
    let profiles = profile::resolve(profiles_dir, options.profiles)?;
    let tools = crate::manifest::load_tools(&manifest.root)?;
    let tool_order = build::build_order_components(&tools, &profiles.source_tools)?;
    let tool_build_packages = source_tool_build_packages(&tools, &tool_order, distro)?;
    println!("install plan");
    println!(
        "  os: {}",
        os.get("PRETTY_NAME")
            .map(String::as_str)
            .unwrap_or("unknown")
    );
    println!("  distro: {} ({})", distro.name, distro.id);
    println!("  tier: {} (version {})", version.tier, version.id);
    if !version.dep_layer.is_empty() {
        println!("  dependency layer: {}", version.dep_layer.join(", "));
    }
    println!("  channel: {}", manifest.ecosystem.channel);
    println!("  latest: {}", options.latest);
    if options.no_greeter {
        println!("  greeter: skipped (--no-greeter)");
    }
    let mut lock = manifest.lock()?;
    let mut commits = BTreeMap::new();
    for id in &resolved.components {
        let component = manifest
            .components
            .get(id)
            .with_context(|| format!("component '{id}' disappeared"))?;
        let commit = if options.latest {
            resolve_commit(&component.repo, &component.git_ref)?
        } else {
            lock.components[id].commit.clone()
        };
        commits.insert(id.clone(), commit);
    }
    println!("  components:");
    for id in &resolved.components {
        if let Some(component) = manifest.components.get(id) {
            println!(
                "    - {} ({}) @ {}",
                component.id, component.name, commits[id]
            );
        }
    }
    println!("  package manager: {}", distro.package_manager);
    if !profiles.names.is_empty() {
        println!("  profiles: {}", profiles.names.join(", "));
    }
    if !profiles.packages.is_empty() {
        println!(
            "  profile packages ({}): {}",
            profiles.packages.len(),
            profiles.packages.join(", ")
        );
    }
    let mut declared = resolved.packages.clone();
    declared.extend(profiles.packages.iter().cloned());
    declared.extend(tool_build_packages.iter().cloned());
    declared.extend(distro.private_build_packages.iter().cloned());
    let detected_hardware = crate::hardware::detect(&SystemRunner)?;
    declared.extend(gpu_packages_for_devices(&detected_hardware.gpu_devices));
    declared.sort();
    declared.dedup();
    println!(
        "  declared host packages ({}): {}",
        declared.len(),
        declared.join(", ")
    );
    if !resolved.private_dependencies.is_empty() {
        println!(
            "  private build dependencies (built from source to /opt/noctalia/deps): {}",
            resolved.private_dependencies.join(", ")
        );
    }
    if !profiles.source_tools.is_empty() {
        println!(
            "  source tools (built from source to /usr/local): {}",
            profiles.source_tools.join(", ")
        );
    }
    let report = preflight::check_with_source_tools(
        manifest,
        distro,
        &resolved.components,
        &profiles.source_tools,
        &SystemRunner,
    )?;
    report.print();
    if dry_run {
        system::prepare(&profiles, &SystemRunner, true)?;
        if report.has_blocking() {
            println!("dry-run: some current prerequisites are not ready; a real install installs planned packages and reruns preflight before building or deploying");
        }
        println!(
            "dry-run: would install packages, build {} component(s) and deploy to /usr/local, then apply dotfiles",
            resolved.components.len()
        );
        crate::package_managers::install(
            &[crate::package_managers::ManagerId::Apt],
            true,
            &SystemRunner,
        )?;
        if !options.no_greeter {
            println!("dry-run: would configure greetd, switch to graphical.target and enable Noctalia Greeter");
        }
        println!("dry-run: no changes made");
        return Ok(());
    }
    if !options.yes {
        bail!("real install requires --yes; use --dry-run to inspect the plan");
    }

    let sudo = SudoRunner::new(SystemRunner);
    let mut packages = declared;
    packages.extend(system::prepare(&profiles, &sudo, false)?);
    packages.sort();
    packages.dedup();
    let previous_state = state::load(&state::state_path())?;
    let package_tracking_safe = match previous_state.as_ref() {
        Some(saved) => saved.package_ownership_tracked,
        None => true,
    };
    let previous_packages = previous_state
        .map(|saved| saved.packages)
        .unwrap_or_default();
    println!("installing host packages...");
    let newly_installed_packages = deploy::install_packages(distro, &packages, &sudo)?;

    let mut tracked_packages = previous_packages;
    tracked_packages.extend(newly_installed_packages);
    tracked_packages.sort();
    tracked_packages.dedup();
    let state_path = state::state_path();
    let state_writer = deploy::SudoWriter { runner: &sudo };

    deploy::deploy_components(
        Path::new("/"),
        &[],
        &tracked_packages,
        &distro.id,
        &state_path,
        &state_writer,
        false,
    )?;
    if package_tracking_safe {
        deploy::mark_package_ownership_tracked(&state_path, &sudo)?;
    }

    crate::package_managers::install_with_package_callback(
        &[crate::package_managers::ManagerId::Apt],
        false,
        &SystemRunner,
        |manager_packages| {
            deploy::record_new_packages(&state_path, manager_packages, &distro.id, &state_writer)?;
            tracked_packages.extend(manager_packages.iter().cloned());
            tracked_packages.sort();
            tracked_packages.dedup();
            Ok(())
        },
    )?;
    let report = preflight::check_with_source_tools(
        manifest,
        distro,
        &resolved.components,
        &profiles.source_tools,
        &SystemRunner,
    )?;
    report.print();
    if report.has_blocking() {
        bail!("preflight still failing after package installation; no files were deployed");
    }

    let cache = source::cache_root()?;
    let private_env = if resolved.private_dependencies.is_empty() {
        Vec::new()
    } else {
        private::environment_for_manifest(manifest)?
    };
    if !resolved.private_dependencies.is_empty() {
        private::build_all(manifest, &cache, &sudo)?;
    }
    if !profiles.source_tools.is_empty() {
        for id in &tool_order {
            let tool = tools
                .get(id)
                .with_context(|| format!("tool '{id}' disappeared"))?;
            let commit = tool.git_ref.clone();
            println!("building source tool {id} @ {commit}...");
            let result = (|| -> Result<()> {
                let source_dir = source::acquire_component(tool, &commit, &SystemRunner)?;
                let outcome = build::build_component(
                    tool,
                    &commit,
                    &source_dir,
                    &cache,
                    build::SYSTEM_PREFIX,
                    &private_env,
                    &SystemRunner,
                )?;
                let files = vec![deploy::DeployComponent {
                    id: outcome.component,
                    commit: outcome.commit,
                    staging_dir: outcome.staging_dir,
                    inventory: outcome.inventory,
                }];
                let writer = deploy::SudoWriter { runner: &sudo };
                deploy::deploy_components(
                    Path::new("/"),
                    &files,
                    &tracked_packages,
                    &distro.id,
                    &state::state_path(),
                    &writer,
                    false,
                )?;
                Ok(())
            })();
            if let Err(error) = result {
                if tool.required {
                    return Err(error)
                        .with_context(|| format!("required source tool '{id}' failed"));
                }
                eprintln!("warning: source tool {id} failed; keeping the apt package: {error:#}");
            }
        }
    }
    let order = build::build_order(manifest, &resolved.components)?;
    let mut components = Vec::new();
    for id in order {
        let component = manifest
            .components
            .get(&id)
            .with_context(|| format!("component '{id}' disappeared"))?;
        let commit = commits
            .get(&id)
            .with_context(|| format!("component '{id}' has no resolved commit"))?
            .clone();
        println!("building {id} @ {commit}...");
        let source_dir = source::acquire_component(component, &commit, &SystemRunner)?;
        let outcome = build::build_component(
            component,
            &commit,
            &source_dir,
            &cache,
            build::SYSTEM_PREFIX,
            &private_env,
            &SystemRunner,
        )?;
        components.push(deploy::DeployComponent {
            id: outcome.component,
            commit: outcome.commit,
            staging_dir: outcome.staging_dir,
            inventory: outcome.inventory,
        });
    }

    println!("deploying to /usr/local...");
    let writer = deploy::SudoWriter { runner: &sudo };
    deploy::deploy_components(
        Path::new("/"),
        &components,
        &tracked_packages,
        &distro.id,
        &state::state_path(),
        &writer,
        false,
    )?;
    deploy::save_install_profiles(&state::state_path(), &profiles.names, &writer)?;
    if options.latest {
        let changed = commits
            .iter()
            .any(|(id, commit)| lock.components[id].commit != *commit);
        if changed {
            for (id, commit) in &commits {
                lock.components
                    .get_mut(id)
                    .with_context(|| format!("lockfile is missing component '{id}'"))?
                    .commit = commit.clone();
            }
            lock.generated = super::update::current_timestamp()?;
            manifest.save_lock(&lock)?;
            println!("lockfile refreshed after successful source deployment");
        }
    }
    super::config::config_for_install(dotfiles_dir, false)?;
    if !options.no_greeter {
        crate::greetd::configure(&sudo, false)?;
    }
    let security_script = dotfiles_dir
        .parent()
        .map(|root| root.join("scripts/riceshower-security-pqc"));
    if let Some(script) = security_script.filter(|path| path.is_file()) {
        if std::io::stdin().is_terminal() && std::io::stdout().is_terminal() {
            println!("GitHub SSH authentication key setup:");
            let script_path = script.to_string_lossy();
            match SystemRunner.run_streaming(
                "bash",
                &[script_path.as_ref(), "ssh-key"],
                Duration::from_secs(300),
            ) {
                Ok(result) if result.success => {}
                Ok(result) => eprintln!(
                    "warning: SSH key setup was not completed: {}",
                    result.stderr.trim()
                ),
                Err(error) => eprintln!("warning: SSH key setup could not start: {error:#}"),
            }
        } else {
            println!(
                "SSH key setup was skipped without an interactive terminal; run './install.sh security-pqc ssh-key' after logging in."
            );
        }
    }
    println!("install complete");
    Ok(())
}

#[cfg(test)]
mod source_tool_build_dependency_tests {
    use super::source_tool_build_packages;
    use crate::manifest;
    use std::path::Path;

    #[test]
    fn yazi_installs_cargo_rustc_gcc_and_binutils_from_its_tool_manifest() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("manifest");
        let tools = manifest::load_tools(&root).unwrap();
        let distro = manifest::load(&root).unwrap().distros["debian-sid"].clone();
        let packages = source_tool_build_packages(&tools, &["yazi".to_string()], &distro).unwrap();

        for required in [
            "cargo",
            "rustc",
            "gcc",
            "binutils",
            "build-essential",
            "lld",
        ] {
            assert!(
                packages.iter().any(|package| package == required),
                "Yazi source build is missing package {required}"
            );
        }
    }

    #[test]
    fn yazi_manifest_declares_lld_and_native_build_essentials_as_package_dependencies() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("manifest");
        let tools = manifest::load_tools(&root).unwrap();
        let yazi = &tools["yazi"];

        assert!(yazi.build_dependencies.contains(&"lld".to_string()));
        assert!(yazi
            .build_dependencies
            .contains(&"build-essential".to_string()));
        for dependency in ["lld", "build-essential"] {
            assert!(yazi
                .build_requirements
                .get(dependency)
                .is_some_and(|requirement| requirement.pkg_config.is_empty()));
        }
    }

    #[test]
    fn source_tool_build_packages_are_deduplicated_across_selected_tools() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("manifest");
        let tools = manifest::load_tools(&root).unwrap();
        let distro = manifest::load(&root).unwrap().distros["debian-sid"].clone();
        let packages = source_tool_build_packages(
            &tools,
            &["starship".to_string(), "yazi".to_string()],
            &distro,
        )
        .unwrap();

        assert_eq!(
            packages
                .iter()
                .filter(|package| *package == "cargo")
                .count(),
            1
        );
        assert_eq!(
            packages
                .iter()
                .filter(|package| *package == "rustc")
                .count(),
            1
        );
    }
}

#[cfg(test)]
mod greeter_selection_tests {
    use super::requested_components;

    #[test]
    fn default_component_request_includes_greeter() {
        let requested = vec!["umbriel".to_string(), "noctalia".to_string()];
        let selected = requested_components(&requested, false);
        assert!(selected.contains(&"noctalia-greeter".to_string()));
        assert_eq!(selected.len(), 3);
    }

    #[test]
    fn no_greeter_option_skips_greeter_from_component_request() {
        let requested = vec!["umbriel".to_string()];
        let selected = requested_components(&requested, true);
        assert_eq!(selected, requested);
    }
}

#[cfg(test)]
mod gpu_package_selection_tests {
    use super::gpu_packages_for_devices;
    use crate::hardware::{GpuDevice, GpuVendor};

    #[test]
    fn includes_driver_packages_for_every_detected_gpu() {
        let devices = vec![
            GpuDevice {
                pci_address: "0000:00:02.0".into(),
                vendor: GpuVendor::Intel,
                vendor_id: "0x8086".into(),
                device_id: None,
                driver: None,
                drm_available: true,
            },
            GpuDevice {
                pci_address: "0000:01:00.0".into(),
                vendor: GpuVendor::Nvidia,
                vendor_id: "0x10de".into(),
                device_id: None,
                driver: None,
                drm_available: true,
            },
        ];

        let packages = gpu_packages_for_devices(&devices);
        assert!(packages.contains(&"firmware-intel-graphics".to_string()));
        assert!(packages.contains(&"nvidia-driver".to_string()));
        assert!(packages.contains(&"nvidia-vulkan-icd".to_string()));
    }
}
