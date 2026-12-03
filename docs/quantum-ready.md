# RiceShower Quantum-Ready Security

RiceShower separates post-quantum cryptography (PQC) capability checks from SSH authentication key management. PQC algorithms run on conventional CPUs; quantum key distribution requires dedicated hardware and is not installed by this project.

## Commands

Run a read-only capability report:

```sh
./install.sh security-pqc status
./install.sh doctor
```

Probe the algorithms negotiated with a specific remote endpoint (these commands make outbound connections but do not change local configuration):

```sh
./install.sh security-pqc probe-ssh github.com
./install.sh security-pqc probe-ssh example.org 2222
./install.sh security-pqc probe-tls example.com
./install.sh security-pqc probe-tls example.com 8443
```

The SSH probe uses a clean, isolated SSH invocation: it ignores the user's SSH config, keys, agent and known-hosts file, and disables authentication methods. It reports the negotiated key-exchange algorithm from the verbose handshake even when the server subsequently rejects the unauthenticated probe. It does not write to `known_hosts`.

The TLS probe makes a bounded TLS 1.3 connection using OpenSSL, preferring `X25519MLKEM768` and allowing `X25519` as a compatibility fallback. It reports the ephemeral key-exchange group actually selected by the peer. A failed probe is **unknown**, not proof that the endpoint lacks PQC: DNS, firewalls, proxies, TLS versions, OpenSSL build options and endpoint policy can all affect the result.

Both probes intentionally reject IP literals and shell-option-like input; use a DNS hostname. They are diagnostic only and never alter system-wide cryptographic policy.

Create a dedicated GitHub authentication key. The installer offers this step after a successful interactive installation; you can also run it manually:

```sh
./install.sh security-pqc ssh-key
```

The command creates local key files and prints the public key for manual registration. It does not authenticate to GitHub, invoke GitHub CLI, or upload anything.

## GitHub SSH key handling

- Uses a dedicated Ed25519 authentication key at `~/.ssh/id_ed25519_riceshower`.
- Calls `ssh-keygen` interactively so the user can set a passphrase.
- Creates the key only when neither key file exists; it never overwrites an existing key.
- Refuses to regenerate when a private key exists but its public key is missing.
- Sets the private key to mode `0600` and the public key to `0644`.
- Adds a `github.com` SSH host block selecting the dedicated key only when no existing matching host block is present; otherwise it preserves the user's existing SSH configuration.
- Prints the public key and directs the user to https://github.com/settings/keys to add it manually as an **Authentication Key**.
- Never invokes `gh auth login`, `gh ssh-key add`, or any GitHub API. Only the public key is intended to be copied into GitHub; the private key remains on the machine.
- To verify after manual registration, run `ssh -T git@github.com`.

Ed25519 is the current SSH authentication key used for GitHub compatibility. It is **not** a post-quantum signature algorithm. Do not interpret successful GitHub SSH authentication as PQC protection.

## Capability reporting

The report checks whether the local OpenSSL installation exposes ML-KEM and PQC signature algorithms, and whether the installed OpenSSH client lists the hybrid `mlkem768x25519-sha256` or `sntrup761x25519-sha512@openssh.com` key-exchange method.

These are capability checks only. They do not prove that a remote TLS or SSH peer negotiated PQC. Use the endpoint-specific probes above to inspect a real handshake. A probe result applies only to that endpoint, port, network path and time; it is not a guarantee for other connections or applications.

RiceShower does not globally replace OpenSSL, rewrite SSH client/server configuration, disable classical algorithms, or silently change TLS, VPN, DNS, Secure Boot, GRUB, TPM, or disk encryption settings.

## Deployment policy

- Prefer standardized NIST PQC algorithms when both endpoints and the application support them.
- For SSH, prefer the standardized hybrid ML-KEM/X25519 key exchange when available; keep compatibility and recovery paths.
- For TLS, verify the actual negotiated handshake per application instead of assuming library support means protocol use.
- Keep AES-256 for symmetric encryption. ML-KEM is a key-encapsulation mechanism, not a bulk data cipher.
- Treat SLH-DSA as a hash-based signature family with a different mathematical basis, not as a drop-in replacement for ML-KEM.
- Do not replace APT, Git, GPG, Secure Boot, or firmware trust keys automatically.
- Keep LUKS2 and existing keyslots unchanged.
- Keep Strict DNS Egress opt-in and test VPN/split-DNS behavior before activation.

The local capability report is intentionally conservative. Unsupported applications and firmware remain marked as pending rather than being described as quantum-safe.
