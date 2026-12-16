use crate::atomic_file;
use crate::manifest::{ComponentManifest, Manifest};
use crate::process::Runner;
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Component as PathComponent, Path, PathBuf};
use std::process::Command;
use std::time::Duration;

pub const SYSTEM_PREFIX: &str = "/usr/local";
const BUILD_TIMEOUT: Duration = Duration::from_secs(1800);
pub(crate) const BUILD_JOBS: usize = 8;

struct BuildOutputGuard {
    build_dir: PathBuf,
    staging_dir: PathBuf,
    armed: bool,
}

impl BuildOutputGuard {
    fn new(build_dir: PathBuf, staging_dir: PathBuf) -> Self {
        Self {
            build_dir,
            staging_dir,
            armed: true,
        }
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for BuildOutputGuard {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        for path in [&self.build_dir, &self.staging_dir] {
            if path.exists() {
                if let Err(error) = fs::remove_dir_all(path) {
                    eprintln!(
                        "warning: failed to remove partial source build output {}: {error}",
                        path.display()
                    );
                }
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StagedKind {
    File,
    Symlink,
    Directory,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StagedFile {
    pub path: String,
    pub kind: StagedKind,
    pub mode: u32,
    pub size: u64,
    pub sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StagingInventory {
    pub component: String,
    pub commit: String,
    pub prefix: String,
    pub build_fingerprint: String,
    pub files: Vec<StagedFile>,
}

#[derive(Debug, Clone)]
pub struct BuildOutcome {
    pub component: String,
    pub commit: String,
    pub source_dir: PathBuf,
    pub build_dir: PathBuf,
    pub staging_dir: PathBuf,
    pub inventory: StagingInventory,
    pub inventory_path: PathBuf,
}

pub fn build_component(
    component: &ComponentManifest,
    commit: &str,
    source_dir: &Path,
    cache_root: &Path,
    prefix: &str,
    env: &[(String, String)],
    runner: &dyn Runner,
) -> Result<BuildOutcome> {
    if !matches!(component.build_system.as_str(), "meson" | "cmake" | "cargo") {
        bail!(
            "component '{}' uses unsupported build system '{}'",
            component.id,
            component.build_system
        );
    }
    validate_component_id(&component.id)?;
    validate_commit(commit)?;
    validate_build_options(&component.build_options)?;
    validate_artifacts(&component.artifacts)?;
    validate_cargo_packages(&component.cargo_packages, &component.artifacts)?;
    validate_prefix(prefix)?;
    if !source_dir.is_dir() {
        bail!("source directory {} does not exist", source_dir.display());
    }

    let fingerprint = build_fingerprint(component, prefix, env);
    let cache_key = format!("{commit}-{fingerprint}");
    let build_dir = cache_root
        .join("build")
        .join(&component.id)
        .join(&cache_key);
    let staging_dir = cache_root
        .join("staging")
        .join(&component.id)
        .join(&cache_key);
    let inventory_path = cache_root
        .join("inventory")
        .join(&component.id)
        .join(format!("{cache_key}.toml"));

    if build_dir.is_dir() && staging_dir.is_dir() && inventory_path.is_file() {
        let cached_text = fs::read_to_string(&inventory_path)
            .with_context(|| format!("reading cached inventory {}", inventory_path.display()))?;
        if let Ok(cached) = toml::from_str::<StagingInventory>(&cached_text) {
            if let Ok(mut current) = inventory_for(&component.id, commit, &staging_dir, prefix) {
                current.build_fingerprint = fingerprint.clone();
                if cached == current {
                    return Ok(BuildOutcome {
                        component: component.id.clone(),
                        commit: commit.to_string(),
                        source_dir: source_dir.to_path_buf(),
                        build_dir,
                        staging_dir,
                        inventory: current,
                        inventory_path,
                    });
                }
            }
        }
    }

    let build_tmp = cache_root.join("tmp").join(&component.id);
    fs::create_dir_all(&build_tmp)?;
    let mut output_guard = BuildOutputGuard::new(build_dir.clone(), staging_dir.clone());
    reset_dir(&build_dir)?;
    reset_dir(&staging_dir)?;
    for path in [&build_tmp, &build_dir, &staging_dir] {
        preflight_build_storage(path)?;
    }
    if let Some(cargo_home) = std::env::var_os("CARGO_HOME").map(PathBuf::from) {
        if cargo_home.exists() {
            preflight_build_storage(&cargo_home)?;
        }
    } else {
        let cargo_home =
            PathBuf::from(std::env::var_os("HOME").context("HOME is not set")?).join(".cargo");
        if cargo_home.exists() {
            preflight_build_storage(&cargo_home)?;
        }
    }
    let mut build_environment = normalized_build_environment(env);
    let temporary = path_string(&build_tmp)?;
    set_environment_value(&mut build_environment, "TMPDIR", &temporary);
    set_environment_value(&mut build_environment, "TMP", &temporary);
    set_environment_value(&mut build_environment, "TEMP", &temporary);
    let jobs = BUILD_JOBS.to_string();
    set_environment_value(&mut build_environment, "CARGO_BUILD_JOBS", &jobs);
    set_environment_value(&mut build_environment, "CMAKE_BUILD_PARALLEL_LEVEL", &jobs);
    set_environment_value(&mut build_environment, "MAKEFLAGS", &format!("-j{jobs}"));

    if component.build_system == "cargo" {
        let prefix_dir = staging_dir.join(prefix.trim_start_matches('/'));
        let cargo_env = cargo_build_environment(&build_environment);
        if component.cargo_packages.is_empty() {
            run_program(
                runner,
                "cargo",
                &[
                    "install".to_string(),
                    "--path".to_string(),
                    path_string(source_dir)?,
                    "--root".to_string(),
                    path_string(&prefix_dir)?,
                    "--locked".to_string(),
                ],
                "cargo install",
                &cargo_env,
            )?;
        } else {
            let manifest_path = source_dir.join("Cargo.toml");
            if !manifest_path.is_file() {
                bail!(
                    "Cargo workspace manifest {} does not exist",
                    manifest_path.display()
                );
            }
            let release_config = source_dir.join(".cargo/release.toml");
            if !release_config.is_file() {
                bail!(
                    "Cargo release configuration {} does not exist",
                    release_config.display()
                );
            }
            let mut args = vec![
                "--config".to_string(),
                path_string(&release_config)?,
                "build".to_string(),
                "--release".to_string(),
                "--locked".to_string(),
                "--manifest-path".to_string(),
                path_string(&manifest_path)?,
            ];
            for package in &component.cargo_packages {
                args.push("--package".to_string());
                args.push(package.clone());
            }
            let mut workspace_env = cargo_env.clone();
            workspace_env.retain(|(key, _)| key != "CARGO_TARGET_DIR");
            workspace_env.push(("CARGO_TARGET_DIR".to_string(), path_string(&build_dir)?));
            workspace_env.push(("RUSTC_BOOTSTRAP".to_string(), "1".to_string()));
            run_program(
                runner,
                "cargo",
                &args,
                "cargo workspace build",
                &workspace_env,
            )?;
            for artifact in &component.artifacts {
                let relative = validate_relative_path(Path::new(artifact))?;
                let binary_name = Path::new(&relative)
                    .file_name()
                    .context("Cargo artifact has no filename")?;
                let built_binary = build_dir.join("release").join(binary_name);
                if !built_binary.is_file() {
                    bail!(
                        "Cargo did not produce declared binary {}",
                        built_binary.display()
                    );
                }
                let destination = prefix_dir.join(&relative);
                if let Some(parent) = destination.parent() {
                    fs::create_dir_all(parent)
                        .with_context(|| format!("creating {}", parent.display()))?;
                }
                fs::copy(&built_binary, &destination).with_context(|| {
                    format!(
                        "staging {} as {}",
                        built_binary.display(),
                        destination.display()
                    )
                })?;
            }
        }
    } else if component.build_system == "meson" {
        let setup = meson_setup_args(&build_dir, source_dir, &component.build_options, prefix)?;
        run_meson(runner, &setup, "meson setup", &build_environment)?;

        let compile = vec![
            "compile".to_string(),
            "-C".to_string(),
            path_string(&build_dir)?,
            "--jobs".to_string(),
            BUILD_JOBS.to_string(),
        ];
        run_meson(runner, &compile, "meson compile", &build_environment)?;

        if component.run_tests {
            let tests = vec![
                "test".to_string(),
                "-C".to_string(),
                path_string(&build_dir)?,
                "--num-processes".to_string(),
                "2".to_string(),
                "--print-errorlogs".to_string(),
            ];
            let test_tmp = cache_root.join("t");
            fs::create_dir_all(&test_tmp)?;
            let short_tmp = path_string(&test_tmp)?;
            let mut test_environment = build_environment.clone();
            set_environment_value(&mut test_environment, "TMPDIR", &short_tmp);
            set_environment_value(&mut test_environment, "TMP", &short_tmp);
            set_environment_value(&mut test_environment, "TEMP", &short_tmp);
            run_meson(runner, &tests, "meson test", &test_environment)?;
        }

        let install = vec![
            "install".to_string(),
            "-C".to_string(),
            path_string(&build_dir)?,
            "--destdir".to_string(),
            path_string(&staging_dir)?,
        ];
        run_meson(runner, &install, "meson install", &build_environment)?;
    } else {
        let mut setup = vec![
            "-G".to_string(),
            "Ninja".to_string(),
            "-S".to_string(),
            path_string(source_dir)?,
            "-B".to_string(),
            path_string(&build_dir)?,
            format!("-DCMAKE_INSTALL_PREFIX={prefix}"),
            "-DCMAKE_BUILD_TYPE=Release".to_string(),
        ];
        setup.extend(component.build_options.iter().cloned());
        run_program(runner, "cmake", &setup, "cmake setup", &build_environment)?;
        run_program(
            runner,
            "cmake",
            &[
                "--build".to_string(),
                path_string(&build_dir)?,
                "--parallel".to_string(),
                "2".to_string(),
            ],
            "cmake build",
            &build_environment,
        )?;
        run_program(
            runner,
            "cmake",
            &[
                "--install".to_string(),
                path_string(&build_dir)?,
                "--prefix".to_string(),
                path_string(&staging_dir.join(prefix.trim_start_matches('/')))?,
            ],
            "cmake install",
            &build_environment,
        )?;
    }

    validate_declared_artifacts(component, &staging_dir, prefix)?;
    let mut inventory = inventory_for(&component.id, commit, &staging_dir, prefix)?;
    inventory.build_fingerprint = fingerprint;
    write_inventory(&inventory_path, &inventory)?;
    output_guard.disarm();

    Ok(BuildOutcome {
        component: component.id.clone(),
        commit: commit.to_string(),
        source_dir: source_dir.to_path_buf(),
        build_dir,
        staging_dir,
        inventory,
        inventory_path,
    })
}

fn parse_df_available(output: &str, description: &str) -> Result<u64> {
    output
        .lines()
        .last()
        .and_then(|line| line.split_whitespace().nth(3))
        .and_then(|value| value.parse::<u64>().ok())
        .with_context(|| format!("could not parse {description} from df output"))
}

fn validate_build_capacity(
    path: &Path,
    available_kib: u64,
    available_inodes: Option<u64>,
) -> Result<()> {
    const MINIMUM_KIB: u64 = 2 * 1024 * 1024;
    const MINIMUM_INODES: u64 = 10_000;
    if available_kib < MINIMUM_KIB {
        bail!(
            "source build requires at least 2 GiB free; found {} MiB on {}",
            available_kib / 1024,
            path.display()
        );
    }
    if let Some(available) = available_inodes {
        if available < MINIMUM_INODES {
            bail!(
                "source build requires at least 10000 free inodes; found {available} on {}",
                path.display()
            );
        }
    }
    Ok(())
}

fn parse_df_available_inodes(output: &str) -> Result<Option<u64>> {
    let value = output
        .lines()
        .last()
        .and_then(|line| line.split_whitespace().nth(3))
        .context("could not parse available inodes from df output")?;
    if value == "-" {
        return Ok(None);
    }
    value
        .parse::<u64>()
        .map(Some)
        .context("could not parse available inode count from df output")
}

fn preflight_build_storage(path: &Path) -> Result<()> {
    let path_text = path_string(path)?;
    let disk = Command::new("df")
        .args(["-Pk", &path_text])
        .output()
        .context("checking free space for source build")?;
    if !disk.status.success() {
        bail!(
            "df could not inspect source build filesystem: {}",
            String::from_utf8_lossy(&disk.stderr).trim()
        );
    }
    let available_kib = parse_df_available(
        &String::from_utf8_lossy(&disk.stdout),
        "available disk space",
    )?;
    let inodes = Command::new("df")
        .args(["-Pi", &path_text])
        .output()
        .context("checking free inodes for source build")?;
    if !inodes.status.success() {
        bail!(
            "df could not inspect source build inode capacity: {}",
            String::from_utf8_lossy(&inodes.stderr).trim()
        );
    }
    let available_inodes = parse_df_available_inodes(&String::from_utf8_lossy(&inodes.stdout))?;
    validate_build_capacity(path, available_kib, available_inodes)
}
fn build_fingerprint(
    component: &ComponentManifest,
    prefix: &str,
    env: &[(String, String)],
) -> String {
    let mut environment = env.to_vec();
    environment.sort();
    let material = format!("component={component:?}\nprefix={prefix}\nenvironment={environment:?}");
    format!("{:x}", Sha256::digest(material.as_bytes()))
}

pub fn build_order(manifest: &Manifest, selected: &[String]) -> Result<Vec<String>> {
    build_order_components(&manifest.components, selected)
}

pub fn build_order_components(
    components: &BTreeMap<String, ComponentManifest>,
    selected: &[String],
) -> Result<Vec<String>> {
    let mut states: BTreeMap<String, u8> = BTreeMap::new();
    let mut order = Vec::new();
    for id in selected {
        visit_build_component(components, selected, id, &mut states, &mut order)?;
    }
    Ok(order)
}

fn visit_build_component(
    components: &BTreeMap<String, ComponentManifest>,
    selected: &[String],
    id: &str,
    states: &mut BTreeMap<String, u8>,
    order: &mut Vec<String>,
) -> Result<()> {
    match states.get(id).copied() {
        Some(2) => return Ok(()),
        Some(1) => bail!("cycle in build component dependencies at '{id}'"),
        _ => {}
    }
    let component = components
        .get(id)
        .with_context(|| format!("component '{id}' disappeared from the manifest"))?;
    states.insert(id.to_string(), 1);
    for dependency in &component.build_component_dependencies {
        if !selected.iter().any(|candidate| candidate == dependency) {
            bail!("build component dependency '{dependency}' of '{id}' is not selected");
        }
        visit_build_component(components, selected, dependency, states, order)?;
    }
    states.insert(id.to_string(), 2);
    order.push(id.to_string());
    Ok(())
}

pub fn meson_setup_args(
    build_dir: &Path,
    source_dir: &Path,
    options: &[String],
    prefix: &str,
) -> Result<Vec<String>> {
    validate_prefix(prefix)?;
    validate_build_options(options)?;
    let mut args = vec![
        "setup".to_string(),
        path_string(build_dir)?,
        path_string(source_dir)?,
        format!("--prefix={prefix}"),
        "--buildtype=release".to_string(),
    ];
    args.extend(options.iter().cloned());
    Ok(args)
}

pub fn validate_build_options(options: &[String]) -> Result<()> {
    for option in options {
        if !option.starts_with("-D") || option.len() == 2 || !option.contains('=') {
            bail!("invalid Meson option '{option}'");
        }
        if option
            .bytes()
            .any(|byte| byte.is_ascii_whitespace() || byte == 0)
        {
            bail!("Meson option '{option}' contains whitespace");
        }
        let (key, _value) = option[2..]
            .split_once('=')
            .with_context(|| format!("invalid Meson option '{option}'"))?;
        if key.is_empty()
            || !key
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
        {
            bail!("invalid Meson option key in '{option}'");
        }
    }
    Ok(())
}

fn validate_cargo_packages(packages: &[String], artifacts: &[String]) -> Result<()> {
    if packages.is_empty() {
        return Ok(());
    }
    if packages.len() != artifacts.len() {
        bail!("Cargo package and artifact counts must match");
    }
    for package in packages {
        if package.is_empty()
            || !package
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        {
            bail!("invalid Cargo package name '{package}'");
        }
    }
    Ok(())
}

fn validate_artifacts(artifacts: &[String]) -> Result<()> {
    for artifact in artifacts {
        validate_relative_path(Path::new(artifact))
            .with_context(|| format!("invalid declared artifact '{artifact}'"))?;
    }
    Ok(())
}

fn validate_declared_artifacts(
    component: &ComponentManifest,
    staging_dir: &Path,
    prefix: &str,
) -> Result<()> {
    let prefix_dir = staging_dir.join(prefix.trim_start_matches('/'));
    for artifact in &component.artifacts {
        validate_relative_path(Path::new(artifact))?;
        let path = prefix_dir.join(artifact);
        if fs::symlink_metadata(&path).is_err() {
            bail!(
                "component '{}' did not install declared artifact '{}'",
                component.id,
                artifact
            );
        }
    }
    Ok(())
}

pub fn inventory_for(
    component: &str,
    commit: &str,
    staging_dir: &Path,
    prefix: &str,
) -> Result<StagingInventory> {
    validate_component_id(component)?;
    validate_commit(commit)?;
    validate_prefix(prefix)?;
    let root = fs::canonicalize(staging_dir)
        .with_context(|| format!("resolving staging root {}", staging_dir.display()))?;
    let mut files = Vec::new();
    walk_inventory(&root, &root, &mut files)?;
    files.sort_by(|left, right| left.path.cmp(&right.path));
    Ok(StagingInventory {
        component: component.to_string(),
        commit: commit.to_string(),
        prefix: prefix.to_string(),
        build_fingerprint: String::new(),
        files,
    })
}

fn walk_inventory(root: &Path, current: &Path, files: &mut Vec<StagedFile>) -> Result<()> {
    for entry in fs::read_dir(current).with_context(|| format!("reading {}", current.display()))? {
        let entry = entry?;
        let path = entry.path();
        let metadata = fs::symlink_metadata(&path)
            .with_context(|| format!("reading metadata for {}", path.display()))?;
        let relative = path
            .strip_prefix(root)
            .with_context(|| format!("{} is outside {}", path.display(), root.display()))?;
        let relative = validate_relative_path(relative)?;

        if metadata.file_type().is_symlink() {
            let target = fs::read_link(&path)
                .with_context(|| format!("reading symlink {}", path.display()))?;
            if target.is_absolute() {
                bail!("staged symlink {} has an absolute target", path.display());
            }
            let resolved = fs::canonicalize(&path)
                .with_context(|| format!("resolving symlink {}", path.display()))?;
            if !resolved.starts_with(root) {
                bail!(
                    "staged symlink {} points outside the staging root",
                    path.display()
                );
            }
            let target = target.to_string_lossy().into_owned();
            files.push(StagedFile {
                path: relative,
                kind: StagedKind::Symlink,
                mode: file_mode(&metadata),
                size: 0,
                sha256: hash_bytes(target.as_bytes()),
                target: Some(target),
            });
        } else if metadata.is_dir() {
            files.push(StagedFile {
                path: relative,
                kind: StagedKind::Directory,
                mode: file_mode(&metadata),
                size: 0,
                sha256: String::new(),
                target: None,
            });
            walk_inventory(root, &path, files)?;
        } else if metadata.is_file() {
            files.push(StagedFile {
                path: relative,
                kind: StagedKind::File,
                mode: file_mode(&metadata),
                size: metadata.len(),
                sha256: hash_file(&path)?,
                target: None,
            });
        } else {
            bail!("unsupported staged file type at {}", path.display());
        }
    }
    Ok(())
}

fn write_inventory(path: &Path, inventory: &StagingInventory) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
    }
    let content = toml::to_string_pretty(inventory).context("serializing staging inventory")?;
    atomic_file::write(path, content.as_bytes())
        .with_context(|| format!("writing inventory {}", path.display()))
}

fn run_meson(
    runner: &dyn Runner,
    args: &[String],
    action: &str,
    env: &[(String, String)],
) -> Result<()> {
    run_program(runner, "meson", args, action, env)
}

fn append_environment_flag(environment: &mut Vec<(String, String)>, key: &str, flag: &str) {
    if let Some((_, value)) = environment.iter_mut().find(|(name, _)| name == key) {
        if !value.split_whitespace().any(|existing| existing == flag) {
            if !value.is_empty() {
                value.push(' ');
            }
            value.push_str(flag);
        }
    } else {
        environment.push((key.to_string(), flag.to_string()));
    }
}

fn set_environment_default(environment: &mut Vec<(String, String)>, key: &str, value: &str) {
    if !environment.iter().any(|(name, _)| name == key) {
        environment.push((key.to_string(), value.to_string()));
    }
}

fn set_environment_value(environment: &mut Vec<(String, String)>, key: &str, value: &str) {
    if let Some((_, current)) = environment.iter_mut().find(|(name, _)| name == key) {
        *current = value.to_string();
    } else {
        environment.push((key.to_string(), value.to_string()));
    }
}

fn cargo_target_linker_environment_key(os: &str, arch: &str) -> Option<String> {
    if os != "linux" {
        return None;
    }
    let target = match arch {
        "x86_64" => "x86_64-unknown-linux-gnu",
        "x86" => "i686-unknown-linux-gnu",
        "aarch64" => "aarch64-unknown-linux-gnu",
        "arm" => "armv7-unknown-linux-gnueabihf",
        "riscv64" => "riscv64gc-unknown-linux-gnu",
        "powerpc64" => "powerpc64le-unknown-linux-gnu",
        "s390x" => "s390x-unknown-linux-gnu",
        "loongarch64" => "loongarch64-unknown-linux-gnu",
        _ => return None,
    };
    Some(format!(
        "CARGO_TARGET_{}_LINKER",
        target.replace('-', "_").to_ascii_uppercase()
    ))
}

fn cargo_build_environment(env: &[(String, String)]) -> Vec<(String, String)> {
    let mut environment = normalized_build_environment(env);
    environment.retain(|(key, _)| key != "RUSTFLAGS" && key != "CARGO_ENCODED_RUSTFLAGS");
    set_environment_default(&mut environment, "CC", "/usr/bin/gcc");
    set_environment_default(&mut environment, "CXX", "/usr/bin/g++");
    if let Some(key) =
        cargo_target_linker_environment_key(std::env::consts::OS, std::env::consts::ARCH)
    {
        set_environment_default(&mut environment, &key, "/usr/bin/gcc");
    }
    environment
}

fn normalized_build_environment(env: &[(String, String)]) -> Vec<(String, String)> {
    let mut normalized = env.to_vec();
    append_environment_flag(&mut normalized, "CFLAGS", "-B/usr/bin/");
    append_environment_flag(&mut normalized, "CXXFLAGS", "-B/usr/bin/");
    let current = env
        .iter()
        .find(|(key, _)| key == "PATH")
        .map(|(_, value)| std::ffi::OsString::from(value))
        .or_else(|| std::env::var_os("PATH"));
    let mut paths = match current.as_deref() {
        Some(current) => std::env::split_paths(current).collect::<Vec<_>>(),
        None => Vec::new(),
    };
    for directory in [
        "/usr/local/sbin",
        "/usr/local/bin",
        "/usr/sbin",
        "/usr/bin",
        "/sbin",
        "/bin",
    ] {
        let path = PathBuf::from(directory);
        if !paths.contains(&path) {
            paths.push(path);
        }
    }
    let path = std::env::join_paths(paths)
        .unwrap_or_else(|_| {
            std::ffi::OsString::from("/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin")
        })
        .to_string_lossy()
        .into_owned();
    if let Some((_, value)) = normalized.iter_mut().find(|(key, _)| key == "PATH") {
        *value = path;
    } else {
        normalized.push(("PATH".to_string(), path));
    }
    normalized
}

fn run_program(
    runner: &dyn Runner,
    program: &str,
    args: &[String],
    action: &str,
    env: &[(String, String)],
) -> Result<()> {
    let arguments: Vec<&str> = args.iter().map(String::as_str).collect();
    let normalized_env = normalized_build_environment(env);
    let output = runner.run_streaming_env(program, &arguments, &normalized_env, BUILD_TIMEOUT)?;
    if !output.success {
        let details = if output.stderr.trim().is_empty() {
            output.stdout.trim()
        } else {
            output.stderr.trim()
        };
        if details.is_empty() {
            bail!("{action} failed");
        }
        bail!("{action} failed: {details}");
    }
    Ok(())
}

fn reset_dir(path: &Path) -> Result<()> {
    if path.exists() {
        fs::remove_dir_all(path).with_context(|| format!("removing {}", path.display()))?;
    }
    fs::create_dir_all(path).with_context(|| format!("creating {}", path.display()))
}

fn path_string(path: &Path) -> Result<String> {
    path.to_str()
        .map(str::to_string)
        .with_context(|| format!("path {} is not valid UTF-8", path.display()))
}

fn validate_prefix(prefix: &str) -> Result<()> {
    if !prefix.starts_with('/') || prefix.contains("..") || prefix.contains(char::is_whitespace) {
        bail!("invalid installation prefix '{prefix}'");
    }
    validate_relative_path(Path::new(prefix.trim_start_matches('/')))
        .context("invalid installation prefix")?;
    Ok(())
}

fn validate_relative_path(path: &Path) -> Result<String> {
    if path.as_os_str().is_empty() {
        bail!("path must not be empty");
    }
    let mut parts = Vec::new();
    for component in path.components() {
        match component {
            PathComponent::Normal(part) => parts.push(part.to_string_lossy().into_owned()),
            _ => bail!("path {} is not a normal relative path", path.display()),
        }
    }
    if parts.is_empty() {
        bail!("path must not be empty");
    }
    Ok(parts.join("/"))
}

fn validate_commit(commit: &str) -> Result<()> {
    if commit.len() != 40 || !commit.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        bail!("invalid commit SHA '{commit}'");
    }
    Ok(())
}

fn validate_component_id(component: &str) -> Result<()> {
    if component.is_empty()
        || !component
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
    {
        bail!("invalid component id '{component}'");
    }
    Ok(())
}

fn hash_file(path: &Path) -> Result<String> {
    let mut file = fs::File::open(path).with_context(|| format!("opening {}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file
            .read(&mut buffer)
            .with_context(|| format!("reading {}", path.display()))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hex_digest(hasher))
}

fn hash_bytes(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex_digest(hasher)
}

fn hex_digest(hasher: Sha256) -> String {
    use std::fmt::Write;
    let digest = hasher.finalize();
    let mut output = String::with_capacity(digest.len() * 2);
    for byte in digest {
        let _ = write!(output, "{byte:02x}");
    }
    output
}

fn file_mode(metadata: &fs::Metadata) -> u32 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.permissions().mode() & 0o7777
    }
    #[cfg(not(unix))]
    {
        if metadata.is_dir() {
            0o755
        } else {
            0o644
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::process::{CommandOutput, Runner};

    #[test]
    fn build_environment_restores_system_linker_directories_after_custom_path_override() {
        let environment = vec![(
            "PATH".to_string(),
            "/opt/noctalia/deps/bin:/usr/bin:/bin".to_string(),
        )];
        let normalized = super::normalized_build_environment(&environment);
        let path = normalized
            .iter()
            .find(|(key, _)| key == "PATH")
            .unwrap()
            .1
            .clone();
        let entries = std::env::split_paths(std::ffi::OsStr::new(&path)).collect::<Vec<_>>();
        assert!(entries.iter().any(|entry| entry == Path::new("/usr/sbin")));
        assert!(entries.iter().any(|entry| entry == Path::new("/usr/bin")));
        assert_eq!(
            entries.first(),
            Some(&Path::new("/opt/noctalia/deps/bin").to_path_buf())
        );
    }

    #[test]
    fn build_environment_forces_gcc_to_search_system_linker_directory() {
        let environment = vec![
            (
                "PATH".to_string(),
                "/opt/noctalia/deps/bin:/usr/bin:/bin".to_string(),
            ),
            ("CFLAGS".to_string(), "-O2".to_string()),
            ("CXXFLAGS".to_string(), "-O3".to_string()),
        ];
        let normalized = super::normalized_build_environment(&environment);
        let value = |key: &str| {
            normalized
                .iter()
                .find(|(name, _)| name == key)
                .unwrap()
                .1
                .as_str()
        };
        assert!(value("CFLAGS")
            .split_whitespace()
            .any(|flag| flag == "-B/usr/bin/"));
        assert!(value("CXXFLAGS")
            .split_whitespace()
            .any(|flag| flag == "-B/usr/bin/"));
        assert!(value("PATH").split(':').any(|entry| entry == "/usr/bin"));
    }

    #[test]
    fn cargo_build_environment_selects_gcc_without_overriding_upstream_rustflags() {
        let environment = vec![
            ("RUSTFLAGS".to_string(), "-C opt-level=2".to_string()),
            (
                "CARGO_ENCODED_RUSTFLAGS".to_string(),
                "-C linker=/tmp/invalid".to_string(),
            ),
        ];
        let normalized = super::cargo_build_environment(&environment);
        let value = |key: &str| {
            normalized
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value.as_str())
        };

        if let Some(key) =
            super::cargo_target_linker_environment_key(std::env::consts::OS, std::env::consts::ARCH)
        {
            assert_eq!(value(&key), Some("/usr/bin/gcc"));
        }
        assert!(value("RUSTFLAGS").is_none());
        assert!(value("CARGO_ENCODED_RUSTFLAGS").is_none());
        assert_eq!(value("CC"), Some("/usr/bin/gcc"));
        assert_eq!(value("CXX"), Some("/usr/bin/g++"));
    }

    #[test]
    fn cargo_target_linker_environment_keys_match_debian_rust_triples() {
        assert_eq!(
            super::cargo_target_linker_environment_key("linux", "x86_64").as_deref(),
            Some("CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER")
        );
        assert_eq!(
            super::cargo_target_linker_environment_key("linux", "aarch64").as_deref(),
            Some("CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER")
        );
        assert_eq!(
            super::cargo_target_linker_environment_key("linux", "riscv64").as_deref(),
            Some("CARGO_TARGET_RISCV64GC_UNKNOWN_LINUX_GNU_LINKER")
        );
        assert!(super::cargo_target_linker_environment_key("macos", "x86_64").is_none());
        assert!(super::cargo_target_linker_environment_key("linux", "unknown").is_none());
    }

    #[test]
    fn validates_multi_binary_cargo_workspace_declarations() {
        assert!(validate_cargo_packages(
            &["yazi-fm".to_string(), "yazi-cli".to_string()],
            &["bin/yazi".to_string(), "bin/ya".to_string()]
        )
        .is_ok());
        assert!(validate_cargo_packages(
            &["yazi-fm".to_string()],
            &["bin/yazi".to_string(), "bin/ya".to_string()]
        )
        .is_err());
        assert!(
            validate_cargo_packages(&["../escape".to_string()], &["bin/yazi".to_string()]).is_err()
        );
    }

    fn output(success: bool, stdout: &str, stderr: &str) -> CommandOutput {
        CommandOutput {
            success,
            code: Some(if success { 0 } else { 1 }),
            stdout: stdout.to_string(),
            stderr: stderr.to_string(),
        }
    }

    type EnvCalls = Vec<(String, Vec<(String, String)>)>;

    struct FakeMeson {
        artifacts: Vec<String>,
        env_calls: std::cell::RefCell<EnvCalls>,
    }

    impl Runner for FakeMeson {
        fn run(&self, program: &str, args: &[&str]) -> Result<CommandOutput> {
            if program != "meson" {
                bail!("unexpected command {program}");
            }
            if args.first() == Some(&"install") {
                let destination = args
                    .iter()
                    .position(|argument| *argument == "--destdir")
                    .and_then(|index| args.get(index + 1))
                    .context("missing --destdir")?;
                let destination = Path::new(destination);
                for artifact in &self.artifacts {
                    let path = destination.join("usr/local").join(artifact);
                    if let Some(parent) = path.parent() {
                        fs::create_dir_all(parent)?;
                    }
                    fs::write(&path, format!("artifact {artifact}"))?;
                }
            }
            Ok(output(true, "", ""))
        }

        fn run_streaming_env(
            &self,
            program: &str,
            args: &[&str],
            env: &[(String, String)],
            _timeout: Duration,
        ) -> Result<CommandOutput> {
            self.env_calls.borrow_mut().push((
                args.first().cloned().unwrap_or_default().to_string(),
                env.to_vec(),
            ));
            self.run(program, args)
        }

        fn run_with_stdin(
            &self,
            _program: &str,
            _args: &[&str],
            _input: &str,
        ) -> Result<CommandOutput> {
            bail!("stdin is not used")
        }
    }

    struct FailingMeson;

    impl Runner for FailingMeson {
        fn run(&self, _program: &str, _args: &[&str]) -> Result<CommandOutput> {
            Ok(output(false, "", "simulated build failure"))
        }

        fn run_with_stdin(
            &self,
            _program: &str,
            _args: &[&str],
            _input: &str,
        ) -> Result<CommandOutput> {
            bail!("stdin is not used")
        }
    }

    fn repository() -> crate::manifest::Manifest {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("manifest");
        crate::manifest::load(&root).unwrap()
    }

    #[test]
    fn parses_df_capacity_and_rejects_low_space_or_inode_counts() {
        let disk = "Filesystem 1024-blocks Used Available Capacity Mounted on\n/dev/test 10000000 1 2097152 1% /home\n";
        let inodes =
            "Filesystem Inodes IUsed IFree IUse% Mounted on\n/dev/test 1000000 1 10000 1% /home\n";
        let available_kib = parse_df_available(disk, "available disk space").unwrap();
        let available_inodes = parse_df_available(inodes, "available inodes").unwrap();
        assert!(validate_build_capacity(
            Path::new("/home/build"),
            available_kib,
            Some(available_inodes)
        )
        .is_ok());
        assert!(validate_build_capacity(
            Path::new("/home/build"),
            available_kib - 1,
            Some(available_inodes)
        )
        .is_err());
        assert!(validate_build_capacity(
            Path::new("/home/build"),
            available_kib,
            Some(available_inodes - 1)
        )
        .is_err());
        assert!(parse_df_available("Filesystem Available\n/dev/test unknown\n", "space").is_err());
        assert_eq!(
            parse_df_available_inodes(
                "Filesystem Inodes IUsed IFree IUse% Mounted on\n/dev/test 1 1 - - /home\n"
            )
            .unwrap(),
            None
        );
        assert!(parse_df_available_inodes("Filesystem Inodes\n/dev/test invalid\n").is_err());
    }

    #[test]
    fn build_environment_overrides_unbounded_user_parallelism_and_tmp_paths() {
        let mut environment = vec![
            ("TMPDIR".to_string(), "/tmp".to_string()),
            ("CARGO_BUILD_JOBS".to_string(), "32".to_string()),
            ("CMAKE_BUILD_PARALLEL_LEVEL".to_string(), "32".to_string()),
            ("MAKEFLAGS".to_string(), "-j32".to_string()),
        ];
        set_environment_value(&mut environment, "TMPDIR", "/home/test/tmp");
        set_environment_value(
            &mut environment,
            "CARGO_BUILD_JOBS",
            &BUILD_JOBS.to_string(),
        );
        set_environment_value(&mut environment, "MAKEFLAGS", &format!("-j{BUILD_JOBS}"));
        set_environment_value(
            &mut environment,
            "CMAKE_BUILD_PARALLEL_LEVEL",
            &BUILD_JOBS.to_string(),
        );
        let value = |key: &str| {
            environment
                .iter()
                .find(|(name, _)| name == key)
                .unwrap()
                .1
                .as_str()
        };
        assert_eq!(value("TMPDIR"), "/home/test/tmp");
        assert_eq!(value("CARGO_BUILD_JOBS"), "8");
        assert_eq!(value("CMAKE_BUILD_PARALLEL_LEVEL"), "8");
        assert_eq!(value("MAKEFLAGS"), "-j8");
    }

    #[test]
    fn build_cache_fingerprint_changes_with_manifest_options_and_private_environment() {
        let manifest = repository();
        let mut component = manifest.components["umbriel"].clone();
        let env = vec![(
            "PKG_CONFIG_PATH".to_string(),
            "/opt/deps/lib/pkgconfig".to_string(),
        )];
        let original = build_fingerprint(&component, SYSTEM_PREFIX, &env);

        component.build_options.push("-Dtests=disabled".to_string());
        let changed_options = build_fingerprint(&component, SYSTEM_PREFIX, &env);
        assert_ne!(original, changed_options);

        let changed_environment = build_fingerprint(
            &component,
            SYSTEM_PREFIX,
            &[(
                "PKG_CONFIG_PATH".to_string(),
                "/opt/deps-v2/lib/pkgconfig".to_string(),
            )],
        );
        assert_ne!(changed_options, changed_environment);
    }

    #[test]
    fn constructs_meson_argv_without_shell() {
        let args = meson_setup_args(
            Path::new("/tmp/build"),
            Path::new("/tmp/source"),
            &["-Dtests=disabled".to_string()],
            "/usr/local",
        )
        .unwrap();
        assert_eq!(args[0], "setup");
        assert_eq!(args[1], "/tmp/build");
        assert_eq!(args[2], "/tmp/source");
        assert!(args.contains(&"--prefix=/usr/local".to_string()));
        assert!(args.contains(&"-Dtests=disabled".to_string()));
    }

    #[test]
    fn meson_compile_uses_eight_parallel_jobs() {
        let manifest = repository();
        let component = manifest.components["umbriel"].clone();
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("source");
        fs::create_dir_all(&source).unwrap();
        let cache = directory.path().join("cache");
        let runner = FakeMeson {
            artifacts: component.artifacts.clone(),
            env_calls: std::cell::RefCell::new(Vec::new()),
        };
        build_component(
            &component,
            &"d".repeat(40),
            &source,
            &cache,
            SYSTEM_PREFIX,
            &[],
            &runner,
        )
        .unwrap();

        let captured = runner.env_calls.borrow();
        let env = &captured
            .iter()
            .find(|(command, _)| command == "compile")
            .expect("meson compile environment was not captured")
            .1;
        let value = |key: &str| {
            env.iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value.as_str())
                .expect("build job setting is missing")
        };
        assert_eq!(value("CARGO_BUILD_JOBS"), "8");
        assert_eq!(value("CMAKE_BUILD_PARALLEL_LEVEL"), "8");
        assert_eq!(value("MAKEFLAGS"), "-j8");
    }

    #[test]
    fn meson_test_tmpdir_keeps_wayland_socket_path_within_unix_limit() {
        let manifest = repository();
        let component = manifest.components["noctalia-greeter"].clone();
        let directory = tempfile::tempdir().unwrap();
        let base_length = directory.path().to_str().unwrap().len();
        assert!(base_length < 38);
        let cache = directory.path().join("a".repeat(38 - base_length));
        fs::create_dir_all(&cache).unwrap();
        let source = cache.join("source");
        fs::create_dir_all(&source).unwrap();
        let runner = FakeMeson {
            artifacts: component.artifacts.clone(),
            env_calls: std::cell::RefCell::new(Vec::new()),
        };
        build_component(
            &component,
            &"c".repeat(40),
            &source,
            &cache,
            SYSTEM_PREFIX,
            &[],
            &runner,
        )
        .unwrap();

        let captured = runner.env_calls.borrow();
        let env = &captured
            .iter()
            .find(|(command, _)| command == "test")
            .expect("meson test environment was not captured")
            .1;
        let tmpdir = env
            .iter()
            .find(|(key, _)| key == "TMPDIR")
            .map(|(_, value)| value.as_str())
            .expect("meson test TMPDIR is missing");
        let socket = format!("{tmpdir}/noctalia-user-switch-run.XXXXXX/runtime/wayland-0");
        assert!(
            socket.len() <= 107,
            "greeter test socket path is {} bytes: {socket}",
            socket.len()
        );
    }

    #[test]
    fn build_order_ignores_runtime_component_cycle() {
        let manifest = repository();
        let selected = manifest.ecosystem.components.clone();
        let order = build_order(&manifest, &selected).unwrap();
        assert_eq!(order, selected);
    }

    #[test]
    fn rejects_invalid_meson_options() {
        assert!(validate_build_options(&["--tests=disabled".to_string()]).is_err());
        assert!(validate_build_options(&["-Dtests".to_string()]).is_err());
        assert!(validate_build_options(&["-Dtests=disabled".to_string()]).is_ok());
        assert!(validate_build_options(&["-Dfoo=bar baz".to_string()]).is_err());
    }

    #[test]
    fn rejects_unsafe_artifacts() {
        assert!(validate_artifacts(&["../escape".to_string()]).is_err());
        assert!(validate_artifacts(&["/absolute".to_string()]).is_err());
        assert!(validate_artifacts(&["bin/tool".to_string()]).is_ok());
    }

    #[test]
    fn build_and_inventory_with_fake_meson() {
        let manifest = repository();
        let component = manifest.components["umbriel"].clone();
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("source");
        fs::create_dir_all(&source).unwrap();
        fs::write(source.join("marker"), "source").unwrap();
        let cache = directory.path().join("cache");

        let outcome = build_component(
            &component,
            &"a".repeat(40),
            &source,
            &cache,
            SYSTEM_PREFIX,
            &[],
            &FakeMeson {
                artifacts: component.artifacts.clone(),
                env_calls: std::cell::RefCell::new(Vec::new()),
            },
        )
        .unwrap();

        assert!(outcome.staging_dir.join("usr/local/bin/umbriel").is_file());
        assert!(outcome
            .inventory
            .files
            .iter()
            .any(|file| file.path == "usr/local/bin/umbriel"));
        assert!(outcome.inventory_path.is_file());
        assert_eq!(fs::read_to_string(source.join("marker")).unwrap(), "source");
        let saved: StagingInventory =
            toml::from_str(&fs::read_to_string(&outcome.inventory_path).unwrap()).unwrap();
        assert_eq!(saved, outcome.inventory);
    }

    #[test]
    fn failed_build_keeps_source_and_removes_staging() {
        let manifest = repository();
        let component = manifest.components["umbriel"].clone();
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("source");
        fs::create_dir_all(&source).unwrap();
        fs::write(source.join("marker"), "source").unwrap();
        let cache = directory.path().join("cache");

        assert!(build_component(
            &component,
            &"b".repeat(40),
            &source,
            &cache,
            SYSTEM_PREFIX,
            &[],
            &FailingMeson,
        )
        .is_err());
        assert_eq!(fs::read_to_string(source.join("marker")).unwrap(), "source");
        let fingerprint = build_fingerprint(&component, SYSTEM_PREFIX, &[]);
        let failed_build_dir = cache
            .join("build/umbriel")
            .join(format!("{}-{fingerprint}", "b".repeat(40)));
        let failed_staging_dir = cache
            .join("staging/umbriel")
            .join(format!("{}-{fingerprint}", "b".repeat(40)));
        assert!(!failed_build_dir.exists());
        assert!(!failed_staging_dir.exists());
        assert!(!cache
            .join("staging/umbriel")
            .join(format!("{}-{fingerprint}", "b".repeat(40)))
            .join("usr/local/bin/umbriel")
            .exists());
    }

    #[test]
    fn inventory_hashes_files_and_symlinks() {
        let directory = tempfile::tempdir().unwrap();
        let staging = directory.path().join("staging");
        fs::create_dir_all(staging.join("usr/local/bin")).unwrap();
        fs::write(staging.join("usr/local/bin/tool"), "hello").unwrap();
        let inventory = inventory_for("umbriel", &"c".repeat(40), &staging, "/usr/local").unwrap();
        let tool = inventory
            .files
            .iter()
            .find(|file| file.path == "usr/local/bin/tool")
            .unwrap();
        assert_eq!(tool.kind, StagedKind::File);
        assert_eq!(
            tool.sha256,
            "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
        );

        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            symlink("tool", staging.join("usr/local/bin/link")).unwrap();
            let inventory =
                inventory_for("umbriel", &"c".repeat(40), &staging, "/usr/local").unwrap();
            let link = inventory
                .files
                .iter()
                .find(|file| file.path == "usr/local/bin/link")
                .unwrap();
            assert_eq!(link.kind, StagedKind::Symlink);
            assert_eq!(link.target.as_deref(), Some("tool"));
        }
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlink_that_escapes_staging() {
        use std::os::unix::fs::symlink;

        let directory = tempfile::tempdir().unwrap();
        let staging = directory.path().join("staging");
        fs::create_dir_all(staging.join("usr/local/bin")).unwrap();
        fs::write(directory.path().join("outside"), "outside").unwrap();
        symlink("../../../outside", staging.join("usr/local/bin/escape")).unwrap();

        assert!(inventory_for("umbriel", &"d".repeat(40), &staging, "/usr/local",).is_err());
    }
}
