use crate::build;
use crate::deploy;
use crate::manifest;
use crate::manifest::Manifest;
use crate::process::{SudoRunner, SystemRunner};
use crate::source;
use crate::state;
use anyhow::Result;
use sha2::{Digest, Sha256};
use std::env;
use std::path::Path;

pub const PREFIX: &str = "/opt/noctalia/deps";

fn debian_multiarch_triplet() -> String {
    let triplet = match env::consts::ARCH {
        "x86_64" => "x86_64-linux-gnu",
        "aarch64" => "aarch64-linux-gnu",
        "arm" => "arm-linux-gnueabihf",
        "riscv64" => "riscv64-linux-gnu",
        "powerpc64" => "powerpc64le-linux-gnu",
        "s390x" => "s390x-linux-gnu",
        other => return format!("{other}-linux-gnu"),
    };
    triplet.to_string()
}

#[cfg(test)]
pub fn environment() -> Vec<(String, String)> {
    environment_with_fingerprint("")
}

fn build_path_from(current: Option<&std::ffi::OsStr>) -> String {
    let mut paths = vec![Path::new(PREFIX).join("bin")];
    if let Some(current) = current {
        paths.extend(env::split_paths(current));
    }
    for directory in [
        "/usr/local/sbin",
        "/usr/local/bin",
        "/usr/sbin",
        "/usr/bin",
        "/sbin",
        "/bin",
    ] {
        let path = Path::new(directory).to_path_buf();
        if !paths.contains(&path) {
            paths.push(path);
        }
    }
    env::join_paths(paths)
        .unwrap_or_else(|_| {
            std::ffi::OsString::from(
                "/opt/noctalia/deps/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin",
            )
        })
        .to_string_lossy()
        .into_owned()
}

fn build_path() -> String {
    build_path_from(env::var_os("PATH").as_deref())
}

fn environment_with_fingerprint(fingerprint: &str) -> Vec<(String, String)> {
    let lib = format!("{PREFIX}/lib");
    let lib64 = format!("{PREFIX}/lib64");
    let lib_arch = format!("{lib}/{}", debian_multiarch_triplet());
    let pkg_config = [
        format!("{lib}/pkgconfig"),
        format!("{lib64}/pkgconfig"),
        format!("{lib_arch}/pkgconfig"),
        format!("{PREFIX}/share/pkgconfig"),
    ]
    .join(":");
    let library_path = format!("{lib}:{lib64}:{lib_arch}");
    let path = build_path();
    let mut values = vec![
        ("PKG_CONFIG_PATH".to_string(), pkg_config),
        ("LD_LIBRARY_PATH".to_string(), library_path),
        ("PATH".to_string(), path),
        ("CMAKE_PREFIX_PATH".to_string(), PREFIX.to_string()),
        (
            "LDFLAGS".to_string(),
            format!("-Wl,-rpath,{lib_arch}:{lib64}:{lib}"),
        ),
    ];
    if !fingerprint.is_empty() {
        values.push((
            "RICESHOWER_PRIVATE_DEPS_FINGERPRINT".to_string(),
            fingerprint.to_string(),
        ));
    }
    values
}

fn private_manifest_fingerprint(
    components: &std::collections::BTreeMap<String, manifest::ComponentManifest>,
) -> String {
    format!("{:x}", Sha256::digest(format!("{components:?}").as_bytes()))
}

pub fn environment_for_manifest(manifest: &Manifest) -> Result<Vec<(String, String)>> {
    let components = manifest::load_private(&manifest.root)?;
    let fingerprint = private_manifest_fingerprint(&components);
    Ok(environment_with_fingerprint(&fingerprint))
}

pub fn build_all(manifest: &Manifest, cache: &Path, sudo: &SudoRunner<SystemRunner>) -> Result<()> {
    let components = manifest::load_private(&manifest.root)?;
    if components.is_empty() {
        return Ok(());
    }
    let ids: Vec<String> = components.keys().cloned().collect();
    let order = build::build_order_components(&components, &ids)?;
    let fingerprint = private_manifest_fingerprint(&components);
    let env = environment_with_fingerprint(&fingerprint);
    for id in order {
        let component = &components[&id];
        let commit = component.git_ref.clone();
        println!("building private dependency {id} @ {commit}...");
        let source_dir = source::acquire_component(component, &commit, &SystemRunner)?;
        let outcome = build::build_component(
            component,
            &commit,
            &source_dir,
            cache,
            PREFIX,
            &env,
            &SystemRunner,
        )?;
        let files = vec![deploy::DeployComponent {
            id: outcome.component,
            commit: outcome.commit,
            staging_dir: outcome.staging_dir,
            inventory: outcome.inventory,
        }];
        println!("deploying private dependency {id} to {PREFIX}...");
        let writer = deploy::SudoWriter { runner: sudo };
        deploy::deploy_components_preserving_host_state(
            Path::new("/"),
            &files,
            &state::state_path(),
            &writer,
            false,
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod environment_tests {
    use super::{environment, PREFIX};

    #[test]
    fn private_build_path_adds_linker_directories_when_calling_path_omits_sbin() {
        let path = super::build_path_from(Some(std::ffi::OsStr::new("/usr/bin:/bin")));
        let entries = std::env::split_paths(std::ffi::OsStr::new(&path)).collect::<Vec<_>>();
        assert!(entries
            .iter()
            .any(|entry| entry == std::path::Path::new("/usr/sbin")));
        assert!(entries
            .iter()
            .any(|entry| entry == std::path::Path::new("/usr/bin")));
        assert!(entries
            .iter()
            .any(|entry| entry == std::path::Path::new("/opt/noctalia/deps/bin")));
    }

    #[test]
    fn private_dependency_manifest_changes_invalidate_component_build_environment() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("manifest");
        let manifest = crate::manifest::load(&root).unwrap();
        let values = super::environment_for_manifest(&manifest).unwrap();
        assert!(values.iter().any(|(name, value)| {
            name == "RICESHOWER_PRIVATE_DEPS_FINGERPRINT" && value.len() == 64
        }));
    }

    #[test]
    fn private_multiarch_libraries_are_available_to_pkg_config_and_runtime_linkers() {
        let multiarch = match std::env::consts::ARCH {
            "x86_64" => "x86_64-linux-gnu",
            "aarch64" => "aarch64-linux-gnu",
            other => panic!("test needs an explicit Debian multiarch mapping for {other}"),
        };
        let library_dir = format!("{PREFIX}/lib/{multiarch}");
        let values = environment();
        let value = |key: &str| {
            values
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value.as_str())
                .unwrap()
        };

        assert!(value("PKG_CONFIG_PATH").contains(&format!("{library_dir}/pkgconfig")));
        assert!(value("LD_LIBRARY_PATH").contains(&library_dir));
        let path =
            std::env::split_paths(std::ffi::OsStr::new(value("PATH"))).collect::<Vec<_>>();
        assert!(
            path.iter()
                .any(|entry| entry == std::path::Path::new("/usr/sbin")),
            "private build PATH must retain /usr/sbin so GCC collect2 can locate ld"
        );
        assert!(
            path.iter()
                .any(|entry| entry == std::path::Path::new("/usr/bin")),
            "private build PATH must retain /usr/bin"
        );
        assert!(value("LDFLAGS").contains(&format!("-Wl,-rpath,{library_dir}")));
    }
}
