use std::fs;
use std::path::Path;

#[test]
fn opencode_desktop_builds_from_pinned_source_for_both_architectures() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let manifest = fs::read_to_string(root.join("apps/opencode-desktop.toml")).unwrap();
    let parsed: toml::Value = toml::from_str(&manifest).unwrap();

    assert_eq!(parsed["id"].as_str(), Some("opencode-desktop"));
    assert_eq!(parsed["kind"].as_str(), Some("source"));
    assert_eq!(
        parsed["git_commit"].as_str(),
        Some("6a441e6934d2f124e65394fa489f5650b2223859")
    );
    let build = parsed["build_command"].as_array().unwrap();
    let build = build
        .iter()
        .filter_map(toml::Value::as_str)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(build.contains("bun install --frozen-lockfile"));
    assert!(build.contains("packages/cli build --single --baseline"));
    assert!(build.contains("packages/cli build --single"));
    assert!(build.contains("packages/desktop typecheck"));
    assert!(build.contains("packages/desktop test"));
    assert!(build.contains("electron-builder --linux deb"));
    assert!(!manifest.contains("opencode.ai/update/api/latest/desktop/opencode"));
}

#[test]
fn opencode_desktop_installer_checks_local_package_name_and_architecture() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let manifest = fs::read_to_string(root.join("apps/opencode-desktop.toml")).unwrap();
    let parsed: toml::Value = toml::from_str(&manifest).unwrap();
    assert!(parsed["install_command"].is_array());
    assert!(manifest.contains("dpkg-deb -f"));
    assert!(manifest.contains("apt-get install -y"));
    assert!(parsed["verify_command"].is_array());
    let source = fs::read_to_string(root.join("src/apps.rs")).unwrap();
    assert!(source.contains("package_name.trim() != \"opencode\""));
    assert!(source.contains("package_arch.trim() != arch"));
    let script = fs::read_to_string(root.join("scripts/install-opencode-desktop.sh")).unwrap();
    assert!(script.contains("install-app opencode-desktop"));
    assert!(script.contains("--dry-run"));
    assert!(!script.contains("@opencode/cli"));
}
