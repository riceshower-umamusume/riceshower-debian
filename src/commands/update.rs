use super::version::require_supported_version;
use crate::manifest::{DistroManifest, Manifest};
use crate::plan::resolve_install_plan;
use crate::state::State;
use anyhow::{bail, Context, Result};
use std::collections::BTreeMap;
use std::process::Command;

pub(super) fn update_plan(
    manifest: &Manifest,
    distro: &DistroManifest,
    os: &BTreeMap<String, String>,
    requested: &[String],
    dry_run: bool,
    latest: bool,
    no_greeter: bool,
) -> Result<()> {
    let version = require_supported_version(distro, os)?;
    let plan = resolve_install_plan(manifest, distro, requested, no_greeter)?;
    let lock = manifest.lock()?;
    println!("update plan");
    println!("  distro: {} ({})", distro.name, distro.id);
    println!("  tier: {} (version {})", version.tier, version.id);
    println!("  selected components: {}", plan.components.len());
    println!("  latest: {latest}");

    if latest {
        println!("  action: resolve remote refs during installation; save the lockfile only after successful deployment");
    } else {
        println!("  action: reuse the pinned lockfile");
    }

    for id in &plan.components {
        let pinned = &lock.components[id].commit;
        if latest {
            println!("  - {id}: pinned {pinned}; latest ref will be resolved during installation");
        } else {
            println!("  - {id}: {pinned}");
        }
    }

    if dry_run {
        println!("dry-run: no changes made");
    } else if latest {
        println!("lockfile will be refreshed only after source deployment succeeds");
    } else {
        println!("using the pinned lockfile");
    }
    Ok(())
}

pub(super) fn current_timestamp() -> Result<String> {
    let output = Command::new("date")
        .args(["-u", "+%Y-%m-%dT%H:%M:%SZ"])
        .output()
        .context("starting date to timestamp lockfile update")?;
    if !output.status.success() {
        bail!("date failed while creating lockfile timestamp");
    }
    let timestamp = String::from_utf8(output.stdout)
        .context("date returned non-UTF-8 timestamp")?
        .trim()
        .to_string();
    validate_utc_timestamp(&timestamp)?;
    Ok(timestamp)
}

fn validate_utc_timestamp(timestamp: &str) -> Result<()> {
    let bytes = timestamp.as_bytes();
    if bytes.len() != 20
        || [0, 1, 2, 3, 5, 6, 8, 9, 11, 12, 14, 15, 17, 18]
            .into_iter()
            .any(|index| !bytes[index].is_ascii_digit())
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[10] != b'T'
        || bytes[13] != b':'
        || bytes[16] != b':'
        || bytes[19] != b'Z'
    {
        bail!("invalid ISO UTC timestamp: {timestamp}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_iso_utc_timestamps() {
        assert!(validate_utc_timestamp("2026-11-25T14:00:00Z").is_ok());
        assert!(validate_utc_timestamp("2026-11-25T14:00:00+07:00").is_err());
        assert!(validate_utc_timestamp("not-a-date").is_err());
    }
}

#[cfg(test)]
mod selection_tests {
    use super::{installed_ecosystem_components, selected_profiles};
    use crate::manifest;
    use crate::state::{InstalledComponent, State};
    use std::path::Path;

    #[test]
    fn updates_only_installed_ecosystem_components_not_private_or_source_tools() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("manifest");
        let manifest = manifest::load(&root).unwrap();
        let installed = InstalledComponent {
            commit: "a".repeat(40),
            method: "source".to_string(),
            files: Vec::new(),
            file_hashes: Default::default(),
        };
        let state = State {
            components: [
                ("umbriel".to_string(), installed.clone()),
                ("wlroots".to_string(), installed.clone()),
                ("gamescope".to_string(), installed),
            ]
            .into_iter()
            .collect(),
            ..State::default()
        };

        assert_eq!(
            installed_ecosystem_components(&state, &manifest),
            vec!["umbriel".to_string()]
        );
    }

    #[test]
    fn reuses_saved_profiles_and_keeps_legacy_state_compatible() {
        assert_eq!(
            selected_profiles(&["base".to_string(), "terminal".to_string()], &[]),
            vec!["base".to_string(), "terminal".to_string()]
        );
        assert_eq!(selected_profiles(&[], &[]), vec!["all".to_string()]);
        assert_eq!(
            selected_profiles(&["base".to_string()], &["gaming".to_string()]),
            vec!["gaming".to_string()]
        );
    }
}

pub(super) fn installed_ecosystem_components(state: &State, manifest: &Manifest) -> Vec<String> {
    state
        .components
        .keys()
        .filter(|id| manifest.components.contains_key(*id))
        .cloned()
        .collect()
}

pub(super) fn selected_profiles(saved: &[String], requested: &[String]) -> Vec<String> {
    if !requested.is_empty() {
        requested.to_vec()
    } else if !saved.is_empty() {
        saved.to_vec()
    } else {
        vec!["all".to_string()]
    }
}
