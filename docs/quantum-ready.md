# RiceShower Quantum-Ready Security

RiceShower separates post-quantum cryptography (PQC) capability checks from SSH authentication key management. PQC algorithms run on conventional CPUs; quantum key distribution requires dedicated hardware and is not installed by this project.

## Commands

Run a read-only capability report:

```sh
./install.sh security-pqc status
./install.sh doctor
```

Create a dedicated GitHub authentication key and register its public half:

```sh
./install.sh security-pqc ssh-key --github
```

The installer also offers this step after a successful interactive installation. In non-interactive sessions it prints the command instead of creating an unencrypted key or blocking the install.

## GitHub SSH key handling

- Uses a dedicated Ed25519 authentication key at `~/.ssh/id_ed25519_riceshower`.
- Calls `ssh-keygen` interactively so the user can set a passphrase.
- Creates the key only when neither key file exists; it never overwrites an existing key.
- Refuses to regenerate when a private key exists but its public key is missing.
- Sets the private key to mode `0600` and the public key to `0644`.
- Adds a `github.com` SSH host block selecting the dedicated key only when no existing matching host block is present; otherwise it preserves the user's existing SSH configuration.
- Uses the Debian GitHub CLI package as the bootstrap, preferring a source-built `~/.local/bin/gh` when present; uploads only the `.pub` file.
- Starts GitHub's interactive device login when needed, so account authorization remains in the user's hands.
- Checks the authenticated account's existing SSH keys first, making registration idempotent.
- Never prints, uploads, or stores the private key in the repository.

Ed25519 is the current SSH authentication key used for GitHub compatibility. It is **not** a post-quantum signature algorithm. Do not interpret successful GitHub SSH authentication as PQC protection.

## Capability reporting

The report checks whether the local OpenSSL installation exposes ML-KEM and PQC signature algorithms, and whether the installed OpenSSH client lists the hybrid `mlkem768x25519-sha256` key-exchange method.

These are capability checks only. They do not prove that a remote TLS or SSH peer negotiated PQC. A live connection must be inspected separately, and both endpoints must support the same algorithm.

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
