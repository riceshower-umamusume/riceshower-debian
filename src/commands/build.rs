use crate::build;
use crate::deploy;
use crate::manifest::{DistroManifest, Manifest};
use crate::process::{SudoRunner, SystemRunner};
use crate::source;
use anyhow::{Context, Result};

pub(super) fn build_component(
    manifest: &Manifest,
    component_id: &str,
    commit: Option<&str>,
    dry_run: bool,
) -> Result<()> {
    let component = manifest
        .components
        .get(component_id)
        .with_context(|| format!("unknown component '{component_id}'"))?;
    let lock = manifest.lock()?;
    let commit = commit
        .map(str::to_string)
        .unwrap_or_else(|| lock.components[component_id].commit.clone());
    let cache = source::cache_root()?;

    println!("build plan");
    println!("  component: {} ({})", component.id, component.name);
    println!("  commit: {commit}");
    println!("  cache: {}", cache.display());
    if dry_run {
        println!("dry-run: source fetch and build were not run");
        return Ok(());
    }

    let source_dir = source::acquire_component(component, &commit, &SystemRunner)?;
    let outcome = build::build_component(
        component,
        &commit,
        &source_dir,
        &cache,
        build::SYSTEM_PREFIX,
        &[],
        &SystemRunner,
    )?;
    println!("source: {}", outcome.source_dir.display());
    println!("staging: {}", outcome.staging_dir.display());
    println!(
        "inventory: {} ({} entries)",
        outcome.inventory_path.display(),
        outcome.inventory.files.len()
    );
    Ok(())
}

pub(super) fn build_tool(
    manifest: &Manifest,
    distro: &DistroManifest,
    tool_id: &str,
    commit: Option<&str>,
    dry_run: bool,
    deploy: bool,
) -> Result<()> {
    let tools = crate::manifest::load_tools(&manifest.root)?;
    let tool = tools
        .get(tool_id)
        .with_context(|| format!("unknown source tool '{tool_id}'"))?;
    let commit = commit.unwrap_or(&tool.git_ref);
    let cache = source::cache_root()?;
    let packages =
        super::install::source_tool_build_packages(&tools, &[tool_id.to_string()], distro)?;

    println!("tool build plan");
    println!("  tool: {} ({})", tool.id, tool.name);
    println!("  commit: {commit}");
    println!("  cache: {}", cache.display());
    println!("  build packages: {}", packages.join(", "));
    if dry_run {
        println!("dry-run: source fetch and build were not run");
        return Ok(());
    }
    deploy::install_packages(distro, &packages, &SudoRunner::new(SystemRunner))?;

    let source_dir = source::acquire_component(tool, commit, &SystemRunner)?;
    let outcome = build::build_component(
        tool,
        commit,
        &source_dir,
        &cache,
        build::SYSTEM_PREFIX,
        &[],
        &SystemRunner,
    )?;
    println!("source: {}", outcome.source_dir.display());
    println!("staging: {}", outcome.staging_dir.display());
    println!(
        "inventory: {} ({} entries)",
        outcome.inventory_path.display(),
        outcome.inventory.files.len()
    );
    if deploy {
        let sudo = crate::process::SudoRunner::new(crate::process::SystemRunner);
        let files = vec![crate::deploy::DeployComponent {
            id: outcome.component.clone(),
            commit: outcome.commit.clone(),
            staging_dir: outcome.staging_dir.clone(),
            inventory: outcome.inventory.clone(),
        }];
        let writer = crate::deploy::SudoWriter { runner: &sudo };
        crate::deploy::deploy_components_preserving_host_state(
            std::path::Path::new("/"),
            &files,
            &crate::state::state_path(),
            &writer,
            false,
        )?;
        println!("deployed {} to /usr/local", outcome.component);
    }
    Ok(())
}
