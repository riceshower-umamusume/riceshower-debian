use std::fs;
use std::path::Path;

#[test]
fn lotus_is_built_from_pinned_source_outside_apt_owned_usr() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let manifest = fs::read_to_string(root.join("apps/fcitx5-lotus.toml")).unwrap();
    let parsed: toml::Value = toml::from_str(&manifest).unwrap();

    assert_eq!(parsed["id"].as_str(), Some("fcitx5-lotus"));
    assert_eq!(parsed["kind"].as_str(), Some("source"));
    assert_eq!(
        parsed["git_commit"].as_str(),
        Some("e87b261c66b66d8241d26fe310a3708db1c68605")
    );
    let build = parsed["build_command"].as_array().unwrap();
    let build = build
        .iter()
        .filter_map(toml::Value::as_str)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(build.contains("CMAKE_INSTALL_PREFIX=/usr/local"));
    assert!(build.contains("FCITX_INSTALL_USE_FCITX_SYS_PATHS=OFF"));
    assert!(build.contains("BUILD_TESTING=ON"));
    assert!(build.contains("cmake --build"));
    assert!(build.contains("ctest --test-dir"));
    assert!(!build.contains("CMAKE_INSTALL_PREFIX=/usr "));

    let install = parsed["install_command"].as_array().unwrap();
    let install = install
        .iter()
        .filter_map(toml::Value::as_str)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(install.contains("cmake --install"));
    assert!(install.contains("systemd-sysusers"));
    assert!(install.contains("udevadm"));
    assert!(install.contains("modprobe uinput"));
    assert!(install.contains("fcitx5-lotus-server@"));
    assert!(install.contains("environment.d"));
}

#[test]
fn lotus_runtime_contract_checks_plugin_and_service() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let manifest = fs::read_to_string(root.join("apps/fcitx5-lotus.toml")).unwrap();
    let parsed: toml::Value = toml::from_str(&manifest).unwrap();
    assert!(parsed["verify_command"].is_array());
    let notes = parsed["notes"].as_str().unwrap();
    assert!(notes.contains("/usr/local"));
    assert!(notes.contains("Fcitx"));
}

#[test]
fn lotus_headless_tests_use_a_private_xdg_runtime_directory() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let script =
        fs::read_to_string(root.join("tests/fcitx5-lotus-source-build.sh")).unwrap();
    assert!(script.contains("XDG_RUNTIME_DIR"));
    assert!(script.contains("chmod 700"));
    assert!(script.contains("dbus-run-session -- ctest"));
}
