use crate::deploy;
use crate::manifest::DistroManifest;
use crate::process::{Runner, SudoRunner, SystemRunner};
use anyhow::{bail, Context, Result};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

const GRUB_INSTALL: &str = "/usr/sbin/grub-install";
const UPDATE_GRUB: &str = "/usr/sbin/update-grub";
const GRUB_WALLPAPER_URL: &str = "https://www.dropbox.com/scl/fi/qsrnh0efwvtn217nl3io8/G0mhQeEaMAU2zZl.jpg_large.jpg?rlkey=g3h3kcwvjx73s9j9jrkx8p3ba&dl=1";
const GRUB_WALLPAPER_PATH: &str = "/boot/grub/riceshower-wallpaper.jpg";

pub fn boot(
    distro: &DistroManifest,
    disk: Option<&Path>,
    efi_dir: &Path,
    dry_run: bool,
    yes: bool,
) -> Result<()> {
    if !yes && !dry_run {
        bail!("boot requires --yes (it writes the bootloader); use --dry-run first");
    }
    let runner = SystemRunner;
    let uefi = Path::new("/sys/firmware/efi").is_dir();
    let architecture = runner.run("dpkg", &["--print-architecture"])?;
    if !architecture.success {
        bail!("could not detect Debian architecture: {}", architecture.stderr.trim());
    }
    let (grub_target, grub_package, efi_loader) =
        grub_target_for(architecture.stdout.trim(), uefi)?;
    let disk = match disk {
        Some(path) => path.to_path_buf(),
        None => detect_root_disk(&runner)?,
    };
    validate_install_disk(&runner, &disk)?;
    if uefi {
        validate_efi_mount(&runner, efi_dir)?;
    }
    let mut packages = vec!["os-prober".to_string(), "curl".to_string()];
    if uefi {
        packages.extend([grub_package.to_string(), "efibootmgr".to_string()]);
    } else {
        packages.push(grub_package.to_string());
    }
    println!("boot plan");
    println!("  firmware: {}", if uefi { "UEFI" } else { "BIOS" });
    println!("  root disk: {}", disk.display());
    println!("  packages: {}", packages.join(", "));
    let mut commands: Vec<Vec<String>> = Vec::new();
    if uefi {
        commands.push(vec![
            GRUB_INSTALL.into(),
            format!("--target={grub_target}"),
            "--efi-directory".into(),
            efi_dir.display().to_string(),
            "--bootloader-id=debian".into(),
            "--recheck".into(),
        ]);
    } else {
        commands.push(vec![
            GRUB_INSTALL.into(),
            format!("--target={grub_target}"),
            "--recheck".into(),
            disk.display().to_string(),
        ]);
    }
    commands.push(vec![UPDATE_GRUB.into()]);
    for command in &commands {
        println!("  {}", command.join(" "));
    }
    if dry_run {
        println!("dry-run: no bootloader changes made");
        return Ok(());
    }
    let sudo = SudoRunner::new(SystemRunner);
    if !uefi {
        let selections = format!(
            "grub-pc grub-pc/install_devices multiselect {}\n",
            disk.display()
        );
        let output = sudo.run_with_stdin("debconf-set-selections", &[], &selections)?;
        if !output.success {
            bail!("debconf-set-selections failed: {}", output.stderr.trim());
        }
    }
    deploy::install_packages(distro, &packages, &sudo)?;
    let mut wallpaper_backup = None;
    for command in &commands {
        let args: Vec<&str> = command.iter().skip(1).map(String::as_str).collect();
        let output = sudo.run(&command[0], &args)?;
        if !output.success {
            if command[0] == UPDATE_GRUB {
                if let Some(backup) = &wallpaper_backup {
                    if let Err(error) = restore_grub_wallpaper(&sudo, backup) {
                        eprintln!("warning: GRUB wallpaper rollback failed: {error:#}");
                    }
                }
            }
            bail!(
                "{} failed: {}",
                command.join(" "),
                if output.stderr.trim().is_empty() {
                    output.stdout.trim()
                } else {
                    output.stderr.trim()
                }
            );
        }
        if command[0] == GRUB_INSTALL {
            wallpaper_backup = match configure_grub_wallpaper(&sudo) {
                Ok(backup) => backup,
                Err(error) => {
                    eprintln!("warning: could not configure the Dropbox GRUB wallpaper: {error:#}");
                    None
                }
            };
            if wallpaper_backup.is_some() {
                println!("boot: GRUB wallpaper configured from Dropbox");
            }
        }
    }
    if uefi {
        ensure_efi_entry(&runner, &sudo, efi_dir, efi_loader)?;
    }
    println!(
        "boot: GRUB installed on {}; reboot and select Debian",
        disk.display()
    );
    Ok(())
}

#[derive(Debug, Clone)]
struct GrubWallpaperBackup {
    defaults: String,
    wallpaper: Option<String>,
}

fn restore_grub_wallpaper(
    sudo: &SudoRunner<SystemRunner>,
    backup: &GrubWallpaperBackup,
) -> Result<()> {
    let defaults = sudo.run("cp", &["-a", &backup.defaults, "/etc/default/grub"])?;
    if !defaults.success {
        bail!(
            "restoring /etc/default/grub failed: {}",
            defaults.stderr.trim()
        );
    }
    if let Some(wallpaper) = &backup.wallpaper {
        let restored = sudo.run("cp", &["-a", wallpaper, GRUB_WALLPAPER_PATH])?;
        if !restored.success {
            bail!(
                "restoring GRUB wallpaper failed: {}",
                restored.stderr.trim()
            );
        }
    } else {
        let removed = sudo.run("rm", &["-f", "--", GRUB_WALLPAPER_PATH])?;
        if !removed.success {
            bail!(
                "removing newly installed GRUB wallpaper failed: {}",
                removed.stderr.trim()
            );
        }
    }
    Ok(())
}

fn configure_grub_wallpaper(
    sudo: &SudoRunner<SystemRunner>,
) -> Result<Option<GrubWallpaperBackup>> {
    let runner = SystemRunner;
    let temp = std::env::temp_dir().join(format!(
        "riceshower-grub-wallpaper-{}.jpg",
        std::process::id()
    ));
    let temp_str = temp.to_string_lossy().into_owned();
    let download = runner.run(
        "curl",
        &[
            "--fail",
            "--location",
            "--silent",
            "--show-error",
            "--retry",
            "3",
            "--connect-timeout",
            "15",
            "--max-time",
            "120",
            "--output",
            &temp_str,
            GRUB_WALLPAPER_URL,
        ],
    );
    match download {
        Ok(output) if output.success => {}
        Ok(output) => {
            eprintln!(
                "warning: Dropbox wallpaper download failed: {}",
                output.stderr.trim()
            );
            let _ = fs::remove_file(&temp);
            return Ok(None);
        }
        Err(error) => {
            eprintln!("warning: cannot start curl for GRUB wallpaper: {error:#}");
            let _ = fs::remove_file(&temp);
            return Ok(None);
        }
    }

    let bytes = fs::read(&temp).context("reading downloaded GRUB wallpaper")?;
    if bytes.len() < 1024
        || !bytes.starts_with(&[0xff, 0xd8, 0xff])
        || !bytes.ends_with(&[0xff, 0xd9])
    {
        let _ = fs::remove_file(&temp);
        bail!("downloaded Dropbox file is not a valid JPEG image");
    }

    let grub_defaults = Path::new("/etc/default/grub");
    let original = fs::read_to_string(grub_defaults)
        .context("reading /etc/default/grub before wallpaper configuration")?;
    let backup = format!(
        "/etc/default/grub.riceshower-backup-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    );
    let backup_output = sudo.run("cp", &["-a", "/etc/default/grub", &backup])?;
    if !backup_output.success {
        let _ = fs::remove_file(&temp);
        bail!(
            "backing up /etc/default/grub failed: {}",
            backup_output.stderr.trim()
        );
    }

    let wallpaper_backup = format!(
        "{}.riceshower-backup-{}",
        GRUB_WALLPAPER_PATH,
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    );
    let wallpaper_exists = Path::new(GRUB_WALLPAPER_PATH).exists();
    if wallpaper_exists {
        let backup = sudo.run("cp", &["-a", GRUB_WALLPAPER_PATH, &wallpaper_backup])?;
        if !backup.success {
            let _ = fs::remove_file(&temp);
            bail!(
                "backing up existing GRUB wallpaper failed: {}",
                backup.stderr.trim()
            );
        }
    }

    let install = sudo.run(
        "install",
        &["-D", "-m", "0644", &temp_str, GRUB_WALLPAPER_PATH],
    )?;
    let _ = fs::remove_file(&temp);
    if !install.success {
        if let Some(wallpaper) = wallpaper_exists.then_some(wallpaper_backup.as_str()) {
            let _ = sudo.run("cp", &["-a", wallpaper, GRUB_WALLPAPER_PATH]);
        } else {
            let _ = sudo.run("rm", &["-f", "--", GRUB_WALLPAPER_PATH]);
        }
        bail!(
            "installing GRUB wallpaper failed: {}",
            install.stderr.trim()
        );
    }
    let mut updated = original
        .lines()
        .filter(|line| !line.trim_start().starts_with("GRUB_BACKGROUND="))
        .collect::<Vec<_>>()
        .join("\n");
    if !updated.is_empty() {
        updated.push('\n');
    }
    updated.push_str(&format!("GRUB_BACKGROUND=\"{}\"\n", GRUB_WALLPAPER_PATH));

    let config_temp =
        std::env::temp_dir().join(format!("riceshower-grub-defaults-{}", std::process::id()));
    {
        let mut file =
            fs::File::create(&config_temp).context("creating temporary GRUB defaults file")?;
        file.write_all(updated.as_bytes())
            .context("writing temporary GRUB defaults file")?;
        file.sync_all()
            .context("syncing temporary GRUB defaults file")?;
    }
    let config_temp_str = config_temp.to_string_lossy().into_owned();
    let config_output = sudo.run(
        "install",
        &["-m", "0644", &config_temp_str, "/etc/default/grub"],
    )?;
    let _ = fs::remove_file(&config_temp);
    if !config_output.success {
        let _ = sudo.run("cp", &["-a", &backup, "/etc/default/grub"]);
        if let Some(wallpaper) = wallpaper_exists.then_some(wallpaper_backup.as_str()) {
            let _ = sudo.run("cp", &["-a", wallpaper, GRUB_WALLPAPER_PATH]);
        } else {
            let _ = sudo.run("rm", &["-f", "--", GRUB_WALLPAPER_PATH]);
        }
        bail!(
            "writing /etc/default/grub failed: {}",
            config_output.stderr.trim()
        );
    }
    println!("boot: saved previous GRUB defaults to {backup}");
    Ok(Some(GrubWallpaperBackup {
        defaults: backup,
        wallpaper: wallpaper_exists.then_some(wallpaper_backup),
    }))
}

fn grub_target_for(architecture: &str, uefi: bool) -> Result<(&'static str, &'static str, &'static str)> {
    match (architecture, uefi) {
        ("amd64", true) => Ok(("x86_64-efi", "grub-efi-amd64", "\\EFI\\debian\\grubx64.efi")),
        ("arm64", true) => Ok(("arm64-efi", "grub-efi-arm64", "\\EFI\\debian\\grubaa64.efi")),
        ("amd64", false) => Ok(("i386-pc", "grub-pc", "")),
        ("arm64", false) => bail!("GRUB BIOS installation is not supported on arm64"),
        (other, true) => bail!("GRUB UEFI installation is not supported on Debian architecture '{other}'"),
        (other, false) => bail!("GRUB BIOS installation is not supported on Debian architecture '{other}'"),
    }
}

fn validate_efi_mount(runner: &dyn Runner, efi_dir: &Path) -> Result<()> {
    let path = efi_dir
        .to_str()
        .context("EFI mount path is not valid UTF-8")?;
    if !efi_dir.is_absolute() {
        bail!("EFI mount path must be absolute: {}", efi_dir.display());
    }

    let output = runner.run(
        "findmnt",
        &[
            "--noheadings",
            "--output",
            "SOURCE,FSTYPE",
            "--mountpoint",
            path,
        ],
    )?;
    if !output.success {
        bail!(
            "UEFI detected but {} is not an exact mountpoint; mount the EFI System Partition there",
            efi_dir.display()
        );
    }

    let fields = output.stdout.split_whitespace().collect::<Vec<_>>();
    if fields.len() != 2 || !fields[0].starts_with("/dev/") {
        bail!(
            "could not identify a block-device EFI System Partition mounted at {}",
            efi_dir.display()
        );
    }
    if !matches!(
        fields[1].to_ascii_lowercase().as_str(),
        "vfat" | "fat" | "fat12" | "fat16" | "fat32" | "msdos"
    ) {
        bail!(
            "EFI partition at {} uses unsupported filesystem '{}'; an ESP must use FAT",
            efi_dir.display(),
            fields[1]
        );
    }
    let partition = runner.run(
        "lsblk",
        &[
            "--nodeps",
            "--noheadings",
            "--output",
            "PARTTYPE",
            "--",
            fields[0],
        ],
    )?;
    if !partition.success {
        bail!(
            "could not inspect EFI partition type for {}; refusing to install GRUB",
            fields[0]
        );
    }
    let partition_type = partition.stdout.trim().to_ascii_lowercase();
    if partition_type != "c12a7328-f81f-11d2-ba4b-00a0c93ec93b" && partition_type != "0xef" {
        bail!(
            "{} is FAT but is not marked as an EFI System Partition",
            fields[0]
        );
    }
    Ok(())
}

fn validate_install_disk(runner: &dyn Runner, disk: &Path) -> Result<()> {
    let path = disk
        .to_str()
        .context("GRUB target disk path is not valid UTF-8")?;
    if !disk.is_absolute() || !path.starts_with("/dev/") {
        bail!("--disk must be an absolute block-device path, e.g. /dev/nvme0n1");
    }
    let output = runner.run(
        "lsblk",
        &["--nodeps", "--noheadings", "--output", "TYPE", "--", path],
    )?;
    if !output.success {
        bail!("lsblk could not inspect GRUB target {path}; pass a whole block device");
    }
    let device_type = output.stdout.trim();
    if device_type != "disk" {
        bail!("GRUB target {path} must be a whole disk, found device type '{device_type}'");
    }
    Ok(())
}

fn detect_root_disk(runner: &dyn Runner) -> Result<PathBuf> {
    let output = runner.run("findmnt", &["-n", "-o", "SOURCE", "/"])?;
    if !output.success {
        bail!("findmnt failed: {}", output.stderr.trim());
    }
    let source = output.stdout.trim();
    if !source.starts_with("/dev/") {
        bail!("root source is not a block device ({source}); pass --disk explicitly");
    }
    let output = runner.run("lsblk", &["-no", "PKNAME", source])?;
    let parent = output.stdout.trim();
    if !output.success || parent.is_empty() {
        bail!("cannot find the parent disk of {source}; pass --disk explicitly");
    }
    Ok(PathBuf::from(format!("/dev/{parent}")))
}

fn ensure_efi_entry(
    runner: &dyn Runner,
    sudo: &SudoRunner<SystemRunner>,
    efi_dir: &Path,
    loader: &str,
) -> Result<()> {
    let entries = sudo.run("efibootmgr", &["-v"])?;
    if entries.success && entries.stdout.to_lowercase().contains("debian") {
        println!("boot: EFI boot entry already present");
        return Ok(());
    }
    let source = runner.run(
        "findmnt",
        &["-n", "-o", "SOURCE", &efi_dir.display().to_string()],
    )?;
    let source = source.stdout.trim();
    let (disk, part) = partition_of(source)
        .with_context(|| format!("cannot derive disk/partition from ESP source {source}"))?;
    let output = sudo.run(
        "efibootmgr",
        &[
            "--create",
            "--disk",
            &disk,
            "--part",
            &part,
            "--label",
            "Debian",
            "--loader",
            loader,
        ],
    )?;
    if !output.success {
        bail!("efibootmgr --create failed: {}", output.stderr.trim());
    }
    println!("boot: created EFI entry for {loader}");
    Ok(())
}

fn partition_of(source: &str) -> Option<(String, String)> {
    let name = source.strip_prefix("/dev/")?;
    let (disk, part) = if name.starts_with("nvme") || name.starts_with("mmcblk") {
        let index = name.rfind('p')?;
        (&name[..index], &name[index + 1..])
    } else {
        let index = name.rfind(|c: char| !c.is_ascii_digit())?;
        (&name[..=index], &name[index + 1..])
    };
    if disk.is_empty() || part.is_empty() || !part.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some((format!("/dev/{disk}"), part.to_string()))
}

#[cfg(test)]
mod tests {
    use super::{partition_of, validate_efi_mount};

    #[test]
    fn nvme_partition() {
        assert_eq!(
            partition_of("/dev/nvme0n1p2"),
            Some(("/dev/nvme0n1".into(), "2".into()))
        );
    }

    #[test]
    fn sd_partition() {
        assert_eq!(
            partition_of("/dev/sda1"),
            Some(("/dev/sda".into(), "1".into()))
        );
    }

    struct LsblkRunner {
        success: bool,
        output: &'static str,
    }

    impl Runner for LsblkRunner {
        fn run(&self, program: &str, args: &[&str]) -> anyhow::Result<CommandOutput> {
            assert_eq!(program, "lsblk");
            assert!(args.contains(&"--output"));
            Ok(CommandOutput {
                success: self.success,
                code: Some(if self.success { 0 } else { 1 }),
                stdout: self.output.to_string(),
                stderr: String::new(),
            })
        }

        fn run_with_stdin(&self, _: &str, _: &[&str], _: &str) -> anyhow::Result<CommandOutput> {
            anyhow::bail!("unexpected stdin")
        }
    }

    #[test]
    fn install_disk_validation_rejects_a_partition() {
        let runner = LsblkRunner {
            success: true,
            output: "part",
        };
        assert!(super::validate_install_disk(&runner, Path::new("/dev/sda1")).is_err());
    }

    #[test]
    fn install_disk_validation_rejects_a_non_device_path() {
        let runner = LsblkRunner {
            success: true,
            output: "disk",
        };
        assert!(super::validate_install_disk(&runner, Path::new("/tmp/disk.img")).is_err());
    }

    #[test]
    fn install_disk_validation_accepts_a_whole_disk() {
        let runner = LsblkRunner {
            success: true,
            output: "disk",
        };
        assert!(super::validate_install_disk(&runner, Path::new("/dev/nvme0n1")).is_ok());
    }

    use crate::process::{CommandOutput, Runner};
    use std::path::Path;

    struct FindmntRunner {
        success: bool,
        output: &'static str,
        partition_type: &'static str,
    }

    impl Runner for FindmntRunner {
        fn run(&self, program: &str, args: &[&str]) -> anyhow::Result<CommandOutput> {
            let (success, stdout) = match program {
                "findmnt" => {
                    assert!(args.contains(&"--mountpoint"));
                    (self.success, self.output)
                }
                "lsblk" => (true, self.partition_type),
                _ => anyhow::bail!("unexpected command"),
            };
            Ok(CommandOutput {
                success,
                code: Some(if success { 0 } else { 1 }),
                stdout: stdout.to_string(),
                stderr: String::new(),
            })
        }

        fn run_with_stdin(&self, _: &str, _: &[&str], _: &str) -> anyhow::Result<CommandOutput> {
            anyhow::bail!("unexpected stdin")
        }
    }

    #[test]
    fn efi_validation_rejects_an_unmounted_directory() {
        let runner = FindmntRunner {
            success: false,
            output: "",
            partition_type: "",
        };
        assert!(validate_efi_mount(&runner, Path::new("/boot/efi")).is_err());
    }

    #[test]
    fn efi_validation_rejects_non_fat_filesystems() {
        let runner = FindmntRunner {
            success: true,
            output: "/dev/sda1 ext4",
            partition_type: "8300",
        };
        assert!(validate_efi_mount(&runner, Path::new("/boot/efi")).is_err());
    }

    struct EspPartitionRunner {
        partition_type: &'static str,
    }

    impl Runner for EspPartitionRunner {
        fn run(&self, program: &str, _: &[&str]) -> anyhow::Result<CommandOutput> {
            let stdout = match program {
                "findmnt" => "/dev/nvme0n1p1 vfat",
                "lsblk" => self.partition_type,
                _ => anyhow::bail!("unexpected command"),
            };
            Ok(CommandOutput {
                success: true,
                code: Some(0),
                stdout: stdout.to_string(),
                stderr: String::new(),
            })
        }

        fn run_with_stdin(&self, _: &str, _: &[&str], _: &str) -> anyhow::Result<CommandOutput> {
            anyhow::bail!("unexpected stdin")
        }
    }

    #[test]
    fn efi_validation_rejects_a_fat_partition_without_esp_type() {
        let runner = EspPartitionRunner {
            partition_type: "8300",
        };
        assert!(validate_efi_mount(&runner, Path::new("/boot/efi")).is_err());
    }

    #[test]
    fn efi_validation_accepts_a_gpt_esp_partition_type() {
        let runner = EspPartitionRunner {
            partition_type: "c12a7328-f81f-11d2-ba4b-00a0c93ec93b",
        };
        assert!(validate_efi_mount(&runner, Path::new("/boot/efi")).is_ok());
    }

    #[test]
    fn efi_validation_accepts_a_mounted_fat_esp() {
        let runner = FindmntRunner {
            success: true,
            output: "/dev/nvme0n1p1 vfat",
            partition_type: "c12a7328-f81f-11d2-ba4b-00a0c93ec93b",
        };
        assert!(validate_efi_mount(&runner, Path::new("/boot/efi")).is_ok());
    }
}

#[cfg(test)]
mod architecture_tests {
    use super::grub_target_for;

    #[test]
    fn selects_the_native_arm64_efi_target_and_loader() {
        assert_eq!(
            grub_target_for("arm64", true).unwrap(),
            (
                "arm64-efi",
                "grub-efi-arm64",
                "\\EFI\\debian\\grubaa64.efi"
            )
        );
    }

    #[test]
    fn keeps_amd64_bios_support_and_rejects_unsupported_bios_architectures() {
        assert_eq!(
            grub_target_for("amd64", false).unwrap(),
            ("i386-pc", "grub-pc", "")
        );
        assert!(grub_target_for("arm64", false).is_err());
    }
}
