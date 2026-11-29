use anyhow::{Context, Result};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

pub fn parse_os_release(input: &str) -> BTreeMap<String, String> {
    let mut values = BTreeMap::new();
    for raw in input.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        let value = value
            .strip_prefix('"')
            .and_then(|v| v.strip_suffix('"'))
            .or_else(|| value.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')))
            .unwrap_or(value);
        values.insert(key.trim().to_string(), value.to_string());
    }
    values
}

pub fn read_os_release() -> Result<BTreeMap<String, String>> {
    let content = fs::read_to_string("/etc/os-release").context("reading /etc/os-release")?;
    let mut values = parse_os_release(&content);
    if let Ok(debian_version) = fs::read_to_string("/etc/debian_version") {
        values.insert(
            "DEBIAN_VERSION".to_string(),
            debian_version.trim().to_string(),
        );
    }
    if let Some(suite) = installed_apt_suite() {
        values.insert("DEBIAN_SUITE".to_string(), suite.to_string());
    }
    Ok(values)
}

fn installed_apt_suite() -> Option<&'static str> {
    let mut paths = vec![PathBuf::from("/etc/apt/sources.list")];
    if let Ok(entries) = fs::read_dir("/etc/apt/sources.list.d") {
        for entry in entries.flatten() {
            let path = entry.path();
            if path
                .extension()
                .is_some_and(|ext| ext == "sources" || ext == "list")
            {
                paths.push(path);
            }
        }
    }

    let contents: Vec<String> = paths
        .into_iter()
        .filter_map(|path| fs::read_to_string(path).ok())
        .collect();
    detect_apt_suite(&contents)
}

fn detect_apt_suite(contents: &[String]) -> Option<&'static str> {
    let mut has_sid = false;
    let mut has_testing = false;
    let mut has_stable = false;

    for content in contents {
        if content.lines().any(|line| {
            line.trim_start()
                .split_once(':')
                .is_some_and(|(field, _)| field.eq_ignore_ascii_case("URIs"))
        }) {
            for stanza in content.split("\n\n") {
                let fields = deb822_fields(stanza);
                if fields
                    .get("enabled")
                    .is_some_and(|value| value.eq_ignore_ascii_case("no"))
                {
                    continue;
                }
                let is_debian = fields
                    .get("uris")
                    .is_some_and(|uris| uris.split_whitespace().any(is_debian_archive_uri));
                if !is_debian {
                    continue;
                }
                if let Some(suites) = fields.get("suites") {
                    classify_suites(
                        suites.split_whitespace(),
                        &mut has_sid,
                        &mut has_testing,
                        &mut has_stable,
                    );
                }
            }
        } else {
            for line in content.lines() {
                let line = line.split('#').next().unwrap_or_default().trim();
                let tokens: Vec<&str> = line.split_whitespace().collect();
                if !matches!(tokens.first().copied(), Some("deb" | "deb-src")) {
                    continue;
                }
                let mut index = 1;
                if tokens
                    .get(index)
                    .is_some_and(|token| token.starts_with('['))
                {
                    while index < tokens.len() {
                        let closes_options = tokens[index].ends_with(']');
                        index += 1;
                        if closes_options {
                            break;
                        }
                    }
                }
                let Some(uri) = tokens.get(index) else {
                    continue;
                };
                let Some(suite) = tokens.get(index + 1) else {
                    continue;
                };
                if is_debian_archive_uri(uri) {
                    classify_suites(
                        std::iter::once(*suite),
                        &mut has_sid,
                        &mut has_testing,
                        &mut has_stable,
                    );
                }
            }
        }
    }

    let suite_count = [has_sid, has_testing, has_stable]
        .into_iter()
        .filter(|present| *present)
        .count();
    match (suite_count, has_sid, has_testing, has_stable) {
        (0, _, _, _) => None,
        (1, true, _, _) => Some("unstable"),
        (1, _, true, _) => Some("testing"),
        (1, _, _, true) => Some("stable"),
        _ => Some("mixed"),
    }
}

fn deb822_fields(stanza: &str) -> BTreeMap<String, String> {
    let mut fields: BTreeMap<String, String> = BTreeMap::new();
    let mut current = None::<String>;
    for line in stanza.lines() {
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        if line.starts_with(char::is_whitespace) {
            if let Some(key) = &current {
                if let Some(value) = fields.get_mut(key) {
                    value.push(' ');
                    value.push_str(line.trim());
                }
            }
            continue;
        }
        let Some((key, value)) = line.split_once(':') else {
            current = None;
            continue;
        };
        let key = key.trim().to_ascii_lowercase();
        fields.insert(key.clone(), value.trim().to_string());
        current = Some(key);
    }
    fields
}

fn is_debian_archive_uri(uri: &str) -> bool {
    let Some(authority) = uri.split_once("://").map(|(_, rest)| rest) else {
        return false;
    };
    let host = authority
        .split('/')
        .next()
        .unwrap_or_default()
        .split('@')
        .next_back()
        .unwrap_or_default()
        .split(':')
        .next()
        .unwrap_or_default()
        .trim_matches(&['[', ']'][..])
        .to_ascii_lowercase();
    host == "debian.org" || host.ends_with(".debian.org")
}

fn classify_suites<'a>(
    suites: impl Iterator<Item = &'a str>,
    has_sid: &mut bool,
    has_testing: &mut bool,
    has_stable: &mut bool,
) {
    for suite in suites {
        let suite = suite
            .strip_suffix("-updates")
            .or_else(|| suite.strip_suffix("-security"))
            .unwrap_or(suite)
            .to_ascii_lowercase();
        match suite.as_str() {
            "unstable" | "sid" => *has_sid = true,
            "testing" | "forky" => *has_testing = true,
            "stable" | "trixie" => *has_stable = true,
            _ => {}
        }
    }
}

fn debian_suite(values: &BTreeMap<String, String>) -> &'static str {
    let version = values
        .get("VERSION_ID")
        .map(|value| value.to_ascii_lowercase());
    let codename = values
        .get("VERSION_CODENAME")
        .map(|value| value.to_ascii_lowercase());
    let pretty = values
        .get("PRETTY_NAME")
        .map(|value| value.to_ascii_lowercase())
        .unwrap_or_default();
    let os_identifies_sid = if let Some(debian_version) = values.get("DEBIAN_VERSION") {
        debian_version
            .to_ascii_lowercase()
            .split(|character: char| !character.is_ascii_alphanumeric())
            .any(|token| token == "sid")
    } else {
        codename
            .as_deref()
            .is_some_and(|value| value == "sid" || value == "unstable")
            || pretty.contains("/sid")
            || pretty
                .split(|character: char| !character.is_ascii_alphanumeric())
                .any(|token| token == "sid")
    };

    if let Some(suite) = values.get("DEBIAN_SUITE").map(|value| value.as_str()) {
        // A Sid OS release paired with Stable/Testing APT sources is a
        // contradictory configuration. Refuse to select a potentially
        // incompatible package map rather than trusting either side.
        if os_identifies_sid && !matches!(suite, "unstable" | "sid") {
            return "debian";
        }
        return match suite {
            "unstable" | "sid" => "debian-sid",
            "testing" | "forky" => "debian-testing",
            "stable" | "trixie" => "debian-stable",
            // Mixed APT suites are ambiguous; keep the host unsupported so
            // installation cannot silently select Sid from a mixed setup.
            _ => "debian",
        };
    }
    if os_identifies_sid {
        return "debian-sid";
    }
    if version
        .as_deref()
        .is_some_and(|value| value == "14" || value.starts_with("14."))
        || codename.as_deref() == Some("forky")
    {
        return "debian-testing";
    }
    if version
        .as_deref()
        .is_some_and(|value| value == "13" || value.starts_with("13."))
        || codename.as_deref() == Some("trixie")
    {
        return "debian-stable";
    }
    "debian"
}

pub fn detect_distro(values: &BTreeMap<String, String>) -> String {
    let id = values
        .get("ID")
        .map(String::as_str)
        .unwrap_or_default()
        .to_ascii_lowercase();
    match id.as_str() {
        "debian" => debian_suite(values),
        "" => "unknown",
        other => other,
    }
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_third_party_and_disabled_sid_sources() {
        let sources = vec![
            "Types: deb\nURIs: https://packages.example.com/debian\nSuites: sid\nComponents: main\n".to_string(),
            "Types: deb\nURIs: https://deb.debian.org/debian\nSuites: sid\nEnabled: no\nComponents: main\n".to_string(),
        ];
        assert_eq!(detect_apt_suite(&sources), None);
    }

    #[test]
    fn detects_enabled_debian_sid_in_deb822_with_continuations() {
        let sources = vec![
            "Types: deb\nURIs: https://deb.debian.org/debian\nSuites:\n sid\nComponents: main\n"
                .to_string(),
        ];
        assert_eq!(detect_apt_suite(&sources), Some("unstable"));
    }

    #[test]
    fn detects_sid_from_traditional_sources_with_options() {
        let sources = vec![
            "deb [arch=amd64 signed-by=/etc/apt/keyrings/debian.gpg] https://deb.debian.org/debian sid main\n".to_string(),
        ];
        assert_eq!(detect_apt_suite(&sources), Some("unstable"));
    }

    #[test]
    fn detects_mixed_debian_suites_but_groups_security_aliases() {
        let sources = vec![
            "deb https://deb.debian.org/debian trixie main\ndeb https://security.debian.org/debian-security trixie-security main\n".to_string(),
        ];
        assert_eq!(detect_apt_suite(&sources), Some("stable"));
        let mixed = vec![
            "deb https://deb.debian.org/debian sid main\ndeb https://deb.debian.org/debian trixie main\n".to_string(),
        ];
        assert_eq!(detect_apt_suite(&mixed), Some("mixed"));
    }

    #[test]
    fn sid_os_release_with_stable_apt_sources_is_unsupported() {
        let os = parse_os_release(
            "ID=debian\nVERSION_ID=14\nVERSION_CODENAME=forky\nPRETTY_NAME=\"Debian GNU/Linux forky/sid\"\nDEBIAN_SUITE=stable\n",
        );
        assert_eq!(detect_distro(&os), "debian");
    }

    #[test]
    fn testing_release_with_forky_debian_version_is_not_misread_as_sid() {
        let os = parse_os_release(
            "ID=debian\nVERSION_ID=14\nVERSION_CODENAME=forky\nPRETTY_NAME=\"Debian GNU/Linux forky/sid\"\nDEBIAN_VERSION=forky\nDEBIAN_SUITE=testing\n",
        );
        assert_eq!(detect_distro(&os), "debian-testing");
    }

    #[test]
    fn sid_os_release_with_testing_apt_sources_is_unsupported() {
        let os = parse_os_release(
            "ID=debian\nVERSION_ID=14\nVERSION_CODENAME=forky\nPRETTY_NAME=\"Debian GNU/Linux forky/sid\"\nDEBIAN_SUITE=testing\n",
        );
        assert_eq!(detect_distro(&os), "debian");
    }

    #[test]
    fn mixed_apt_suites_are_not_misclassified_as_sid() {
        let mixed = parse_os_release(
            "ID=debian\nVERSION_ID=14\nVERSION_CODENAME=forky\nDEBIAN_SUITE=mixed\n",
        );
        assert_eq!(detect_distro(&mixed), "debian");
    }

    #[test]
    fn detects_debian_suites() {
        let stable = parse_os_release("ID=debian\nVERSION_ID=13\nVERSION_CODENAME=trixie\n");
        assert_eq!(detect_distro(&stable), "debian-stable");
        let testing = parse_os_release("ID=debian\nVERSION_ID=14\nVERSION_CODENAME=forky\nPRETTY_NAME=\"Debian GNU/Linux 14 (forky)\"\n");
        assert_eq!(detect_distro(&testing), "debian-testing");
        let sid = parse_os_release("ID=debian\nVERSION_ID=14\nVERSION_CODENAME=forky\nPRETTY_NAME=\"Debian GNU/Linux forky/sid\"\n");
        assert_eq!(detect_distro(&sid), "debian-sid");
        let testing_apt = parse_os_release("ID=debian\nVERSION_ID=14\nVERSION_CODENAME=forky\nPRETTY_NAME=\"Debian GNU/Linux forky/sid\"\nDEBIAN_SUITE=testing\n");
        assert_eq!(detect_distro(&testing_apt), "debian");
    }
}
