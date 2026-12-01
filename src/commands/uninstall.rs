use crate::dns;
use crate::manifest::DistroManifest;
use crate::process::{Runner, SudoRunner, SystemRunner};
use crate::state;
use anyhow::{bail, Result};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;

fn is_tracked_directory(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_dir())
}

#[cfg(test)]
fn path_entry_exists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

pub(super) fn uninstall_plan(distro: &DistroManifest, dry_run: bool, purge: bool) -> Result<()> {
    let state_path = state::state_path();
    let saved = match state::load(&state_path)? {
        Some(saved) => saved,
        None => {
            println!(
                "uninstall: no state at {}; nothing to remove",
                state_path.display()
            );
            return Ok(());
        }
    };
    if purge && !saved.package_ownership_tracked {
        bail!(
            "this installation predates package ownership tracking; refusing automatic purge because the saved package list may include packages that were already installed. Run uninstall without --purge, review the package list, then remove packages manually if desired"
        );
    }
    let greeter_files = saved
        .components
        .get("noctalia-greeter")
        .map(|component| component.files.clone())
        .unwrap_or_default();
    let files: Vec<(String, Option<String>)> = saved
        .components
        .values()
        .flat_map(|component| {
            component
                .files
                .iter()
                .map(|file| (file.clone(), component.file_hashes.get(file).cloned()))
        })
        .filter(|(file, _)| !is_tracked_directory(Path::new(file)))
        .collect();
    println!("uninstall plan");
    println!("  distro: {} ({})", distro.name, distro.id);
    println!("  installed components: {}", saved.components.len());
    println!("  tracked files: {}", files.len());
    println!("  tracked packages: {}", saved.packages.len());
    println!(
        "  package ownership: {}",
        if saved.package_ownership_tracked {
            "verified"
        } else {
            "legacy/unknown"
        }
    );
    println!("  legacy/unhashed files will be preserved");
    println!("  purge dependencies: {purge}");
    for (file, expected) in &files {
        println!(
            "  {} {}",
            if expected.is_some() {
                "verify/remove"
            } else {
                "preserve (no hash)"
            },
            file
        );
    }
    if saved.components.contains_key("noctalia-greeter") || crate::greetd::has_install_state() {
        println!("  greeter rollback: restore prior display manager and greetd files");
    }
    if dry_run {
        println!("dry-run: no changes made");
        return Ok(());
    }

    let sudo = SudoRunner::new(SystemRunner);
    let greeter_preserved = if saved.components.contains_key("noctalia-greeter")
        || crate::greetd::has_install_state()
    {
        crate::greetd::unconfigure(&sudo)?
    } else {
        false
    };
    let mut failures = Vec::new();
    let mut preserved = greeter_preserved;
    for (file, expected) in files {
        if greeter_preserved && greeter_files.contains(&file) {
            println!("  preserve greeter session file because its config was modified -> {file}");
            preserved = true;
            continue;
        }
        let path = Path::new(&file);
        let metadata = match fs::symlink_metadata(path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error.into()),
        };
        let Some(expected) = expected else {
            preserved = true;
            continue;
        };
        let actual = if metadata.file_type().is_symlink() {
            let target = fs::read_link(path)?;
            format!("{:x}", Sha256::digest(target.to_string_lossy().as_bytes()))
        } else {
            let bytes = fs::read(path)?;
            format!("{:x}", Sha256::digest(&bytes))
        };
        if actual != expected {
            println!("  preserve modified file -> {file}");
            preserved = true;
            continue;
        }
        let output = sudo.run("rm", &["-f", "--", &file])?;
        if !output.success {
            failures.push(format!("{file}: {}", output.stderr.trim()));
        }
    }
    let dns_tracked = saved.packages.iter().any(|package| {
        package == "dnscrypt-proxy" || package == "dnsmasq-base" || package == "systemd-resolved"
    });
    let dns_preserved = if dns_tracked || dns::is_installed() || dns::has_residual_state() {
        dns::uninstall(&sudo)?
    } else {
        false
    };
    let zapret_tracked = saved
        .packages
        .iter()
        .any(|package| package == "libnetfilter-queue-dev" || package == "libluajit-5.1-dev");
    let zapret_preserved =
        if zapret_tracked || crate::zapret::is_installed() || crate::zapret::has_residual_state() {
            crate::zapret::uninstall(&sudo)?
        } else {
            false
        };
    preserved |= dns_preserved || zapret_preserved;
    if purge && (dns_preserved || zapret_preserved || greeter_preserved) {
        bail!(
            "user-modified DNS, Zapret, or greetd configuration was preserved; package purge was skipped to avoid breaking the system"
        );
    }

    if purge && !saved.packages.is_empty() {
        let mut args = vec!["purge", "-y"];
        args.extend(saved.packages.iter().map(String::as_str));
        let output = sudo.run("apt-get", &args)?;
        if !output.success {
            failures.push(format!("apt-get remove: {}", output.stderr.trim()));
        }
    }
    if !failures.is_empty() {
        bail!("uninstall incomplete:\n{}", failures.join("\n"));
    }
    if preserved {
        println!(
            "uninstall partially complete; state retained at {} because some files were preserved",
            state_path.display()
        );
        return Ok(());
    }
    let output = sudo.run("rm", &["-f", "--", &state_path.display().to_string()])?;
    if !output.success {
        bail!("removing state failed: {}", output.stderr.trim());
    }
    println!("uninstall complete");
    Ok(())
}

#[cfg(test)]
mod path_classification_tests {
    use super::{is_tracked_directory, path_entry_exists};
    use std::os::unix::fs::symlink;

    #[test]
    fn does_not_treat_a_symlink_to_a_directory_as_a_directory() {
        let directory = tempfile::tempdir().unwrap();
        let target = directory.path().join("target");
        let link = directory.path().join("link");
        std::fs::create_dir(&target).unwrap();
        symlink(&target, &link).unwrap();

        assert!(!is_tracked_directory(&link));
        assert!(path_entry_exists(&link));
    }

    #[test]
    fn missing_legacy_paths_are_not_preserved_as_unhashed_files() {
        let directory = tempfile::tempdir().unwrap();
        let missing = directory.path().join("already-removed");
        assert!(!path_entry_exists(&missing));
        assert!(!is_tracked_directory(&missing));
    }
}
