use std::fs;
use std::path::Path;

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

#[test]
fn cargo_builds_both_the_riceshower_cli_and_desktop_frontend() {
    let manifest: toml::Value =
        toml::from_str(&fs::read_to_string(root().join("Cargo.toml")).unwrap()).unwrap();
    let bins = manifest
        .get("bin")
        .and_then(toml::Value::as_array)
        .expect("Cargo.toml must declare explicit application binaries");
    for expected in ["riceshower", "riceshower-gui"] {
        assert!(
            bins.iter()
                .any(|bin| { bin.get("name").and_then(toml::Value::as_str) == Some(expected) }),
            "missing binary target {expected}"
        );
    }
}

#[test]
fn desktop_frontend_is_a_native_rust_application_with_lifecycle_actions() {
    let source = fs::read_to_string(root().join("src/bin/riceshower-gui.rs"))
        .expect("the Rust desktop frontend must exist");
    for action in ["Install", "Update", "Diagnostics", "Uninstall"] {
        assert!(
            source.contains(action),
            "desktop frontend is missing the {action} action"
        );
    }
}

#[test]
fn desktop_entry_points_to_the_gui_binary() {
    let desktop = fs::read_to_string(root().join("share/applications/riceshower.desktop"))
        .expect("the desktop launcher must be shipped");
    assert!(desktop.contains("Type=Application"));
    assert!(desktop.contains("Exec=riceshower-gui"));
    assert!(desktop.contains("Categories=System;Settings;"));
    assert!(desktop.contains("Icon=applications-system"));
}

#[test]
fn release_bundle_contains_both_frontends_and_desktop_launcher() {
    let workflow = fs::read_to_string(root().join(".github/workflows/release.yml")).unwrap();
    assert!(workflow.contains("target/release/riceshower"));
    assert!(workflow.contains("target/release/riceshower-gui"));
    assert!(workflow.contains("share/applications/riceshower.desktop"));
    let installer = fs::read_to_string(root().join("scripts/install-riceshower-app.sh")).unwrap();
    assert!(installer.contains("riceshower-gui"));
    assert!(installer.contains("APP_DATA=\"$DATA_HOME/riceshower\""));
}

#[test]
fn desktop_frontend_delegates_authorization_to_the_session_polkit_agent() {
    let source = fs::read_to_string(root().join("src/bin/riceshower-gui.rs")).unwrap();
    assert!(source.contains("RICESHOWER_GUI_POLKIT"));
    assert!(!source.contains("SUDO_ASKPASS"));
    assert!(!source.contains("RICESHOWER_GUI_ASKPASS"));
    assert!(!source.contains("struct AskpassApp"));
}

#[test]
fn desktop_frontend_exposes_package_manager_selection() {
    let source = fs::read_to_string(root().join("src/bin/riceshower-gui.rs")).unwrap();
    assert!(source.contains("Package managers"));
    assert!(source.contains("--managers"));
}

#[test]
fn installer_refreshes_both_frontends_after_an_update() {
    let install = fs::read_to_string(root().join("install.sh")).unwrap();
    assert!(install.contains("build --locked --quiet --release --bins --manifest-path"));
    assert!(install.contains("wizard|install|update"));
    assert!(install.contains("scripts/install-riceshower-app.sh"));
}

#[test]
fn desktop_polkit_runtime_is_installed_on_every_supported_debian_suite() {
    let root = root();
    let noctalia: toml::Value = toml::from_str(
        &fs::read_to_string(root.join("manifest/components/noctalia.toml")).unwrap(),
    )
    .unwrap();
    let runtime = noctalia["runtime_dependencies"]
        .as_array()
        .expect("Noctalia must declare runtime dependencies");
    assert!(
        runtime
            .iter()
            .any(|dependency| dependency.as_str() == Some("pkexec")),
        "the GUI invokes pkexec, so Noctalia must install the pkexec runtime"
    );

    for suite in ["stable", "testing", "sid"] {
        let distro: toml::Value = toml::from_str(
            &fs::read_to_string(root.join(format!("manifest/distros/debian-{suite}.toml")))
                .unwrap(),
        )
        .unwrap();
        assert_eq!(
            distro["package_map"]["pkexec"].as_str(),
            Some("pkexec"),
            "Debian {suite} must map the pkexec runtime package"
        );
    }

    let workflow = fs::read_to_string(root.join(".github/workflows/ci.yml")).unwrap();
    let package_probe = workflow
        .lines()
        .find(|line| line.contains("apt-cache show"))
        .expect("Debian CI must probe runtime package availability");
    assert!(
        package_probe
            .split_whitespace()
            .any(|package| package == "pkexec"),
        "Debian CI must verify pkexec is available in every supported suite"
    );
}

#[test]
fn ci_artifact_upload_uses_a_node24_compatible_action() {
    let workflow = fs::read_to_string(root().join(".github/workflows/ci.yml")).unwrap();
    assert!(
        workflow.contains("actions/upload-artifact@v7"),
        "CI must use the maintained Node.js 24 upload-artifact runtime"
    );
}
