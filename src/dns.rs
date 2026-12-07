use crate::process::Runner;
use anyhow::{bail, Context, Result};
use sha2::{Digest, Sha256};
use std::fs;
use std::net::{IpAddr, Ipv6Addr};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const DROP_IN: &str = "/etc/systemd/resolved.conf.d/90-riceshower-debian.conf";
pub const PROXY_CONFIG: &str = "/etc/dnscrypt-proxy/dnscrypt-proxy.toml";
const DNS_STATE: &str = "/etc/riceshower-debian/dns-state";
const DNSMASQ_CONFIG: &str = "/etc/riceshower-debian/dnsmasq.conf";
const CLOUDFLARE_CONFIG: &str = "/etc/dnscrypt-proxy/riceshower-cloudflare.toml";
const QUAD9_CONFIG: &str = "/etc/dnscrypt-proxy/riceshower-quad9.toml";
const CLOUDFLARE_UNIT: &str = "/etc/systemd/system/riceshower-dnscrypt-cloudflare.service";
const QUAD9_UNIT: &str = "/etc/systemd/system/riceshower-dnscrypt-quad9.service";
const DNSMASQ_UNIT: &str = "/etc/systemd/system/riceshower-dnsmasq.service";
const DNS_MONITOR_SCRIPT_PATH: &str = "/usr/libexec/riceshower-dns-monitor";
const DNS_MONITOR_UNIT: &str = "/etc/systemd/system/riceshower-dns-monitor.service";
const DNS_MONITOR_TIMER: &str = "/etc/systemd/system/riceshower-dns-monitor.timer";
const DNS_RUNTIME_UPSTREAMS: &str = "/run/riceshower-dnsmasq-upstreams.conf";
const DNS_RUNTIME_STATE: &str = "/run/riceshower-dns-monitor.state";
const DNS_RUNTIME_LOCK: &str = "/run/riceshower-dns-monitor.lock";
const RESOLVED_DROP_IN: &str =
    "/etc/systemd/system/systemd-resolved.service.d/90-riceshower-dns.conf";
const CLOUDFLARE_MARKER: &str = "# Managed by riceshower-debian: Cloudflare DoH";
const DNS_MONITOR_SCRIPT: &str = include_str!("../scripts/riceshower-dns-monitor");

pub fn nameservers() -> Vec<String> {
    let content = fs::read_to_string("/run/systemd/resolve/resolv.conf")
        .or_else(|_| fs::read_to_string("/etc/resolv.conf"))
        .unwrap_or_default();
    parse_nameservers(&content)
}

fn parse_nameservers(content: &str) -> Vec<String> {
    content
        .lines()
        .filter_map(|line| {
            line.trim()
                .strip_prefix("nameserver ")
                .map(str::trim)
                .filter(|value| !value.is_empty() && *value != "127.0.0.53")
                .map(str::to_string)
        })
        .collect()
}

pub fn apply(runner: &dyn Runner, dry_run: bool) -> Result<()> {
    if is_installed() {
        println!("dns: encrypted DNS is managed; preserving its resolver configuration");
        return Ok(());
    }
    let servers = nameservers();
    if servers.is_empty() {
        println!("dns: no nameservers found; skipped");
        return Ok(());
    }
    let body = format!(
        "# Managed by riceshower-debian\n[Resolve]\nDNS={}\n",
        servers.join(" ")
    );
    let current = match fs::read_to_string(DROP_IN) {
        Ok(content) => Some(content),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error).with_context(|| format!("reading {DROP_IN}")),
    };
    if !should_manage_default_dns_dropin(current.as_deref()) {
        println!(
            "dns: preserving unmanaged resolver drop-in {DROP_IN}; system resolver remains unchanged"
        );
        return Ok(());
    }

    if dry_run {
        println!("dns: would write {DROP_IN} with {}", servers.join(", "));
        return Ok(());
    }
    write_managed_file(runner, DROP_IN, &body, "# Managed by riceshower-debian")?;
    println!("dns: {DROP_IN} -> {}", servers.join(", "));
    Ok(())
}

fn cloudflare_instance_config() -> &'static str {
    r#"# Managed by riceshower-debian: Cloudflare DoH
server_names = ['cloudflare']
listen_addresses = ['127.0.2.2:5353']
max_clients = 128
ipv4_servers = true
ipv6_servers = false
dnscrypt_servers = false
doh_servers = true
odoh_servers = false
require_dnssec = false
require_nolog = true
require_nofilter = true
disabled_server_names = []
ignore_system_dns = true
netprobe_timeout = 10
netprobe_address = '1.0.0.1:443'
timeout = 3000
keepalive = 30
cache = true

[static]
  [static.'cloudflare']
  stamp = 'sdns://AgcAAAAAAAAABzEuMC4wLjEAEmRucy5jbG91ZGZsYXJlLmNvbQovZG5zLXF1ZXJ5'
"#
}

fn quad9_instance_config() -> &'static str {
    r#"# Managed by riceshower-debian: Cloudflare DoH
server_names = ['quad9-doh-ip4-port443-nofilter-pri']
listen_addresses = ['127.0.2.3:5353']
max_clients = 128
ipv4_servers = true
ipv6_servers = false
dnscrypt_servers = false
doh_servers = true
odoh_servers = false
require_dnssec = false
require_nolog = true
require_nofilter = true
disabled_server_names = []
ignore_system_dns = true
netprobe_timeout = 10
netprobe_address = '9.9.9.10:443'
timeout = 3000
keepalive = 30
cache = true

[static]
  [static.'quad9-doh-ip4-port443-nofilter-pri']
  stamp = 'sdns://AgYAAAAAAAAACDkuOS45LjEwILAZIHRLu3bJqwU-AeB7fgUORz0g95976kNfr-Q8nSQvE2RuczEwLnF1YWQ5Lm5ldDo0NDMKL2Rucy1xdWVyeQ'
"#
}

fn dnsmasq_config() -> &'static str {
    r#"# Managed by riceshower-debian: Cloudflare DoH
port=53
listen-address=127.0.2.10
bind-interfaces
no-resolv
no-poll
conf-file=/run/riceshower-dnsmasq-upstreams.conf
strict-order
cache-size=1000
proxy-dnssec
dns-forward-max=150
fast-dns-retry=500,5000
dns-loop-detect
"#
}

fn cloudflare_unit() -> &'static str {
    r#"# Managed by riceshower-debian: Cloudflare DoH
[Unit]
Description=RiceShower Cloudflare DNS-over-HTTPS upstream
Wants=network-online.target
After=network-online.target

[Service]
Type=simple
User=_dnscrypt-proxy
ExecStart=/usr/sbin/dnscrypt-proxy -config /etc/dnscrypt-proxy/riceshower-cloudflare.toml
Restart=on-failure
RestartSec=5
NoNewPrivileges=true
ProtectSystem=strict
ProtectHome=true
PrivateTmp=true
ProtectKernelTunables=true
ProtectKernelModules=true
ProtectControlGroups=true
RestrictAddressFamilies=AF_UNIX AF_INET AF_INET6

[Install]
WantedBy=multi-user.target
"#
}

fn quad9_unit() -> &'static str {
    r#"# Managed by riceshower-debian: Cloudflare DoH
[Unit]
Description=RiceShower Quad9 DNS-over-HTTPS fallback
Wants=network-online.target
After=network-online.target

[Service]
Type=simple
User=_dnscrypt-proxy
ExecStart=/usr/sbin/dnscrypt-proxy -config /etc/dnscrypt-proxy/riceshower-quad9.toml
Restart=on-failure
RestartSec=5
NoNewPrivileges=true
ProtectSystem=strict
ProtectHome=true
PrivateTmp=true
ProtectKernelTunables=true
ProtectKernelModules=true
ProtectControlGroups=true
RestrictAddressFamilies=AF_UNIX AF_INET AF_INET6

[Install]
WantedBy=multi-user.target
"#
}

fn dnsmasq_unit() -> &'static str {
    r#"# Managed by riceshower-debian: Cloudflare DoH
[Unit]
Description=RiceShower DNS failover proxy
Wants=network-online.target riceshower-dnscrypt-cloudflare.service riceshower-dnscrypt-quad9.service
After=network-online.target riceshower-dnscrypt-cloudflare.service riceshower-dnscrypt-quad9.service

[Service]
Type=simple
ExecStartPre=/usr/libexec/riceshower-dns-monitor --initialize
ExecStart=/usr/sbin/dnsmasq --keep-in-foreground --conf-file=/etc/riceshower-debian/dnsmasq.conf --pid-file=/run/riceshower-dnsmasq.pid
Restart=on-failure
RestartSec=3
NoNewPrivileges=true
ProtectHome=true
PrivateTmp=true
ProtectKernelTunables=true
ProtectKernelModules=true
ProtectControlGroups=true

[Install]
WantedBy=multi-user.target
"#
}

fn dns_monitor_unit() -> &'static str {
    r#"# Managed by riceshower-debian: Cloudflare DoH
[Unit]
Description=RiceShower active DoH upstream health check
Wants=network-online.target
After=network-online.target

[Service]
Type=oneshot
ExecStart=/usr/libexec/riceshower-dns-monitor
NoNewPrivileges=true
ProtectSystem=strict
ProtectHome=true
PrivateTmp=true
ReadWritePaths=/run
ProtectKernelTunables=true
ProtectKernelModules=true
ProtectControlGroups=true
RestrictAddressFamilies=AF_UNIX AF_INET AF_INET6
"#
}

fn dns_monitor_timer() -> &'static str {
    r#"# Managed by riceshower-debian: Cloudflare DoH
[Unit]
Description=Run RiceShower DoH upstream health checks periodically

[Timer]
OnBootSec=15s
OnUnitActiveSec=30s
AccuracySec=5s
Unit=riceshower-dns-monitor.service

[Install]
WantedBy=timers.target
"#
}

fn resolved_config() -> &'static str {
    r#"# Managed by riceshower-debian: Cloudflare DoH
[Resolve]
DNS=127.0.2.10
Domains=~.
FallbackDNS=
DNSSEC=allow-downgrade
DNSOverTLS=no
DNSStubListener=yes
"#
}

fn resolved_service_drop_in() -> &'static str {
    r#"# Managed by riceshower-debian: Cloudflare DoH
[Unit]
Wants=riceshower-dnsmasq.service
After=riceshower-dnsmasq.service
"#
}

fn is_managed_custom_file(current: &str, marker: &str, expected: &str) -> bool {
    current.contains(marker) && current != expected
}

fn backup_name(path: &str) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("{path}.riceshower-backup-{nanos}-{}", std::process::id())
}

fn temporary_name(path: &str) -> String {
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let sequence = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
    format!(
        "{path}.riceshower-tmp-{nanos}-{}-{sequence}",
        std::process::id()
    )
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
    let backup = backup_name(path);
    let output = runner.run("cp", &["-a", path, &backup])?;
    if !output.success {
        bail!("snapshotting {path} failed: {}", output.stderr.trim());
    }
    Ok(Some(backup))
}

fn restore_snapshots(runner: &dyn Runner, snapshots: &[(String, Option<String>)]) -> Result<()> {
    for (path, backup) in snapshots.iter().rev() {
        let output = runner.run("rm", &["-f", "--", path])?;
        if !output.success {
            bail!(
                "removing failed DNS target {path} during rollback: {}",
                output.stderr.trim()
            );
        }
        if let Some(backup) = backup {
            let output = runner.run("cp", &["-a", "--", backup, path])?;
            if !output.success {
                bail!(
                    "restoring {path} from {backup} failed: {}",
                    output.stderr.trim()
                );
            }
            let output = runner.run("rm", &["-f", "--", backup])?;
            if !output.success {
                bail!(
                    "removing rollback snapshot {backup} after restoring {path} failed: {}",
                    output.stderr.trim()
                );
            }
        }
    }
    Ok(())
}

fn ensure_regular_managed_target(path: &str) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_file() => Ok(()),
        Ok(_) => bail!("refusing to replace non-regular DNS target {path}"),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).with_context(|| format!("inspecting DNS target {path}")),
    }
}

fn backup_unmanaged(runner: &dyn Runner, path: &str, marker: &str) -> Result<Option<PathBuf>> {
    if !exists(runner, path)? {
        return Ok(None);
    }
    if fs::read_to_string(path).is_ok_and(|content| {
        content.contains(marker) || (path == DROP_IN && is_legacy_default_resolved_config(&content))
    }) {
        return Ok(None);
    }
    let backup = backup_name(path);
    let output = runner.run("cp", &["-a", path, &backup])?;
    if !output.success {
        bail!("backing up {path} failed: {}", output.stderr.trim());
    }
    println!("dns: backed up existing {path} to {backup}");
    Ok(Some(PathBuf::from(backup)))
}

fn write_managed_file(runner: &dyn Runner, path: &str, content: &str, marker: &str) -> Result<()> {
    ensure_regular_managed_target(path)?;
    if let Ok(current) = fs::read_to_string(path) {
        if current == content {
            return Ok(());
        }
        if current.contains(marker)
            && !(path == DROP_IN
                && (current == legacy_resolved_config()
                    || is_legacy_default_resolved_config(&current)))
        {
            bail!("{path} was modified after RiceShower managed it; preserving the custom file");
        }
    }
    backup_unmanaged(runner, path, marker)?;
    let parent = Path::new(path)
        .parent()
        .context("managed DNS path has no parent")?
        .display()
        .to_string();
    let output = runner.run("mkdir", &["-p", &parent])?;
    if !output.success {
        bail!("creating {parent} failed: {}", output.stderr.trim());
    }
    let temporary = temporary_name(path);
    let install_result = (|| -> Result<()> {
        let output = runner.run_with_stdin("tee", &["--", temporary.as_str()], content)?;
        if !output.success {
            bail!("writing {temporary} failed: {}", output.stderr.trim());
        }
        let output = runner.run("chmod", &["0644", "--", temporary.as_str()])?;
        if !output.success {
            bail!(
                "setting permissions on {temporary} failed: {}",
                output.stderr.trim()
            );
        }
        let output = runner.run("mv", &["-fT", "--", temporary.as_str(), path])?;
        if !output.success {
            bail!("installing {path} failed: {}", output.stderr.trim());
        }
        Ok(())
    })();

    if let Err(error) = install_result {
        let cleanup = runner.run("rm", &["-f", "--", temporary.as_str()]);
        match cleanup {
            Ok(output) if output.success => return Err(error),
            Ok(output) => {
                return Err(error).context(format!(
                    "also failed to remove temporary DNS file {temporary}: {}",
                    output.stderr.trim()
                ));
            }
            Err(cleanup_error) => {
                return Err(error).context(format!(
                    "also failed to remove temporary DNS file {temporary}: {cleanup_error:#}"
                ));
            }
        }
    }
    Ok(())
}

fn dns_state_value<'a>(content: &'a str, key: &str) -> Option<&'a str> {
    content
        .lines()
        .find_map(|line| line.strip_prefix(&format!("{key}=")))
}

fn is_valid_resolv_backup(path: &str) -> bool {
    let Some(name) = Path::new(path).file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    Path::new(path).parent() == Some(Path::new("/etc"))
        && name
            .strip_prefix("resolv.conf.riceshower-backup-")
            .is_some_and(|suffix| {
                !suffix.is_empty()
                    && suffix
                        .chars()
                        .all(|character| character.is_ascii_digit() || character == '-')
            })
}

fn existing_resolv_backup() -> Option<String> {
    let content = fs::read_to_string(DNS_STATE).ok()?;
    dns_state_value(&content, "resolv_backup")
        .filter(|value| is_valid_resolv_backup(value))
        .map(str::to_string)
}

fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub fn is_installed() -> bool {
    [
        DROP_IN,
        RESOLVED_DROP_IN,
        DNSMASQ_CONFIG,
        DNSMASQ_UNIT,
        DNS_MONITOR_SCRIPT_PATH,
        DNS_MONITOR_UNIT,
        DNS_MONITOR_TIMER,
        CLOUDFLARE_CONFIG,
        CLOUDFLARE_UNIT,
        QUAD9_CONFIG,
        QUAD9_UNIT,
        PROXY_CONFIG,
    ]
    .iter()
    .any(|path| fs::read_to_string(path).is_ok_and(|content| content.contains(CLOUDFLARE_MARKER)))
}

fn resolved_link_lines(output: &str) -> Vec<&str> {
    output
        .lines()
        .map(str::trim)
        .filter(|line| {
            line.starts_with("Link ")
                && line
                    .split_once(':')
                    .is_some_and(|(_, value)| !value.trim().is_empty())
        })
        .collect()
}

fn report_resolved_link_routing(runner: &dyn Runner) -> Result<()> {
    let mut has_link_dns = false;
    for (subcommand, label) in [
        ("dns", "per-link DNS servers"),
        ("domain", "per-link routing domains"),
    ] {
        let output = runner.run("resolvectl", &[subcommand])?;
        if !output.success {
            println!("  {label}: unavailable");
            continue;
        }
        let lines = resolved_link_lines(&output.stdout);
        for line in &lines {
            println!("  {label}: {line}");
        }
        if subcommand == "dns" && !lines.is_empty() {
            has_link_dns = true;
        }
    }
    if has_link_dns {
        println!(
            "  warning: per-link DNS servers are configured; more-specific split-DNS routing domains may send matching queries outside the RiceShower DoH path"
        );
    }
    Ok(())
}

pub fn report(runner: &dyn Runner) -> Result<()> {
    for (unit, label) in [
        ("riceshower-dnscrypt-cloudflare.service", "Cloudflare DoH"),
        ("riceshower-dnscrypt-quad9.service", "Quad9 DoH"),
        ("riceshower-dnsmasq.service", "local DNS proxy"),
        ("riceshower-dns-monitor.timer", "DNS health monitor timer"),
    ] {
        let output = runner.run("systemctl", &["is-active", "--quiet", unit])?;
        println!(
            "  {label}: {}",
            if output.success { "active" } else { "inactive" }
        );
    }
    let selected = fs::read_to_string("/run/riceshower-dns-monitor.state")
        .ok()
        .and_then(|content| dns_state_value(&content, "upstream").map(str::to_string))
        .unwrap_or_else(|| "unknown".to_string());
    println!("  selected DoH upstream: {selected}");
    report_resolved_link_routing(runner)?;
    Ok(())
}

pub fn default_proxy_config_existed(runner: &dyn Runner) -> bool {
    exists(runner, PROXY_CONFIG).unwrap_or(false)
}

pub fn default_dnscrypt_was_configured(runner: &dyn Runner) -> bool {
    [
        "dnscrypt-proxy.service",
        "dnscrypt-proxy.socket",
        "dnscrypt-proxy-resolvconf.service",
        "dnscrypt-proxy-resolvconf.socket",
        "dnscrypt-proxy-eth.socket",
    ]
    .iter()
    .any(|unit| {
        runner
            .run("systemctl", &["is-enabled", "--quiet", unit])
            .is_ok_and(|output| output.success)
            || runner
                .run("systemctl", &["is-active", "--quiet", unit])
                .is_ok_and(|output| output.success)
    })
}

fn disable_package_default_dnscrypt(runner: &dyn Runner) -> Result<()> {
    for unit in [
        "dnscrypt-proxy.service",
        "dnscrypt-proxy.socket",
        "dnscrypt-proxy-resolvconf.service",
        "dnscrypt-proxy-resolvconf.socket",
        "dnscrypt-proxy-eth.socket",
    ] {
        let active = runner.run("systemctl", &["is-active", "--quiet", unit])?;
        if active.success {
            let output = runner.run("systemctl", &["stop", unit])?;
            if !output.success {
                bail!(
                    "stopping package-default {unit} failed: {}",
                    output.stderr.trim()
                );
            }
        }
        let enabled = runner.run("systemctl", &["is-enabled", "--quiet", unit])?;
        if enabled.success {
            let output = runner.run("systemctl", &["disable", unit])?;
            if !output.success {
                bail!(
                    "disabling package-default {unit} failed: {}",
                    output.stderr.trim()
                );
            }
        }
        let still_active = runner.run("systemctl", &["is-active", "--quiet", unit])?;
        if still_active.success {
            bail!("package-default {unit} remained active after disabling");
        }
    }
    Ok(())
}

pub fn has_residual_state() -> bool {
    [
        DNS_STATE,
        DROP_IN,
        RESOLVED_DROP_IN,
        DNSMASQ_CONFIG,
        DNSMASQ_UNIT,
        DNS_MONITOR_SCRIPT_PATH,
        DNS_MONITOR_UNIT,
        DNS_MONITOR_TIMER,
        CLOUDFLARE_CONFIG,
        CLOUDFLARE_UNIT,
        QUAD9_CONFIG,
        QUAD9_UNIT,
    ]
    .iter()
    .any(|path| fs::symlink_metadata(path).is_ok())
}

pub fn backup_resolv_conf(runner: &dyn Runner) -> Result<Option<String>> {
    let path = "/etc/resolv.conf";
    let target = "/run/systemd/resolve/stub-resolv.conf";
    let current_link = runner
        .run("readlink", &["-f", path])
        .ok()
        .filter(|output| output.success)
        .map(|output| output.stdout.trim().to_string())
        .unwrap_or_default();
    if fs::read_to_string(DNS_STATE).is_ok() && current_link != target {
        bail!(
            "/etc/resolv.conf changed after RiceShower DNS installation; refusing to overwrite it"
        );
    }
    if current_link == target {
        return Ok(None);
    }
    snapshot_path(runner, path)
}

pub fn configure_cloudflare(
    runner: &dyn Runner,
    dry_run: bool,
    preinstall_resolv_backup: Option<&str>,
    preserve_default_dnscrypt: bool,
    default_proxy_config_preexisting: bool,
) -> Result<()> {
    if dry_run {
        println!(
            "dns: would install two independent DNSCrypt DoH upstreams (Cloudflare and Quad9)"
        );
        println!("dns: would put dnsmasq in front with same-query retries and failover");
        println!("dns: would point systemd-resolved to 127.0.2.10 (no plaintext DNS fallback)");
        return Ok(());
    }

    let existing_state = match fs::read_to_string(DNS_STATE) {
        Ok(content) => Some(content),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error).with_context(|| format!("reading {DNS_STATE}")),
    };
    if let Some(current) = existing_state.as_deref() {
        if !current.starts_with(CLOUDFLARE_MARKER) {
            bail!("{DNS_STATE} exists but is not managed by RiceShower; refusing to replace it");
        }
    }
    let resolv_path = "/etc/resolv.conf";
    let stub_target = "/run/systemd/resolve/stub-resolv.conf";
    let current_resolv = runner
        .run("readlink", &["-f", resolv_path])
        .ok()
        .filter(|output| output.success)
        .map(|output| output.stdout.trim().to_string())
        .unwrap_or_default();
    if existing_state.is_some() && current_resolv != stub_target {
        bail!("/etc/resolv.conf changed after RiceShower DNS installation; preserving the user's resolver configuration");
    }
    let persistent_resolv_backup = if existing_state.is_some() {
        existing_resolv_backup()
    } else {
        preinstall_resolv_backup.map(str::to_string)
    };
    let mut resolved_dropin_backup = existing_state
        .as_deref()
        .and_then(|content| dns_state_value(content, "resolved_dropin_backup"))
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    if resolved_dropin_backup
        .as_deref()
        .is_some_and(|path| !is_valid_resolved_dropin_backup(path))
    {
        bail!("DNS state contains an unrecognized resolver drop-in backup path");
    }
    let files = [
        (CLOUDFLARE_CONFIG, cloudflare_instance_config()),
        (QUAD9_CONFIG, quad9_instance_config()),
        (DNSMASQ_CONFIG, dnsmasq_config()),
        (CLOUDFLARE_UNIT, cloudflare_unit()),
        (QUAD9_UNIT, quad9_unit()),
        (DNSMASQ_UNIT, dnsmasq_unit()),
        (DNS_MONITOR_SCRIPT_PATH, DNS_MONITOR_SCRIPT),
        (DNS_MONITOR_UNIT, dns_monitor_unit()),
        (DNS_MONITOR_TIMER, dns_monitor_timer()),
        (DROP_IN, resolved_config()),
        (RESOLVED_DROP_IN, resolved_service_drop_in()),
    ];
    let mut snapshots = Vec::new();
    if let Some(backup) = preinstall_resolv_backup {
        snapshots.push((resolv_path.to_string(), Some(backup.to_string())));
    } else if current_resolv != stub_target {
        snapshots.push((resolv_path.to_string(), snapshot_path(runner, resolv_path)?));
    }
    for (path, expected) in files {
        ensure_regular_managed_target(path)?;
        match fs::read_to_string(path) {
            Ok(current) if current == expected => {}
            Ok(current) if path == DROP_IN && is_legacy_default_resolved_config(&current) => {
                if existing_state.is_some() {
                    bail!(
                        "{path} contains a legacy resolver drop-in but existing DNS state does not establish ownership of its backup; preserving it"
                    );
                }
                let backup = snapshot_path(runner, path)?
                    .context("legacy RiceShower resolver drop-in disappeared during migration")?;
                resolved_dropin_backup = Some(backup.clone());
                snapshots.push((path.to_string(), Some(backup)));
            }
            Ok(current) if path == DROP_IN && current == legacy_resolved_config() => {
                snapshots.push((path.to_string(), snapshot_path(runner, path)?));
            }
            Ok(current) if is_managed_custom_file(&current, CLOUDFLARE_MARKER, expected) => {
                bail!("{path} contains user edits; preserving it instead of overwriting");
            }
            Ok(_) => {
                bail!("{path} already exists with unmanaged content; refusing to overwrite it")
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                snapshots.push((path.to_string(), None));
            }
            Err(error) => return Err(error).with_context(|| format!("reading {path}")),
        }
    }
    if existing_state.is_none() {
        snapshots.push((DNS_STATE.to_string(), snapshot_path(runner, DNS_STATE)?));
    }

    let apply_result = (|| -> Result<()> {
        for (path, content) in files {
            write_managed_file(runner, path, content, CLOUDFLARE_MARKER)?;
        }
        let output = runner.run("chmod", &["0755", DNS_MONITOR_SCRIPT_PATH])?;
        if !output.success {
            bail!(
                "setting executable permissions on {DNS_MONITOR_SCRIPT_PATH} failed: {}",
                output.stderr.trim()
            );
        }

        for path in [CLOUDFLARE_CONFIG, QUAD9_CONFIG] {
            let output = runner.run("dnscrypt-proxy", &["-check", "-config", path])?;
            if !output.success {
                bail!("dnscrypt-proxy rejected {path}: {}", output.stderr.trim());
            }
        }
        let output = runner.run_with_stdin(
            "tee",
            &["/run/riceshower-dnsmasq-upstreams.conf"],
            "# Runtime upstream selection is managed by riceshower-dns-monitor\n",
        )?;
        if !output.success {
            bail!(
                "creating the initial runtime DNS upstream file failed: {}",
                output.stderr.trim()
            );
        }
        let output = runner.run("chmod", &["0644", "/run/riceshower-dnsmasq-upstreams.conf"])?;
        if !output.success {
            bail!(
                "setting runtime DNS upstream permissions failed: {}",
                output.stderr.trim()
            );
        }
        let output = runner.run("dnsmasq", &["--test", "--conf-file", DNSMASQ_CONFIG])?;
        if !output.success {
            bail!("dnsmasq rejected its config: {}", output.stderr.trim());
        }

        if existing_state.is_none() {
            let default_proxy_hash = if exists(runner, PROXY_CONFIG)? {
                sha256_hex(
                    &fs::read(PROXY_CONFIG).with_context(|| format!("reading {PROXY_CONFIG}"))?,
                )
            } else {
                String::new()
            };
            let state_content = format!(
                "{CLOUDFLARE_MARKER}\nresolv_backup={}\nresolved_dropin_backup={}\ndefault_proxy_config_sha256={}\ndefault_proxy_config_preexisting={}\ndefault_dnscrypt_preexisting={}\n",
                persistent_resolv_backup.as_deref().unwrap_or(""),
                resolved_dropin_backup.as_deref().unwrap_or(""),
                default_proxy_hash,
                default_proxy_config_preexisting,
                preserve_default_dnscrypt
            );
            write_managed_file(runner, DNS_STATE, &state_content, CLOUDFLARE_MARKER)?;
        }

        let output = runner.run("systemctl", &["daemon-reload"])?;
        if !output.success {
            bail!("systemd daemon-reload failed: {}", output.stderr.trim());
        }
        if !preserve_default_dnscrypt {
            disable_package_default_dnscrypt(runner)?;
        }
        for unit in [
            "riceshower-dnscrypt-cloudflare.service",
            "riceshower-dnscrypt-quad9.service",
        ] {
            let active = runner.run("systemctl", &["is-active", "--quiet", unit])?;
            if active.success {
                let enabled = runner.run("systemctl", &["enable", unit])?;
                if !enabled.success {
                    bail!("enabling {unit} failed: {}", enabled.stderr.trim());
                }
                let output = runner.run("systemctl", &["restart", unit])?;
                if !output.success {
                    bail!("restarting {unit} failed: {}", output.stderr.trim());
                }
            } else {
                let output = runner.run("systemctl", &["enable", "--now", unit])?;
                if !output.success {
                    eprintln!("warning: {unit} could not start: {}", output.stderr.trim());
                }
            }
        }
        let cloudflare_active = runner.run(
            "systemctl",
            &[
                "is-active",
                "--quiet",
                "riceshower-dnscrypt-cloudflare.service",
            ],
        )?;
        let quad9_active = runner.run(
            "systemctl",
            &["is-active", "--quiet", "riceshower-dnscrypt-quad9.service"],
        )?;
        if !cloudflare_active.success && !quad9_active.success {
            bail!("both encrypted DNS upstreams are unavailable");
        }

        let dnsmasq_active = runner.run(
            "systemctl",
            &["is-active", "--quiet", "riceshower-dnsmasq.service"],
        )?;
        let output = if dnsmasq_active.success {
            let enabled = runner.run("systemctl", &["enable", "riceshower-dnsmasq.service"])?;
            if !enabled.success {
                bail!(
                    "enabling RiceShower DNS failover proxy failed: {}",
                    enabled.stderr.trim()
                );
            }
            runner.run("systemctl", &["restart", "riceshower-dnsmasq.service"])?
        } else {
            runner.run(
                "systemctl",
                &["enable", "--now", "riceshower-dnsmasq.service"],
            )?
        };
        if !output.success {
            bail!(
                "starting RiceShower DNS failover proxy failed: {}",
                output.stderr.trim()
            );
        }
        let output = runner.run(
            "systemctl",
            &["enable", "--now", "riceshower-dns-monitor.timer"],
        )?;
        if !output.success {
            bail!(
                "enabling DNS health monitor timer failed: {}",
                output.stderr.trim()
            );
        }
        let output = runner.run("systemctl", &["start", "riceshower-dns-monitor.service"])?;
        if !output.success {
            bail!(
                "running DNS health monitor failed: {}",
                output.stderr.trim()
            );
        }
        let output = runner.run(
            "systemctl",
            &["enable", "--now", "systemd-resolved.service"],
        )?;
        if !output.success {
            bail!("enabling systemd-resolved failed: {}", output.stderr.trim());
        }
        let output = runner.run("systemctl", &["restart", "systemd-resolved.service"])?;
        if !output.success {
            bail!(
                "restarting systemd-resolved failed: {}",
                output.stderr.trim()
            );
        }
        let current_resolv = runner
            .run("readlink", &["-f", resolv_path])
            .ok()
            .filter(|output| output.success)
            .map(|output| output.stdout.trim().to_string())
            .unwrap_or_default();
        if current_resolv != stub_target {
            if !exists(runner, stub_target)? {
                bail!("systemd-resolved did not create its stub resolver file at {stub_target}");
            }
            if let Some(backup) = preinstall_resolv_backup {
                let unchanged = runner.run("cmp", &["-s", backup, resolv_path])?;
                if !unchanged.success {
                    bail!("/etc/resolv.conf changed after the installer snapshot; refusing to replace it");
                }
            } else if exists(runner, resolv_path)? {
                bail!("/etc/resolv.conf is not the systemd-resolved stub and has no rollback snapshot");
            }
            let output = runner.run("ln", &["-sfn", stub_target, resolv_path])?;
            if !output.success {
                bail!(
                    "linking /etc/resolv.conf to the systemd-resolved stub failed: {}",
                    output.stderr.trim()
                );
            }
        }
        let output = runner.run("resolvectl", &["flush-caches"])?;
        if !output.success {
            eprintln!("warning: could not flush systemd-resolved cache");
        }
        let output = runner.run_with_timeout(
            "resolvectl",
            &["query", "example.com"],
            std::time::Duration::from_secs(12),
        )?;
        if !output.success {
            bail!("DNS health check failed; inspect 'journalctl -u riceshower-dnsmasq -u riceshower-dnscrypt-cloudflare -u riceshower-dnscrypt-quad9'");
        }
        println!("dns: encrypted Cloudflare + Quad9 DoH active behind local failover proxy");
        Ok(())
    })();

    if let Err(error) = apply_result {
        let _ = runner.run(
            "systemctl",
            &["disable", "--now", "riceshower-dns-monitor.timer"],
        );
        let _ = runner.run(
            "systemctl",
            &["disable", "--now", "riceshower-dns-monitor.service"],
        );
        let _ = runner.run(
            "systemctl",
            &["disable", "--now", "riceshower-dnsmasq.service"],
        );
        let _ = runner.run(
            "systemctl",
            &["disable", "--now", "riceshower-dnscrypt-cloudflare.service"],
        );
        let _ = runner.run(
            "systemctl",
            &["disable", "--now", "riceshower-dnscrypt-quad9.service"],
        );
        let rollback = restore_snapshots(runner, &snapshots);
        let runtime_cleanup = remove_runtime_state(runner);
        let _ = runner.run("systemctl", &["daemon-reload"]);
        let _ = runner.run("systemctl", &["restart", "systemd-resolved.service"]);
        return match (rollback, runtime_cleanup) {
            (Ok(()), Ok(())) => {
                Err(error).context("DNS setup failed; previous resolver files were restored")
            }
            (restore_result, cleanup_result) => {
                let restore_detail = restore_result
                    .err()
                    .map(|failure| format!("snapshot restore: {failure:#}"))
                    .unwrap_or_default();
                let cleanup_detail = cleanup_result
                    .err()
                    .map(|failure| format!("runtime cleanup: {failure:#}"))
                    .unwrap_or_default();
                Err(error).context(format!(
                    "DNS setup failed and automatic rollback was incomplete: {restore_detail} {cleanup_detail}"
                ))
            }
        };
    }
    Ok(())
}

fn legacy_resolved_config() -> &'static str {
    r#"# Managed by riceshower-debian: Cloudflare DoH
[Resolve]
DNS=127.0.2.1
Domains=~.
FallbackDNS=
DNSSEC=no
DNSOverTLS=no
DNSStubListener=yes
"#
}

fn is_valid_nameserver_address(value: &str) -> bool {
    if value.parse::<IpAddr>().is_ok() {
        return true;
    }
    let Some((address, scope)) = value.split_once('%') else {
        return false;
    };
    address.parse::<Ipv6Addr>().is_ok()
        && !scope.is_empty()
        && scope.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '_' | '-' | '.')
        })
}

fn should_manage_default_dns_dropin(current: Option<&str>) -> bool {
    current.is_none_or(is_legacy_default_resolved_config)
}

fn is_legacy_default_resolved_config(content: &str) -> bool {
    if !content.ends_with('\n') {
        return false;
    }
    let mut lines = content.lines();
    if lines.next() != Some("# Managed by riceshower-debian") || lines.next() != Some("[Resolve]") {
        return false;
    }
    let Some(servers) = lines.next().and_then(|line| line.strip_prefix("DNS=")) else {
        return false;
    };
    if lines.next().is_some() {
        return false;
    }
    let servers = servers.split_whitespace().collect::<Vec<_>>();
    !servers.is_empty()
        && servers
            .iter()
            .all(|server| is_valid_nameserver_address(server))
}

fn is_valid_resolved_dropin_backup(path: &str) -> bool {
    let Some(name) = Path::new(path).file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    Path::new(path).parent() == Some(Path::new("/etc/systemd/resolved.conf.d"))
        && name
            .strip_prefix("90-riceshower-debian.conf.riceshower-backup-")
            .is_some_and(|suffix| {
                !suffix.is_empty()
                    && suffix
                        .chars()
                        .all(|character| character.is_ascii_digit() || character == '-')
            })
}

fn is_managed_dns_state(content: &str) -> bool {
    let mut lines = content.lines();
    if lines.next() != Some(CLOUDFLARE_MARKER) {
        return false;
    }

    let mut fields = std::collections::BTreeMap::new();
    for line in lines {
        let Some((key, value)) = line.split_once('=') else {
            return false;
        };
        if fields.insert(key, value).is_some() {
            return false;
        }
    }

    let required = [
        "resolv_backup",
        "default_proxy_config_sha256",
        "default_proxy_config_preexisting",
        "default_dnscrypt_preexisting",
    ];
    if required.iter().any(|key| !fields.contains_key(key))
        || fields.keys().any(|key| {
            !matches!(
                *key,
                "resolv_backup"
                    | "resolved_dropin_backup"
                    | "default_proxy_config_sha256"
                    | "default_proxy_config_preexisting"
                    | "default_dnscrypt_preexisting"
            )
        })
    {
        return false;
    }

    let resolv_backup = fields["resolv_backup"];
    let proxy_hash = fields["default_proxy_config_sha256"];
    let proxy_preexisting = fields["default_proxy_config_preexisting"];
    let dnscrypt_preexisting = fields["default_dnscrypt_preexisting"];
    let resolved_backup_valid = fields
        .get("resolved_dropin_backup")
        .is_none_or(|value| value.is_empty() || is_valid_resolved_dropin_backup(value));

    (resolv_backup.is_empty() || is_valid_resolv_backup(resolv_backup))
        && (proxy_hash.is_empty()
            || (proxy_hash.len() == 64 && proxy_hash.bytes().all(|byte| byte.is_ascii_hexdigit())))
        && matches!(proxy_preexisting, "true" | "false")
        && matches!(dnscrypt_preexisting, "true" | "false")
        && resolved_backup_valid
}

fn restore_resolved_dropin_backup(runner: &dyn Runner, state: &str) -> Result<bool> {
    let Some(backup) =
        dns_state_value(state, "resolved_dropin_backup").filter(|value| !value.is_empty())
    else {
        return Ok(true);
    };
    if !is_valid_resolved_dropin_backup(backup) {
        println!("dns: refusing to restore from unrecognized resolver drop-in backup {backup}");
        return Ok(false);
    }
    if !exists(runner, backup)? {
        println!("dns: resolver drop-in backup {backup} is missing; preserving DNS state");
        return Ok(false);
    }
    if exists(runner, DROP_IN)? {
        println!(
            "dns: preserving {DROP_IN}; it exists, so the saved resolver drop-in was not restored"
        );
        return Ok(false);
    }
    let output = runner.run("mv", &["--", backup, DROP_IN])?;
    if !output.success {
        bail!(
            "restoring {DROP_IN} from {backup} failed: {}",
            output.stderr.trim()
        );
    }
    println!("dns: restored previous resolver drop-in from {backup}");
    Ok(true)
}

fn file_matches(path: &str, expected: &str) -> bool {
    if fs::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_symlink()) {
        return false;
    }
    fs::read_to_string(path).is_ok_and(|current| current == expected)
}

fn remove_managed_file(runner: &dyn Runner, path: &str, expected: &[&str]) -> Result<bool> {
    let current = match fs::read_to_string(path) {
        Ok(current) => current,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error).with_context(|| format!("reading {path}")),
    };
    if !expected.iter().any(|content| current == *content) {
        println!("dns: preserving modified or unmanaged file {path}");
        return Ok(true);
    }
    let output = runner.run("rm", &["-f", path])?;
    if !output.success {
        bail!("removing {path} failed: {}", output.stderr.trim());
    }
    Ok(false)
}

fn remove_runtime_state(runner: &dyn Runner) -> Result<()> {
    let output = runner.run(
        "rm",
        &[
            "-f",
            DNS_RUNTIME_UPSTREAMS,
            DNS_RUNTIME_STATE,
            DNS_RUNTIME_LOCK,
        ],
    )?;
    if !output.success {
        bail!(
            "removing temporary DNS runtime state failed: {}",
            output.stderr.trim()
        );
    }
    Ok(())
}

pub fn uninstall(runner: &dyn Runner) -> Result<bool> {
    let managed_files = [
        (DNSMASQ_CONFIG, dnsmasq_config()),
        (CLOUDFLARE_CONFIG, cloudflare_instance_config()),
        (QUAD9_CONFIG, quad9_instance_config()),
        (CLOUDFLARE_UNIT, cloudflare_unit()),
        (QUAD9_UNIT, quad9_unit()),
        (DNSMASQ_UNIT, dnsmasq_unit()),
        (DNS_MONITOR_SCRIPT_PATH, DNS_MONITOR_SCRIPT),
        (DNS_MONITOR_UNIT, dns_monitor_unit()),
        (DNS_MONITOR_TIMER, dns_monitor_timer()),
        (DROP_IN, resolved_config()),
        (RESOLVED_DROP_IN, resolved_service_drop_in()),
    ];
    let mut any_managed_file = false;
    for (path, _) in &managed_files {
        any_managed_file |= exists(runner, path)?;
    }
    let all_managed_files = managed_files.iter().all(|(path, expected)| {
        file_matches(path, expected)
            || (*path == DROP_IN && file_matches(path, legacy_resolved_config()))
    });
    let units = [
        ("riceshower-dns-monitor.timer", DNS_MONITOR_TIMER),
        ("riceshower-dns-monitor.service", DNS_MONITOR_UNIT),
        ("riceshower-dnsmasq.service", DNSMASQ_UNIT),
        ("riceshower-dnscrypt-cloudflare.service", CLOUDFLARE_UNIT),
        ("riceshower-dnscrypt-quad9.service", QUAD9_UNIT),
    ];
    let mut any_active_unit = false;
    for (unit, _) in units {
        let active = runner.run("systemctl", &["is-active", "--quiet", unit])?;
        any_active_unit |= active.success;
    }
    if (any_managed_file || any_active_unit) && !all_managed_files {
        println!(
            "dns: preserving the DNS stack because a service or configuration file is modified or incomplete"
        );
        return Ok(true);
    }

    let mut preserved = false;
    if all_managed_files {
        for (unit, _) in units {
            let output = runner.run("systemctl", &["disable", "--now", unit])?;
            if !output.success {
                bail!("stopping {unit} failed: {}", output.stderr.trim());
            }
        }
        for (path, expected) in managed_files {
            let alternatives: &[&str] = if path == DROP_IN {
                &[resolved_config(), legacy_resolved_config()]
            } else {
                &[expected]
            };
            preserved |= remove_managed_file(runner, path, alternatives)?;
        }
        remove_runtime_state(runner)?;
    }

    let state_content = match fs::read_to_string(DNS_STATE) {
        Ok(content) => Some(content),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error).with_context(|| format!("reading {DNS_STATE}")),
    };
    if state_content.is_none() && default_dnscrypt_was_configured(runner) {
        println!(
            "dns: preserving package-default DNSCrypt services because ownership state is missing"
        );
        preserved = true;
    }
    if state_content.is_none() && exists(runner, PROXY_CONFIG)? {
        println!("dns: preserving {PROXY_CONFIG} because its original ownership state is missing");
        preserved = true;
    }
    if let Some(content) = state_content.as_deref() {
        let backup = content
            .lines()
            .find_map(|line| line.strip_prefix("resolv_backup="))
            .filter(|value| !value.is_empty());
        if let Some(backup) = backup {
            if !is_valid_resolv_backup(backup) {
                println!("dns: refusing to restore from unrecognized backup path {backup}");
                preserved = true;
            } else {
                let current_link = runner
                    .run("readlink", &["-f", "/etc/resolv.conf"])
                    .ok()
                    .filter(|output| output.success)
                    .map(|output| output.stdout.trim().to_string())
                    .unwrap_or_default();
                if current_link == "/run/systemd/resolve/stub-resolv.conf" {
                    if exists(runner, backup)? {
                        let output = runner.run("rm", &["-f", "/etc/resolv.conf"])?;
                        if !output.success {
                            bail!(
                                "removing managed /etc/resolv.conf failed: {}",
                                output.stderr.trim()
                            );
                        }
                        let output = runner.run("cp", &["-a", backup, "/etc/resolv.conf"])?;
                        if !output.success {
                            bail!(
                                "restoring /etc/resolv.conf from {backup} failed: {}",
                                output.stderr.trim()
                            );
                        }
                    } else {
                        println!(
                            "dns: backup {backup} is missing; preserving current /etc/resolv.conf"
                        );
                        preserved = true;
                    }
                } else {
                    let unchanged = runner.run("cmp", &["-s", backup, "/etc/resolv.conf"])?;
                    if !unchanged.success {
                        println!("dns: /etc/resolv.conf changed after installation; preserving it");
                        preserved = true;
                    }
                }
            }
        }
        if !restore_resolved_dropin_backup(runner, content)? {
            preserved = true;
        }
        let state_is_managed = is_managed_dns_state(content);
        let default_dnscrypt_preexisting = dns_state_value(content, "default_dnscrypt_preexisting");
        if default_dnscrypt_preexisting == Some("true")
            || (default_dnscrypt_preexisting != Some("true")
                && default_dnscrypt_was_configured(runner))
        {
            println!("dns: preserving package-default DNSCrypt service state");
            preserved = true;
        }
        if exists(runner, PROXY_CONFIG)? {
            let proxy_preexisting =
                dns_state_value(content, "default_proxy_config_preexisting") == Some("true");
            let current_hash = sha256_hex(
                &fs::read(PROXY_CONFIG).with_context(|| format!("reading {PROXY_CONFIG}"))?,
            );
            let baseline_hash = dns_state_value(content, "default_proxy_config_sha256");
            if proxy_preexisting || baseline_hash != Some(current_hash.as_str()) {
                println!("dns: preserving package-default DNSCrypt config {PROXY_CONFIG}");
                preserved = true;
            }
        }
        if state_is_managed && !preserved {
            let output = runner.run("rm", &["-f", DNS_STATE])?;
            if !output.success {
                bail!("removing {DNS_STATE} failed: {}", output.stderr.trim());
            }
        } else {
            println!("dns: preserving {DNS_STATE} because managed files still need review");
            preserved = true;
        }
    }

    let output = runner.run("systemctl", &["daemon-reload"])?;
    if !output.success {
        bail!("systemd daemon-reload failed: {}", output.stderr.trim());
    }
    let output = runner.run("systemctl", &["restart", "systemd-resolved.service"])?;
    if !output.success {
        eprintln!(
            "warning: systemd-resolved restart failed during DNS uninstall: {}",
            output.stderr.trim()
        );
    }
    Ok(preserved)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skips_resolved_stub() {
        let content = "nameserver 127.0.0.53\nnameserver 10.0.0.1\nnameserver fec0::1\n";
        assert_eq!(parse_nameservers(content), vec!["10.0.0.1", "fec0::1"]);
    }

    #[test]
    fn custom_managed_files_are_detected_and_preserved() {
        let mut custom = cloudflare_instance_config().to_string();
        custom.push_str("\n# private DoH endpoint configured by the user\n");
        assert!(is_managed_custom_file(
            &custom,
            CLOUDFLARE_MARKER,
            cloudflare_instance_config()
        ));
        assert!(!is_managed_custom_file(
            cloudflare_instance_config(),
            CLOUDFLARE_MARKER,
            cloudflare_instance_config()
        ));
        assert!(!is_managed_custom_file(
            "# unmanaged config",
            CLOUDFLARE_MARKER,
            cloudflare_instance_config()
        ));
    }

    #[test]
    fn dnscrypt_instance_configs_are_valid_and_isolated() {
        let cloudflare: toml::Value =
            toml::from_str(cloudflare_instance_config()).expect("valid Cloudflare TOML");
        let quad9: toml::Value = toml::from_str(quad9_instance_config()).expect("valid Quad9 TOML");
        assert_eq!(
            cloudflare["listen_addresses"][0].as_str(),
            Some("127.0.2.2:5353")
        );
        assert_eq!(
            quad9["listen_addresses"][0].as_str(),
            Some("127.0.2.3:5353")
        );
        assert_eq!(cloudflare["server_names"][0].as_str(), Some("cloudflare"));
        assert_eq!(
            quad9["server_names"][0].as_str(),
            Some("quad9-doh-ip4-port443-nofilter-pri")
        );
        assert_eq!(cloudflare["doh_servers"].as_bool(), Some(true));
        assert_eq!(quad9["doh_servers"].as_bool(), Some(true));
        assert!(cloudflare["static"]["cloudflare"]["stamp"]
            .as_str()
            .is_some_and(|stamp| stamp.starts_with("sdns://")));
        assert!(
            quad9["static"]["quad9-doh-ip4-port443-nofilter-pri"]["stamp"]
                .as_str()
                .is_some_and(|stamp| stamp.starts_with("sdns://"))
        );
        assert!(!cloudflare_instance_config().contains("bootstrap_resolvers"));
        assert!(!quad9_instance_config().contains("bootstrap_resolvers"));
    }

    #[test]
    fn dnscrypt_units_use_the_debian_package_account_without_a_nonexistent_group() {
        for unit in [cloudflare_unit(), quad9_unit()] {
            assert!(unit.contains("User=_dnscrypt-proxy"));
            assert!(!unit.contains("Group=_dnscrypt-proxy"));
            assert!(!unit.contains("Group="));
        }
    }

    #[test]
    fn dnsmasq_retries_and_forwards_to_both_encrypted_upstreams() {
        let config = dnsmasq_config();
        assert!(config.contains("fast-dns-retry=500,5000"));
        assert!(config.contains("conf-file=/run/riceshower-dnsmasq-upstreams.conf"));
        assert!(!config.contains("server=127.0.2.2#5353"));
        assert!(!config.contains("server=127.0.2.3#5353"));
        assert!(config.contains("strict-order"));
        assert!(config.contains("proxy-dnssec"));
        assert!(dns_monitor_unit().contains("Type=oneshot"));
        assert!(
            !dns_monitor_unit().contains("After=network-online.target riceshower-dnsmasq.service")
        );
        assert!(dns_monitor_timer().contains("OnUnitActiveSec=30s"));
        assert!(DNS_MONITOR_SCRIPT.contains("primary_successes"));
        assert!(DNS_MONITOR_SCRIPT.contains("exec flock -x \"$LOCK\""));
        assert!(DNS_MONITOR_SCRIPT.contains("\"$DIG_BIN\" -p 5353"));
        assert!(DNS_MONITOR_SCRIPT.contains("fail-closed"));
        assert!(config.contains("no-resolv"));
        assert!(!config.contains("1.1.1.1#53"));
    }

    #[test]
    fn dns_monitor_never_waits_for_dnsmasq_restart_while_holding_its_lock() {
        assert!(DNS_MONITOR_SCRIPT.contains("exec flock -x \"$LOCK\""));
        assert!(
            DNS_MONITOR_SCRIPT.contains("systemctl restart --no-block riceshower-dnsmasq.service")
        );
        assert!(
            !DNS_MONITOR_SCRIPT.contains("systemctl restart riceshower-dnsmasq.service\n"),
            "the monitor must never synchronously wait for dnsmasq because ExecStartPre reacquires the same lock"
        );
    }

    #[test]
    fn dns_monitor_accepts_systemd_execstartpre_initialize_argument() {
        assert!(
            DNS_MONITOR_SCRIPT.contains("[ \"$MODE\" = \"--initialize\" ] && MODE=\"initialize\"")
        );
        assert!(DNS_MONITOR_SCRIPT.contains("RICESHOWER_DNS_RUN_DIR:-/run"));
    }

    #[test]
    fn dns_monitor_retries_dnsmasq_recovery_when_service_is_inactive() {
        assert!(DNS_MONITOR_SCRIPT
            .contains("systemctl show --property=ActiveState --value riceshower-dnsmasq.service"));
        assert!(DNS_MONITOR_SCRIPT.contains("active|activating|reloading"));
        assert!(
            DNS_MONITOR_SCRIPT.contains("systemctl restart --no-block riceshower-dnsmasq.service")
        );
    }

    #[test]
    fn managed_dns_temporary_paths_are_unique_siblings() {
        let target = "/etc/systemd/resolved.conf.d/90-riceshower-debian.conf";
        let first = temporary_name(target);
        let second = temporary_name(target);

        assert_ne!(first, target);
        assert_ne!(first, second);
        assert!(first.starts_with(&format!("{target}.riceshower-tmp-")));
        assert_eq!(Path::new(&first).parent(), Path::new(target).parent());
    }

    #[test]
    fn refuses_symlink_and_non_file_dns_targets() {
        let directory = tempfile::tempdir().unwrap();
        let regular = directory.path().join("regular.conf");
        let link = directory.path().join("link.conf");
        let subdirectory = directory.path().join("directory.conf");
        fs::write(&regular, "user DNS configuration").unwrap();
        fs::create_dir(&subdirectory).unwrap();

        assert!(ensure_regular_managed_target(regular.to_str().unwrap()).is_ok());
        assert!(ensure_regular_managed_target(
            directory.path().join("missing.conf").to_str().unwrap()
        )
        .is_ok());
        assert!(ensure_regular_managed_target(subdirectory.to_str().unwrap()).is_err());

        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&regular, &link).unwrap();
            assert!(ensure_regular_managed_target(link.to_str().unwrap()).is_err());
        }
    }

    #[test]
    fn accepts_scoped_ipv6_nameservers_from_systemd_resolved() {
        assert!(is_valid_nameserver_address("192.0.2.1"));
        assert!(is_valid_nameserver_address("2001:db8::1"));
        assert!(is_valid_nameserver_address("fe80::1%enp3s0"));
        assert!(!is_valid_nameserver_address("fe80::1%"));
        assert!(!is_valid_nameserver_address("fe80::1%bad/interface"));
        assert!(!is_valid_nameserver_address("not-an-address"));
    }

    #[test]
    fn recognizes_only_the_exact_legacy_default_dns_dropin_shape() {
        let generated = "# Managed by riceshower-debian\n[Resolve]\nDNS=192.0.2.1 2001:db8::1\n";
        assert!(is_legacy_default_resolved_config(generated));
        assert!(!is_legacy_default_resolved_config(
            "# Managed by riceshower-debian\n[Resolve]\nDNS=not-an-ip\n"
        ));
        assert!(!is_legacy_default_resolved_config(
            "# Managed by riceshower-debian\n[Resolve]\nDNS=192.0.2.1\nDomains=~.\n"
        ));
        assert!(!is_legacy_default_resolved_config(
            "# user config\n[Resolve]\nDNS=192.0.2.1\n"
        ));
        assert!(!is_legacy_default_resolved_config(
            "# Managed by riceshower-debian\n[Resolve]\nDNS=192.0.2.1"
        ));
    }

    #[test]
    fn default_dns_preserves_unmanaged_resolver_dropins() {
        let generated = "# Managed by riceshower-debian\n[Resolve]\nDNS=192.0.2.1\n";
        let custom = "# administrator-managed\n[Resolve]\nDNS=10.0.0.53\nDomains=corp.example\n";

        assert!(should_manage_default_dns_dropin(None));
        assert!(should_manage_default_dns_dropin(Some(generated)));
        assert!(!should_manage_default_dns_dropin(Some(custom)));
        assert!(!should_manage_default_dns_dropin(Some(
            legacy_resolved_config()
        )));
        assert!(!should_manage_default_dns_dropin(Some(
            "[Resolve]\nDNS=10.0.0.53\n"
        )));
    }

    #[test]
    fn validates_only_resolver_dropin_backups_in_the_expected_directory() {
        assert!(is_valid_resolved_dropin_backup(
            "/etc/systemd/resolved.conf.d/90-riceshower-debian.conf.riceshower-backup-123456-42"
        ));
        assert!(!is_valid_resolved_dropin_backup(
            "/tmp/90-riceshower-debian.conf.riceshower-backup-123456-42"
        ));
        assert!(!is_valid_resolved_dropin_backup(
            "/etc/systemd/resolved.conf.d/other.conf.riceshower-backup-123456-42"
        ));
        assert!(!is_valid_resolved_dropin_backup(
            "/etc/systemd/resolved.conf.d/90-riceshower-debian.conf.riceshower-backup-../../etc/passwd"
        ));
    }

    #[test]
    fn rejects_duplicate_missing_and_unknown_dns_state_fields() {
        let valid = format!(
            "{CLOUDFLARE_MARKER}\nresolv_backup=\ndefault_proxy_config_sha256=\ndefault_proxy_config_preexisting=false\ndefault_dnscrypt_preexisting=false\n"
        );
        assert!(is_managed_dns_state(&valid));
        assert!(!is_managed_dns_state(&valid.replace(
            "resolv_backup=\n",
            "resolv_backup=\nresolv_backup=\n"
        )));
        assert!(!is_managed_dns_state(
            &valid.replace("default_dnscrypt_preexisting=false\n", "")
        ));
        assert!(!is_managed_dns_state(&format!("{valid}arbitrary=value\n")));
    }

    #[test]
    fn dns_state_accepts_legacy_schema_and_validated_dropin_backup_field() {
        let legacy = format!(
            "{CLOUDFLARE_MARKER}\nresolv_backup=\ndefault_proxy_config_sha256=\ndefault_proxy_config_preexisting=false\ndefault_dnscrypt_preexisting=false\n"
        );
        assert!(is_managed_dns_state(&legacy));
        let current = format!(
            "{CLOUDFLARE_MARKER}\nresolv_backup=\nresolved_dropin_backup=/etc/systemd/resolved.conf.d/90-riceshower-debian.conf.riceshower-backup-123456-42\ndefault_proxy_config_sha256=\ndefault_proxy_config_preexisting=false\ndefault_dnscrypt_preexisting=false\n"
        );
        assert!(is_managed_dns_state(&current));
        assert!(!is_managed_dns_state(&current.replace(
            "/etc/systemd/resolved.conf.d/90-riceshower-debian.conf.riceshower-backup-123456-42",
            "/tmp/attacker-controlled-backup"
        )));
        assert!(!is_managed_dns_state(&format!(
            "{current}unexpected=value\n"
        )));
    }

    #[test]
    fn resolved_link_report_detects_only_nonempty_link_entries() {
        let output = "Global: 127.0.2.10\nLink 2 (eth0): 192.168.1.1\nLink 3 (wlan0):\n";
        assert_eq!(
            resolved_link_lines(output),
            vec!["Link 2 (eth0): 192.168.1.1"]
        );
    }

    #[test]
    fn resolved_uses_local_proxy_without_plaintext_fallback() {
        let config = resolved_config();
        assert!(config.contains("DNS=127.0.2.10"));
        assert!(config.contains("FallbackDNS="));
    }
}
