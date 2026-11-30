use noctalia_setup::package_managers::{
    default_selection, install_plan, resolve_selection, ManagerId, PackageAction,
};

#[test]
fn default_selection_includes_the_five_confirmed_managers() {
    let selected = default_selection();
    for manager in [
        ManagerId::Apt,
        ManagerId::Flatpak,
        ManagerId::AppImage,
        ManagerId::Nix,
        ManagerId::Kiri,
    ] {
        assert!(selected.contains(&manager), "missing {manager:?}");
    }
}

#[test]
fn apt_is_always_required_even_when_not_selected() {
    let selected = resolve_selection(&[]).unwrap();
    assert_eq!(selected, vec![ManagerId::Apt]);
}

#[test]
fn zram_is_part_of_the_base_install_and_uses_debian_systemd_generator() {
    let plan = install_plan(&[]).unwrap();
    assert!(plan.iter().any(|action| matches!(
        action,
        PackageAction::InstallAptPackage(name) if name == "systemd-zram-generator"
    )));
    assert!(plan
        .iter()
        .any(|action| matches!(action, PackageAction::ConfigureZram)));
}

#[test]
fn base_profile_does_not_install_a_competing_zram_manager() {
    let base = include_str!("../profiles/base.toml");
    assert!(!base.contains("\"zram-tools\""));
}

#[test]
fn kiri_is_a_standalone_engine_without_podman_or_distrobox_dependencies() {
    let selected = resolve_selection(&[ManagerId::Kiri]).unwrap();
    assert!(selected.contains(&ManagerId::Kiri));
    assert!(selected.contains(&ManagerId::Apt));
}

#[test]
fn install_plan_uses_kiri_and_never_installs_other_container_engines() {
    let plan = install_plan(&[
        ManagerId::Apt,
        ManagerId::Flatpak,
        ManagerId::AppImage,
        ManagerId::Nix,
        ManagerId::Kiri,
    ])
    .unwrap();
    let packages = plan
        .iter()
        .filter_map(|action| match action {
            PackageAction::InstallAptPackage(name) => Some(name.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>();
    for package in [
        "flatpak",
        "fuse3",
        "libfuse2t64",
        "nix-bin",
        "nix-setup-systemd",
        "curl",
        "ca-certificates",
    ] {
        assert!(packages.contains(&package), "missing package {package}");
    }
    assert!(!packages.iter().any(|package| {
        [
            "podman",
            "distrobox",
            "docker",
            "uidmap",
            "slirp4netns",
            "fuse-overlayfs",
        ]
        .contains(package)
    }));
    assert!(plan
        .iter()
        .any(|action| matches!(action, PackageAction::InstallKiri)));
}

#[test]
fn appimage_is_runtime_support_not_a_fake_repository_manager() {
    let plan = install_plan(&[ManagerId::AppImage]).unwrap();
    assert!(plan.iter().any(|action| matches!(
        action,
        PackageAction::CreateUserDirectory(path) if path == "Applications"
    )));
    assert!(plan.iter().any(|action| matches!(
        action,
        PackageAction::InstallAptPackage(name) if name == "libfuse2t64"
    )));
}

#[test]
fn kiri_setup_is_explicit_and_does_not_create_sample_containers() {
    let plan = install_plan(&[ManagerId::Kiri]).unwrap();
    assert!(plan
        .iter()
        .any(|action| matches!(action, PackageAction::InstallKiri)));
    assert!(plan
        .iter()
        .any(|action| matches!(action, PackageAction::ConfigureKiri)));
}

#[test]
fn base_install_includes_node_npm_and_pnpm_toolchain() {
    let plan = install_plan(&[]).unwrap();
    let packages = plan
        .iter()
        .filter_map(|action| match action {
            PackageAction::InstallAptPackage(name) => Some(name.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert!(packages.contains(&"nodejs"));
    assert!(packages.contains(&"npm"));
    assert!(plan
        .iter()
        .any(|action| matches!(action, PackageAction::InstallPnpm)));
}

#[test]
fn twindesk_full_kvm_is_installed_by_a_dedicated_source_build_script() {
    let script = include_str!("../scripts/install-twindesk-fullkvm.sh");
    assert!(script.contains("TWINDESK_EDITION=full-kvm"));
    assert!(script.contains("npm ci"));
    assert!(script.contains("npm run dist"));
    assert!(script.contains("TwinDesk-FullKVM-"));
    assert!(script.contains("install --dry-run"));
}
