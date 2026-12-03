# RiceShower Quantum-Ready Security

RiceShower provides a **quantum-readiness audit and opt-in diagnostics**, not a claim that every Linux subsystem is already quantum-safe. PQC algorithms run on conventional CPUs; quantum key distribution (QKD) requires specialized hardware and is outside this installer.

## Commands

Run a read-only system audit:

```sh
./install.sh security-pqc status
./install.sh doctor
```

Inspect a specific remote handshake:

```sh
./install.sh security-pqc probe-ssh github.com
./install.sh security-pqc probe-ssh example.org 2222
./install.sh security-pqc probe-tls example.com
./install.sh security-pqc probe-tls example.com 8443
```

The SSH probe disables authentication, ignores user SSH configuration/keys/agent, and does not persist host keys. It reports the key-exchange algorithm before authentication. **It does not verify server identity**, so the result is diagnostic and could be affected by an active man-in-the-middle. Do not use it to authenticate or exchange secrets.

The TLS probe requires TLS 1.3, verifies the certificate chain and requested hostname against the system CA store, and offers `X25519MLKEM768` with `X25519` as a compatibility fallback. It reports a group only after certificate verification succeeds. A failed probe means unknown/unverified, not proof that the peer lacks PQC.

## SSH authentication keys

Create the dedicated GitHub-compatible key:

```sh
./install.sh security-pqc ssh-key
```

This generates `~/.ssh/id_ed25519_riceshower`, prints only the public key and directs you to https://github.com/settings/keys for manual registration. The private key stays local. The installer does not log in to GitHub or upload keys.

Create a separate hybrid post-quantum SSH authentication key (OpenSSH 10.5+):

```sh
./install.sh security-pqc ssh-pqc-key
```

This generates `~/.ssh/id_mldsa44_ed25519_riceshower` using OpenSSH's `ssh-mldsa44-ed25519` hybrid signature scheme (ML-DSA-44 + Ed25519). Use it only with a server and/or SSH certificate authority that supports the same algorithm. It is not the GitHub key; keep the dedicated Ed25519 GitHub key separate. The PQC key is opt-in, passphrase-protected interactively, and never overwrites an existing key.

## What the audit checks

- **OpenSSL:** local provider exposure of ML-KEM, ML-DSA and SLH-DSA.
- **OpenSSH:** local hybrid key-exchange support and the hybrid `ssh-mldsa44-ed25519` signature algorithm.
- **strongSwan/IKEv2:** asks the running daemon for loaded algorithms and detects ML-KEM. strongSwan 6.0+ supports multiple IKEv2 key exchanges (RFC 9370), including an additional `ke1_mlkem768` exchange when a suitable crypto plugin is loaded.
- **WireGuard:** inventories interface names only. WireGuard's standard handshake is not post-quantum. Its static preshared-key option can add a symmetric secret but does not create a post-quantum, forward-secret handshake.
- **Storage:** detects LUKS/crypt mappings without reading key material or changing volumes. LUKS keyslots are not PQC KEM exchanges. AES-256 bulk encryption remains a suitable symmetric choice against Grover-style quadratic speedup, but this does not make classical key provisioning or the whole storage stack post-quantum.

A local capability is not proof of a negotiated connection. A negotiated hybrid KEX protects only the measured connection and does not automatically make application signatures, authentication, VPN tunnels, boot trust or storage key management quantum-resistant.

## VPN deployment guidance

Do not silently replace or restart a working VPN. Both IKEv2 peers must support RFC 9370 multiple key exchanges, ML-KEM, compatible plugins and matching proposals. For an existing strongSwan IKE proposal, the additional-KEM portion is expressed using a proposal such as:

```ini
# Fragment only; adapt to the existing peer's encryption/PRF proposal.
proposals = aes256gcm16-prfsha384-x25519-ke1_mlkem768
```

This is not a complete connection configuration and must not be pasted over an existing production configuration without matching peer-side changes and a rollback plan. Check the running daemon's loaded algorithms with `swanctl --list-algs` first. For WireGuard, do not claim PQC based only on setting a static PSK; a separately authenticated PQ key-establishment and rotation design is required.

## Deployment policy

- Prefer standardized NIST PQC algorithms when both endpoints and the application support them.
- Keep classical compatibility until every required peer is confirmed; never disable classical algorithms globally as an installer side effect.
- Do not replace APT, Git, GPG, firmware, Secure Boot, TPM, SSH server or certificate-authority keys automatically.
- Do not rewrite TLS library configuration or global crypto policies automatically.
- Keep LUKS2 volumes and existing keyslots unchanged. Any future storage migration requires tested recovery media, backups and a separately designed key lifecycle.
- Keep Strict DNS Egress opt-in and preserve VPN/split-DNS behavior.
- Treat missing tools, inactive daemons and failed network probes as **not verified**, never as proof of PQC support or lack of support.

The audit is read-only. It does not install a VPN, modify network routes, alter DNS, restart services, change boot settings, rotate keys or re-encrypt disks.
