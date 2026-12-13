use crate::process::Runner;
use anyhow::{bail, Context, Result};
use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

const UPSTREAM: &str = "https://github.com/bol-van/zapret2.git";
const COMMIT: &str = "a6618e423b91f93c7215a33a7773850f0d195ef4";
const ROOT: &str = "/opt/riceshower-zapret2";
const CURRENT: &str = "/opt/riceshower-zapret2/current";
const CONFIG: &str = "/etc/zapret2/config";
const DOH_EXCLUDE: &str = "/etc/zapret2/riceshower-doh-exclude.txt";
const IPSET_EXCLUDE: &str = "/etc/zapret2/ipset/zapret-ip-exclude.txt";
const DOH_IPS: [&str; 2] = ["1.0.0.1", "9.9.9.10"];
const UNIT: &str = "/etc/systemd/system/riceshower-zapret2.service";
const MARKER: &str = "# Managed by riceshower-debian: zapret2";

fn release_path() -> String {
    format!("{ROOT}/releases/{COMMIT}")
}

fn unit_content() -> &'static str {
    r#"# Managed by riceshower-debian: zapret2
[Unit]
Description=RiceShower Zapret2 DPI bypass
Wants=network-online.target
After=network-online.target

[Service]
Type=forking
Restart=no
TimeoutSec=45
IgnoreSIGPIPE=no
GuessMainPID=no
RemainAfterExit=no
Environment=ZAPRET_RW=/etc/zapret2
ExecStart=/opt/riceshower-zapret2/current/init.d/sysv/zapret2 start
ExecStop=/opt/riceshower-zapret2/current/init.d/sysv/zapret2 stop

[Install]
WantedBy=multi-user.target
"#
}

fn config_from_upstream(default: &str) -> Result<String> {
    if !default.contains("NFQWS2_ENABLE=0") {
        bail!("upstream zapret2 config format changed; refusing to guess the enable setting");
    }
    Ok(format!(
        r#"{MARKER}
{default}
# RiceShower desktop defaults
FWTYPE=nftables
ZAPRET_NFT_TABLE=zapret2
MODE_FILTER=none
NFQWS2_OPT="$NFQWS2_OPT --ipset-exclude=$ZAPRET_RW/riceshower-doh-exclude.txt"
"#
    ))
}
fn assignment_is_enabled(config: &str, key: &str, value: &str) -> bool {
    let expected = format!("{key}={value}");
    config.lines().any(|line| line.trim() == expected)
}

fn assignment_value<'a>(config: &'a str, key: &str) -> Option<&'a str> {
    config.lines().find_map(|line| {
        let line = line.trim();
        if line.starts_with('#') {
            return None;
        }
        let (name, value) = line.split_once('=')?;
        (name.trim() == key).then(|| value.trim().trim_matches('"'))
    })
}

fn has_supported_network_settings(config: &str) -> bool {
    matches!(
        assignment_value(config, "NFQWS2_ENABLE"),
        Some("0") | Some("1")
    ) && assignment_is_enabled(config, "FWTYPE", "nftables")
}

fn exists(runner: &dyn Runner, path: &str) -> Result<bool> {
    let file = runner.run("test", &["-e", path])?;
    let link = runner.run("test", &["-L", path])?;
    Ok(file.success || link.success)
}

fn snapshot_path(runner: &dyn Runner, path: &str) -> Result<Option<String>> {
    if !exists(runner, path)? {
        return Ok(None);
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let backup = format!("{path}.riceshower-backup-{nanos}-{}", std::process::id());
    let output = runner.run("cp", &["-a", path, &backup])?;
    if !output.success {
        bail!("backing up {path} failed: {}", output.stderr.trim());
    }
    Ok(Some(backup))
}

fn restore_snapshots(runner: &dyn Runner, snapshots: &[(String, Option<String>)]) -> Result<()> {
    for (path, backup) in snapshots.iter().rev() {
        let output = runner.run("rm", &["-f", path])?;
        if !output.success {
            bail!(
                "removing {path} during rollback failed: {}",
                output.stderr.trim()
            );
        }
        if let Some(backup) = backup {
            let output = runner.run("cp", &["-a", backup, path])?;
            if !output.success {
                bail!(
                    "restoring {path} from {backup} failed: {}",
                    output.stderr.trim()
                );
            }
        }
    }
    Ok(())
}

fn write_managed_file(runner: &dyn Runner, path: &str, content: &str) -> Result<()> {
    if let Ok(current) = fs::read_to_string(path) {
        if current == content {
            return Ok(());
        }
        if current.contains(MARKER) {
            bail!("{path} contains user changes; preserving it instead of overwriting");
        }
        bail!("{path} already exists and is not managed by RiceShower; refusing to replace it");
    }
    write_file(runner, path, content)
}

fn write_file(runner: &dyn Runner, path: &str, content: &str) -> Result<()> {
    let parent = Path::new(path)
        .parent()
        .context("managed zapret2 path has no parent")?
        .display()
        .to_string();
    let output = runner.run("mkdir", &["-p", &parent])?;
    if !output.success {
        bail!("creating {parent} failed: {}", output.stderr.trim());
    }
    let temporary = format!("{path}.riceshower-tmp");
    let output = runner.run_with_stdin("tee", &[temporary.as_str()], content)?;
    if !output.success {
        bail!("writing {temporary} failed: {}", output.stderr.trim());
    }
    let output = runner.run("chmod", &["0644", &temporary])?;
    if !output.success {
        bail!(
            "setting permissions on {temporary} failed: {}",
            output.stderr.trim()
        );
    }
    let output = runner.run("mv", &[temporary.as_str(), path])?;
    if !output.success {
        bail!("installing {path} failed: {}", output.stderr.trim());
    }
    Ok(())
}

fn merge_doh_exclusions(content: &str) -> String {
    let mut merged = content.to_string();
    if !merged.is_empty() && !merged.ends_with('\n') {
        merged.push('\n');
    }
    for ip in DOH_IPS {
        if !merged.lines().any(|line| line.trim() == ip) {
            merged.push_str(ip);
            merged.push('\n');
        }
    }
    merged
}

fn write_firewall_exclusions(runner: &dyn Runner) -> Result<()> {
    let current = match fs::read_to_string(IPSET_EXCLUDE) {
        Ok(content) => content,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error).with_context(|| format!("reading {IPSET_EXCLUDE}")),
    };
    let merged = merge_doh_exclusions(&current);
    if merged == current {
        return Ok(());
    }
    write_file(runner, IPSET_EXCLUDE, &merged)
}

fn add_firewall_exclusions(runner: &dyn Runner, table: &str) -> Result<()> {
    let set = runner.run("nft", &["list", "set", "inet", table, "nozapret"])?;
    if !set.success {
        bail!(
            "Zapret2 is enabled but nftables set inet {table} nozapret is missing; DoH would not bypass NFQUEUE"
        );
    }
    let elements = format!("{{ {} }}", DOH_IPS.join(", "));
    let output = runner.run(
        "nft",
        &["add", "element", "inet", table, "nozapret", &elements],
    )?;
    if !output.success {
        bail!(
            "Zapret2 is enabled but the DoH exclusion could not be added to nftables set inet {table} nozapret: {}",
            output.stderr.trim()
        );
    }
    Ok(())
}

fn ensure_source(runner: &dyn Runner) -> Result<String> {
    let release = release_path();
    let release_exists = exists(runner, &release)?;
    if !release_exists {
        let output = runner.run("mkdir", &["-p", &format!("{ROOT}/releases")])?;
        if !output.success {
            bail!(
                "creating zapret2 release directory failed: {}",
                output.stderr.trim()
            );
        }
        let output = runner.run("git", &["init", &release])?;
        if !output.success {
            bail!(
                "initializing zapret2 source failed: {}",
                output.stderr.trim()
            );
        }
        let output = runner.run(
            "git",
            &["-C", &release, "remote", "add", "origin", UPSTREAM],
        )?;
        if !output.success {
            bail!("adding zapret2 upstream failed: {}", output.stderr.trim());
        }
        let output = runner.run(
            "git",
            &["-C", &release, "fetch", "--depth=1", "origin", COMMIT],
        )?;
        if !output.success {
            bail!(
                "fetching pinned zapret2 source failed: {}",
                output.stderr.trim()
            );
        }
        let output = runner.run(
            "git",
            &["-C", &release, "checkout", "--detach", "FETCH_HEAD"],
        )?;
        if !output.success {
            bail!(
                "checking out pinned zapret2 source failed: {}",
                output.stderr.trim()
            );
        }
    } else {
        if !exists(runner, &format!("{release}/.git"))? {
            bail!("{release} exists but is not a Git checkout; preserving it");
        }
        let status = runner.run(
            "git",
            &[
                "-C",
                &release,
                "status",
                "--porcelain",
                "--untracked-files=no",
            ],
        )?;
        if !status.success || !status.stdout.trim().is_empty() {
            bail!("zapret2 source at {release} has local tracked changes; preserving it");
        }
        let head = runner.run("git", &["-C", &release, "rev-parse", "HEAD"])?;
        if !head.success {
            bail!(
                "cannot inspect zapret2 source revision: {}",
                head.stderr.trim()
            );
        }
        if head.stdout.trim() != COMMIT {
            let output = runner.run(
                "git",
                &["-C", &release, "fetch", "--depth=1", "origin", COMMIT],
            )?;
            if !output.success {
                bail!(
                    "fetching pinned zapret2 source failed: {}",
                    output.stderr.trim()
                );
            }
            let output = runner.run(
                "git",
                &["-C", &release, "checkout", "--detach", "FETCH_HEAD"],
            )?;
            if !output.success {
                bail!(
                    "updating pinned zapret2 source failed: {}",
                    output.stderr.trim()
                );
            }
        }
    }

    let binaries = [
        format!("{release}/nfq2/nfqws2"),
        format!("{release}/ip2net/ip2net"),
        format!("{release}/mdig/mdig"),
    ];
    let build_marker = format!("{release}/.riceshower-build-ok");
    let mut binaries_ready = true;
    for binary in &binaries {
        if !runner.run("test", &["-x", binary])?.success {
            binaries_ready = false;
            break;
        }
    }
    let build_complete = exists(runner, &build_marker)?;
    if !binaries_ready || !build_complete {
        println!("zapret2: compiling upstream source for this machine...");
        let output = runner.run("make", &["-C", &release, "systemd"])?;
        if !output.success {
            bail!("building zapret2 failed: {}", output.stderr.trim());
        }
        for binary in &binaries {
            if !runner.run("test", &["-x", binary])?.success {
                bail!("zapret2 build completed but a required binary is missing: {binary}");
            }
        }
        let output = runner.run("touch", &[&build_marker])?;
        if !output.success {
            bail!(
                "recording the successful zapret2 build failed: {}",
                output.stderr.trim()
            );
        }
    }
    Ok(release)
}

fn is_managed_release(runner: &dyn Runner, path: &str) -> bool {
    if !path.starts_with(&format!("{ROOT}/releases/")) {
        return false;
    }
    let head = match runner.run("git", &["-C", path, "rev-parse", "HEAD"]) {
        Ok(output) if output.success => output.stdout.trim().to_string(),
        _ => return false,
    };
    if path != format!("{ROOT}/releases/{head}") {
        return false;
    }
    runner
        .run(
            "git",
            &["-C", path, "status", "--porcelain", "--untracked-files=no"],
        )
        .is_ok_and(|output| output.success && output.stdout.trim().is_empty())
}

fn stop_managed_runtime(runner: &dyn Runner) {
    let Ok(current) = runner.run("readlink", &["-f", CURRENT]) else {
        return;
    };
    let path = current.stdout.trim();
    if current.success && is_managed_release(runner, path) {
        let script = format!("{CURRENT}/init.d/sysv/zapret2");
        let _ = runner.run("env", &["ZAPRET_RW=/etc/zapret2", &script, "stop"]);
    }
}
fn ensure_current_link(runner: &dyn Runner, release: &str) -> Result<()> {
    if exists(runner, CURRENT)? {
        let current = runner.run("readlink", &["-f", CURRENT])?;
        if !current.success || !is_managed_release(runner, current.stdout.trim()) {
            bail!("{CURRENT} is not a clean RiceShower-managed release link; preserving it");
        }
        if current.stdout.trim() == release {
            return Ok(());
        }
    }
    let temporary = format!("{ROOT}/current.riceshower-tmp");
    let output = runner.run("ln", &["-sfn", release, &temporary])?;
    if !output.success {
        bail!(
            "creating zapret2 release link failed: {}",
            output.stderr.trim()
        );
    }
    let output = runner.run("mv", &["-Tf", &temporary, CURRENT])?;
    if !output.success {
        bail!(
            "activating zapret2 release link failed: {}",
            output.stderr.trim()
        );
    }
    Ok(())
}

pub fn is_installed() -> bool {
    fs::read_to_string(UNIT).is_ok_and(|content| content.contains(MARKER))
}

pub fn has_residual_state() -> bool {
    [UNIT, CONFIG, DOH_EXCLUDE, CURRENT]
        .iter()
        .any(|path| fs::symlink_metadata(path).is_ok())
}

pub fn install(runner: &dyn Runner, dry_run: bool) -> Result<()> {
    if dry_run {
        println!("zapret2: would fetch pinned upstream source, build nfqws2 with systemd support and install its systemd service");
        println!("zapret2: traffic interception stays disabled until blockcheck2 is used to select an ISP-specific strategy");
        return Ok(());
    }

    let was_active_before = runner
        .run(
            "systemctl",
            &["is-active", "--quiet", "riceshower-zapret2.service"],
        )
        .is_ok_and(|output| output.success);
    let mut runtime_start_attempted = false;
    let mut snapshots = Vec::new();

    let apply_result = (|| -> Result<()> {
        let release = ensure_source(runner)?;
        let default_config = fs::read_to_string(format!("{release}/config.default"))
            .with_context(|| format!("reading {release}/config.default"))?;
        let generated_config = config_from_upstream(&default_config)?;

        let existing_config = if exists(runner, CONFIG)? {
            Some(fs::read_to_string(CONFIG).with_context(|| format!("reading {CONFIG}"))?)
        } else {
            None
        };
        if let Some(existing) = existing_config.as_deref() {
            if !existing.contains(MARKER) {
                bail!("{CONFIG} already exists and is not managed by RiceShower; preserving it");
            }
            if !has_supported_network_settings(existing) {
                bail!(
                    "{CONFIG} must set NFQWS2_ENABLE to 0 or 1 with FWTYPE=nftables; preserving it"
                );
            }
        }

        let existing_unit = if exists(runner, UNIT)? {
            Some(fs::read_to_string(UNIT).with_context(|| format!("reading {UNIT}"))?)
        } else {
            None
        };
        if existing_unit
            .as_deref()
            .is_some_and(|current| current != unit_content())
        {
            bail!("{UNIT} already exists with custom content; preserving it");
        }

        let existing_exclude = if exists(runner, DOH_EXCLUDE)? {
            Some(
                fs::read_to_string(DOH_EXCLUDE)
                    .with_context(|| format!("reading {DOH_EXCLUDE}"))?,
            )
        } else {
            None
        };
        if let Some(existing) = existing_exclude.as_deref() {
            if !existing.contains("1.0.0.1") || !existing.contains("9.9.9.10") {
                bail!("{DOH_EXCLUDE} must exclude the configured Cloudflare and Quad9 DoH IPs; preserving it");
            }
        }

        if exists(runner, CURRENT)? {
            let current = runner.run("readlink", &["-f", CURRENT])?;
            if !current.success
                || !current
                    .stdout
                    .trim()
                    .starts_with(&format!("{ROOT}/releases/"))
            {
                bail!("{CURRENT} is not a RiceShower-managed release link; preserving it");
            }
        }

        for path in [CONFIG, DOH_EXCLUDE, UNIT, CURRENT, IPSET_EXCLUDE] {
            snapshots.push((path.to_string(), snapshot_path(runner, path)?));
        }

        if existing_config.is_none() {
            write_managed_file(runner, CONFIG, &generated_config)?;
        }
        if existing_exclude.is_none() {
            write_managed_file(runner, DOH_EXCLUDE, "1.0.0.1\n9.9.9.10\n")?;
        }
        if existing_unit.is_none() {
            write_managed_file(runner, UNIT, unit_content())?;
        }
        write_firewall_exclusions(runner)?;

        let active_config =
            fs::read_to_string(CONFIG).with_context(|| format!("reading {CONFIG}"))?;
        let nft_table = assignment_value(&active_config, "ZAPRET_NFT_TABLE").unwrap_or("zapret2");
        if nft_table.is_empty()
            || !nft_table
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || character == '_')
        {
            bail!("invalid ZAPRET_NFT_TABLE value in {CONFIG}; preserving custom configuration");
        }

        ensure_current_link(runner, &release)?;
        let nft = runner.run("nft", &["--version"])?;
        if !nft.success {
            bail!("nftables is unavailable; install the nftables package before enabling zapret2");
        }
        let _ = runner.run("modprobe", &["nfnetlink_queue"]);
        let table_before = runner.run("nft", &["list", "table", "inet", nft_table])?;
        if table_before.success && !was_active_before {
            bail!(
                "nftables table inet {nft_table} already exists outside the managed Zapret2 service; refusing to modify it"
            );
        }
        let output = runner.run("systemctl", &["daemon-reload"])?;
        if !output.success {
            bail!("systemd daemon-reload failed: {}", output.stderr.trim());
        }
        if assignment_is_enabled(&active_config, "NFQWS2_ENABLE", "1") {
            runtime_start_attempted = true;
            if was_active_before {
                let output = runner.run("systemctl", &["enable", "riceshower-zapret2.service"])?;
                if !output.success {
                    bail!("enabling zapret2 failed: {}", output.stderr.trim());
                }
            }
            let output = if was_active_before {
                runner.run("systemctl", &["restart", "riceshower-zapret2.service"])?
            } else {
                runner.run(
                    "systemctl",
                    &["enable", "--now", "riceshower-zapret2.service"],
                )?
            };
            if !output.success {
                bail!("starting zapret2 failed: {}", output.stderr.trim());
            }
            let output = runner.run(
                "systemctl",
                &["is-active", "--quiet", "riceshower-zapret2.service"],
            )?;
            if !output.success {
                bail!("riceshower-zapret2.service is not active after startup");
            }
            let output = runner.run("pgrep", &["-x", "nfqws2"])?;
            if !output.success {
                bail!("Zapret2 is enabled but the nfqws2 worker is not running");
            }
            let output = runner.run("nft", &["list", "table", "inet", nft_table])?;
            if !output.success {
                bail!("Zapret2 is enabled but nftables table inet {nft_table} is missing");
            }
            add_firewall_exclusions(runner, nft_table)?;
        } else {
            if was_active_before {
                let output = runner.run(
                    "systemctl",
                    &["disable", "--now", "riceshower-zapret2.service"],
                )?;
                if !output.success {
                    bail!(
                        "disabling the untuned Zapret2 service failed: {}",
                        output.stderr.trim()
                    );
                }
                stop_managed_runtime(runner);
            }
            println!("zapret2: installed but not enabled; traffic and firewall rules remain untouched until an ISP-specific strategy is selected");
        }
        println!("zapret2: pinned source and configuration installed");
        println!("zapret2: tune ISP-specific strategies with 'sudo systemctl stop riceshower-zapret2.service' then 'sudo env ZAPRET_RW=/etc/zapret2 /opt/riceshower-zapret2/current/blockcheck2.sh'");
        Ok(())
    })();

    if let Err(error) = apply_result {
        if runtime_start_attempted {
            let _ = runner.run(
                "systemctl",
                &["disable", "--now", "riceshower-zapret2.service"],
            );
            stop_managed_runtime(runner);
        }
        let rollback = restore_snapshots(runner, &snapshots);
        let _ = runner.run("systemctl", &["daemon-reload"]);
        return match rollback {
            Ok(()) => {
                if runtime_start_attempted && was_active_before {
                    let _ = runner.run(
                        "systemctl",
                        &["enable", "--now", "riceshower-zapret2.service"],
                    );
                }
                Err(error).context("zapret2 setup failed; managed files were rolled back")
            }
            Err(rollback_error) => Err(error).context(format!(
                "zapret2 setup failed and rollback was incomplete: {rollback_error:#}"
            )),
        };
    }
    Ok(())
}

pub fn uninstall(runner: &dyn Runner) -> Result<bool> {
    if !exists(runner, UNIT)? {
        let config = fs::read_to_string(CONFIG).unwrap_or_default();
        let table = assignment_value(&config, "ZAPRET_NFT_TABLE").unwrap_or("zapret2");
        if runner
            .run("nft", &["list", "table", "inet", table])
            .is_ok_and(|output| output.success)
        {
            bail!(
                "nftables table inet {table} exists but the managed Zapret2 unit is missing; refusing to purge its dependencies"
            );
        }
        if exists(runner, CONFIG)? || exists(runner, DOH_EXCLUDE)? || exists(runner, CURRENT)? {
            println!(
                "zapret2: preserving residual configuration or release files for manual review"
            );
            return Ok(true);
        }
        return Ok(false);
    }
    let unit_current = fs::read_to_string(UNIT)?;
    if unit_current != unit_content() {
        bail!(
            "zapret2 service unit {UNIT} was modified; refusing to stop or purge its dependencies"
        );
    }
    let current_source = if exists(runner, CURRENT)? {
        let current = runner.run("readlink", &["-f", CURRENT])?;
        if current.success && is_managed_release(runner, current.stdout.trim()) {
            Some(current.stdout.trim().to_string())
        } else {
            bail!("zapret2 release link {CURRENT} is unmanaged; refusing to stop or purge its dependencies");
        }
    } else {
        bail!("zapret2 release link {CURRENT} is missing; refusing to purge dependencies before manual recovery");
    };
    let expected_config = current_source
        .as_deref()
        .and_then(|source| fs::read_to_string(format!("{source}/config.default")).ok())
        .and_then(|default| config_from_upstream(&default).ok());
    let config_current = match fs::read_to_string(CONFIG) {
        Ok(content) => Some(content),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error).context("reading managed Zapret2 config"),
    };
    if config_current
        .as_deref()
        .is_some_and(|current| expected_config.as_deref() != Some(current))
    {
        println!("zapret2: preserving customized configuration {CONFIG}");
        return Ok(true);
    }
    let exclude_current = match fs::read_to_string(DOH_EXCLUDE) {
        Ok(content) => Some(content),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error).context("reading managed DoH exclusion list"),
    };
    if exclude_current
        .as_deref()
        .is_some_and(|content| content != "1.0.0.1\n9.9.9.10\n")
    {
        println!("zapret2: preserving customized DoH exclusion list {DOH_EXCLUDE}");
        return Ok(true);
    }

    let was_active = runner
        .run(
            "systemctl",
            &["is-active", "--quiet", "riceshower-zapret2.service"],
        )
        .is_ok_and(|output| output.success);
    let config_text = config_current.as_deref().unwrap_or_default();
    let nft_table = assignment_value(config_text, "ZAPRET_NFT_TABLE").unwrap_or("zapret2");
    let table_exists = runner
        .run("nft", &["list", "table", "inet", nft_table])
        .is_ok_and(|output| output.success);
    if table_exists && !was_active {
        bail!(
            "nftables table inet {nft_table} exists while the managed Zapret2 service is inactive; refusing to remove files or purge dependencies"
        );
    }

    let output = runner.run(
        "systemctl",
        &["disable", "--now", "riceshower-zapret2.service"],
    )?;
    if !output.success {
        bail!("stopping zapret2 failed: {}", output.stderr.trim());
    }
    if was_active {
        stop_managed_runtime(runner);
    }
    if runner
        .run("nft", &["list", "table", "inet", nft_table])
        .is_ok_and(|output| output.success)
    {
        bail!(
            "nftables table inet {nft_table} remains after stopping Zapret2; preserving service files and refusing to purge dependencies"
        );
    }

    let output = runner.run("rm", &["-f", UNIT])?;
    if !output.success {
        bail!("removing {UNIT} failed: {}", output.stderr.trim());
    }

    if config_current.is_some() {
        let output = runner.run("rm", &["-f", CONFIG])?;
        if !output.success {
            bail!(
                "removing default Zapret2 config failed: {}",
                output.stderr.trim()
            );
        }
    }
    if exclude_current.is_some() {
        let output = runner.run("rm", &["-f", DOH_EXCLUDE])?;
        if !output.success {
            bail!(
                "removing default DoH exclusion list failed: {}",
                output.stderr.trim()
            );
        }
    }

    let output = runner.run("rm", &["-f", CURRENT])?;
    if !output.success {
        bail!(
            "removing managed zapret2 release link failed: {}",
            output.stderr.trim()
        );
    }
    let output = runner.run("systemctl", &["daemon-reload"])?;
    if !output.success {
        bail!("systemd daemon-reload failed: {}", output.stderr.trim());
    }
    println!("zapret2: pinned source release retained under {ROOT}/releases for rollback");
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_nfqws_disabled_until_an_isp_specific_strategy_is_selected() {
        let upstream = "NFQWS2_ENABLE=0\nMODE_FILTER=none\nNFQWS2_PORTS_TCP=80,443\n";
        let config = config_from_upstream(upstream).unwrap();
        assert!(config.contains("NFQWS2_ENABLE=0"));
        assert!(!config.contains("NFQWS2_ENABLE=1"));
        assert!(config.contains("FWTYPE=nftables"));
        assert!(config.contains("riceshower-doh-exclude.txt"));
        assert!(config.contains("MODE_FILTER=none"));
        assert_eq!(
            assignment_value(&config, "ZAPRET_NFT_TABLE"),
            Some("zapret2")
        );
        assert!(config.contains("NFQWS2_PORTS_TCP=80,443"));
    }

    #[test]
    fn detects_explicit_config_assignments() {
        assert!(assignment_is_enabled(
            "NFQWS2_ENABLE=1\nFWTYPE=nftables\n",
            "NFQWS2_ENABLE",
            "1"
        ));
        assert!(!assignment_is_enabled(
            "#NFQWS2_ENABLE=1\n",
            "NFQWS2_ENABLE",
            "1"
        ));
    }

    #[test]
    fn merges_doh_ips_into_existing_firewall_exclusions_once() {
        assert_eq!(
            merge_doh_exclusions(""),
            "1.0.0.1\n9.9.9.10\n",
            "missing exclusion file must get both DoH IPs"
        );
        assert_eq!(
            merge_doh_exclusions("203.0.113.7"),
            "203.0.113.7\n1.0.0.1\n9.9.9.10\n",
            "existing user exclusions must be preserved and terminated"
        );
        assert_eq!(
            merge_doh_exclusions("1.0.0.1\n9.9.9.10\n"),
            "1.0.0.1\n9.9.9.10\n",
            "an already excluded DoH IP pair must not be duplicated"
        );
    }

    #[test]
    fn accepts_both_disabled_and_enabled_managed_zapret_configs() {
        for enabled in ["0", "1"] {
            let config = format!("{MARKER}\nNFQWS2_ENABLE={enabled}\nFWTYPE=nftables\n");
            assert!(
                has_supported_network_settings(&config),
                "NFQWS2_ENABLE={enabled} must be accepted so installs can repair or tune an existing setup"
            );
        }
        assert!(!has_supported_network_settings(
            "NFQWS2_ENABLE=1\nFWTYPE=iptables\n"
        ));
        assert!(!has_supported_network_settings(
            "NFQWS2_ENABLE=maybe\nFWTYPE=nftables\n"
        ));
    }
}
