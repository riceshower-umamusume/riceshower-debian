use crate::process::Runner;
use anyhow::{bail, Context, Result};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const DROP_IN: &str = "/etc/systemd/resolved.conf.d/90-riceshower-debian.conf";
pub const PROXY_CONFIG: &str = "/etc/dnscrypt-proxy/dnscrypt-proxy.toml";
const CLOUDFLARE_MARKER: &str = "# Managed by riceshower-debian: Cloudflare DoH";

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
    if fs::read_to_string(PROXY_CONFIG).is_ok_and(|content| content.contains(CLOUDFLARE_MARKER)) {
        println!("dns: Cloudflare DoH proxy is managed; preserving its resolver configuration");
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
    if dry_run {
        println!("dns: would write {DROP_IN} with {}", servers.join(", "));
        return Ok(());
    }
    write_managed_file(runner, DROP_IN, &body, "# Managed by riceshower-debian")?;
    println!("dns: {DROP_IN} -> {}", servers.join(", "));
    Ok(())
}

pub fn cloudflare_config() -> &'static str {
    r#"# Managed by riceshower-debian: Cloudflare DoH
# Cloudflare and Quad9 are encrypted upstreams; unhealthy resolvers are excluded automatically.
# Static stamps include resolver IPs, so startup does not depend on plaintext DNS bootstrap.
server_names = ['cloudflare', 'quad9-doh-ip4-port443-nofilter-pri']
listen_addresses = []
max_clients = 250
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
netprobe_timeout = 15
netprobe_address = '1.1.1.1:443'
timeout = 5000
keepalive = 30
cache = true
lb_strategy = 'wp2'
lb_estimator = true

[static]
  [static.'cloudflare']
  stamp = 'sdns://AgcAAAAAAAAABzEuMC4wLjEAEmRucy5jbG91ZGZsYXJlLmNvbQovZG5zLXF1ZXJ5'

  [static.'quad9-doh-ip4-port443-nofilter-pri']
  stamp = 'sdns://AgYAAAAAAAAACDkuOS45LjEwILAZIHRLu3bJqwU-AeB7fgUORz0g95976kNfr-Q8nSQvE2RuczEwLnF1YWQ5Lm5ldDo0NDMKL2Rucy1xdWVyeQ'
"#
}

fn is_custom_proxy_config(current: &str) -> bool {
    current.contains(CLOUDFLARE_MARKER) && current != cloudflare_config()
}

fn backup_name(path: &str) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("{path}.riceshower-backup-{nanos}-{}", std::process::id())
}

fn exists(runner: &dyn Runner, path: &str) -> Result<bool> {
    let file = runner.run("test", &["-e", path])?;
    let link = runner.run("test", &["-L", path])?;
    Ok(file.success || link.success)
}

fn backup_unmanaged(runner: &dyn Runner, path: &str, marker: &str) -> Result<Option<PathBuf>> {
    if !exists(runner, path)? {
        return Ok(None);
    }
    if fs::read_to_string(path).is_ok_and(|content| content.contains(marker)) {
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
        let output = runner.run("rm", &["-f", path])?;
        if !output.success {
            bail!(
                "removing failed DNS target {path} during rollback: {}",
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

fn write_managed_file(runner: &dyn Runner, path: &str, content: &str, marker: &str) -> Result<()> {
    if fs::read_to_string(path).is_ok_and(|current| current == content) {
        return Ok(());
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

pub fn backup_resolv_conf(runner: &dyn Runner) -> Result<Option<String>> {
    let path = "/etc/resolv.conf";
    let target = "/run/systemd/resolve/stub-resolv.conf";
    let current_link = runner.run("readlink", &["-f", path])?;
    if current_link.stdout.trim() != target {
        return backup_unmanaged(runner, path, target)
            .map(|backup| backup.map(|path| path.display().to_string()));
    }
    Ok(None)
}

pub fn configure_cloudflare(
    runner: &dyn Runner,
    dry_run: bool,
    preinstall_resolv_backup: Option<&str>,
) -> Result<()> {
    let resolved = r#"# Managed by riceshower-debian: Cloudflare DoH
[Resolve]
DNS=127.0.2.1
Domains=~.
FallbackDNS=
DNSSEC=no
DNSOverTLS=no
DNSStubListener=yes
"#;
    if dry_run {
        println!("dns: would install dnscrypt-proxy with Cloudflare DoH and Quad9 DoH failover");
        println!("dns: would point systemd-resolved to 127.0.2.1 and enable its local stub");
        return Ok(());
    }

    let resolv = "/etc/resolv.conf";
    let target = "/run/systemd/resolve/stub-resolv.conf";
    let current_link = runner.run("readlink", &["-f", resolv])?;
    let preserve_custom_proxy =
        fs::read_to_string(PROXY_CONFIG).is_ok_and(|current| is_custom_proxy_config(&current));
    let mut snapshots = Vec::new();
    for (path, changed) in [
        (
            PROXY_CONFIG,
            !preserve_custom_proxy
                && fs::read_to_string(PROXY_CONFIG)
                    .map_or(true, |current| current != cloudflare_config()),
        ),
        (
            DROP_IN,
            fs::read_to_string(DROP_IN).map_or(true, |current| current != resolved),
        ),
        (
            resolv,
            preinstall_resolv_backup.is_none() && current_link.stdout.trim() != target,
        ),
    ] {
        if changed {
            snapshots.push((path.to_string(), snapshot_path(runner, path)?));
        }
    }
    if let Some(backup) = preinstall_resolv_backup {
        snapshots.push((resolv.to_string(), Some(backup.to_string())));
    }

    let apply_result = (|| -> Result<()> {
        let output = runner.run(
            "mkdir",
            &["-p", "/etc/dnscrypt-proxy", "/var/cache/dnscrypt-proxy"],
        )?;
        if !output.success {
            bail!(
                "preparing dnscrypt-proxy directories failed: {}",
                output.stderr.trim()
            );
        }
        if preserve_custom_proxy {
            println!("dns: preserving user-customized dnscrypt-proxy configuration");
            let output = runner.run("dnscrypt-proxy", &["-check", "-config", PROXY_CONFIG])?;
            if !output.success {
                bail!(
                    "user-customized dnscrypt-proxy configuration is invalid: {}",
                    output.stderr.trim()
                );
            }
        } else {
            let config_temp = format!("{PROXY_CONFIG}.riceshower-tmp");
            backup_unmanaged(runner, PROXY_CONFIG, CLOUDFLARE_MARKER)?;
            let output =
                runner.run_with_stdin("tee", &[config_temp.as_str()], cloudflare_config())?;
            if !output.success {
                bail!("writing {config_temp} failed: {}", output.stderr.trim());
            }
            let output = runner.run("chmod", &["0644", &config_temp])?;
            if !output.success {
                bail!(
                    "setting permissions on {config_temp} failed: {}",
                    output.stderr.trim()
                );
            }
            let output = runner.run("dnscrypt-proxy", &["-check", "-config", &config_temp])?;
            if !output.success {
                let _ = runner.run("rm", &["-f", &config_temp]);
                bail!(
                    "dnscrypt-proxy rejected its configuration: {}",
                    output.stderr.trim()
                );
            }
            let output = runner.run("mv", &[config_temp.as_str(), PROXY_CONFIG])?;
            if !output.success {
                bail!("installing {PROXY_CONFIG} failed: {}", output.stderr.trim());
            }
        }

        write_managed_file(
            runner,
            DROP_IN,
            resolved,
            "# Managed by riceshower-debian: Cloudflare DoH",
        )?;
        if current_link.stdout.trim() != target {
            backup_unmanaged(runner, resolv, target)?;
            let output = runner.run("ln", &["-sfn", target, resolv])?;
            if !output.success {
                bail!(
                    "linking {resolv} to systemd-resolved stub failed: {}",
                    output.stderr.trim()
                );
            }
        }

        for unit in [
            "systemd-resolved.service",
            "dnscrypt-proxy.socket",
            "dnscrypt-proxy.service",
        ] {
            let output = runner.run("systemctl", &["enable", "--now", unit])?;
            if !output.success {
                bail!("enabling {unit} failed: {}", output.stderr.trim());
            }
        }
        let output = runner.run("systemctl", &["restart", "dnscrypt-proxy.service"])?;
        if !output.success {
            bail!("restarting dnscrypt-proxy failed: {}", output.stderr.trim());
        }
        let output = runner.run("systemctl", &["restart", "systemd-resolved.service"])?;
        if !output.success {
            bail!(
                "restarting systemd-resolved failed: {}",
                output.stderr.trim()
            );
        }
        let output = runner.run(
            "systemctl",
            &["is-active", "--quiet", "dnscrypt-proxy.service"],
        )?;
        if !output.success {
            bail!("dnscrypt-proxy.service is not active after configuration");
        }
        let output = runner.run_with_timeout(
            "resolvectl",
            &["query", "example.com"],
            std::time::Duration::from_secs(10),
        )?;
        if !output.success {
            bail!("DNS health check failed after enabling Cloudflare DoH; inspect 'journalctl -u dnscrypt-proxy -u systemd-resolved'");
        }
        println!("dns: Cloudflare DoH enabled; Quad9 DoH is configured as an alternate resolver");
        Ok(())
    })();

    if let Err(error) = apply_result {
        let rollback = restore_snapshots(runner, &snapshots);
        let _ = runner.run("systemctl", &["restart", "dnscrypt-proxy.service"]);
        let _ = runner.run("systemctl", &["restart", "systemd-resolved.service"]);
        return match rollback {
            Ok(()) => Err(error).context("DNS setup failed; previous resolver files were restored"),
            Err(rollback_error) => Err(error).context(format!(
                "DNS setup failed and automatic rollback was incomplete: {rollback_error:#}"
            )),
        };
    }
    Ok(())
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
    fn preserves_user_customized_managed_dns_config() {
        let mut custom = cloudflare_config().to_string();
        custom.push_str("\n# private DoH endpoint configured by the user\n");
        assert!(is_custom_proxy_config(&custom));
        assert!(!is_custom_proxy_config(cloudflare_config()));
        assert!(!is_custom_proxy_config("# unmanaged config"));
    }

    #[test]
    fn cloudflare_config_uses_encrypted_upstreams_and_local_listener() {
        let config = cloudflare_config();
        assert!(
            config.contains("server_names = ['cloudflare', 'quad9-doh-ip4-port443-nofilter-pri']")
        );
        assert!(config.contains("doh_servers = true"));
        assert!(config.contains("lb_strategy = 'wp2'"));
        assert!(config.contains("listen_addresses = []"));
        assert!(config.contains("[static.'cloudflare']"));
        assert!(config.contains("[static.'quad9-doh-ip4-port443-nofilter-pri']"));
        assert!(!config.contains("bootstrap_resolvers"));
        assert!(!config.contains("[sources]"));

        let parsed: toml::Value = toml::from_str(config).expect("valid dnscrypt-proxy TOML");
        assert_eq!(parsed["doh_servers"].as_bool(), Some(true));
        assert!(parsed["static"]["cloudflare"]["stamp"]
            .as_str()
            .is_some_and(|stamp| stamp.starts_with("sdns://")));
        assert!(
            parsed["static"]["quad9-doh-ip4-port443-nofilter-pri"]["stamp"]
                .as_str()
                .is_some_and(|stamp| stamp.starts_with("sdns://"))
        );
    }
}
