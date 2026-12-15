# mini-iac

[![CI](https://img.shields.io/github/actions/workflow/status/seu-usuario/mini-iac/ci.yml?branch=main&label=CI)](https://github.com/seu-usuario/mini-iac/actions)
[![Rust](https://img.shields.io/badge/rust-1.75%2B-orange.svg?logo=rust)](https://www.rust-lang.org/)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

> **Language / Idioma:** [English](README.md) | [Português (Brasil)](README.pt-BR.md)

**Declarative Linux environment provisioning and configuration drift auditor CLI built in Rust.**

`mini-iac` reads a declarative YAML manifest describing the desired state of a Linux host—system packages, managed files (verified via SHA-256 checksums and octal permissions), symbolic links, and `systemd` services—inspects the live machine, computes an execution diff, and converges the environment idempotently.

---

## Features

* **Declarative YAML Manifests (`v1.0`)**: Define packages, files, symlinks, and `systemd` units in a single versioned file with automatic relative-path resolution.
* **Drift Detection & Compliance Auditing**: Compare live host state against your manifest using SHA-256 content digests, octal permission checks (`0644`, `0755`), symlink targets, and service states (`active` / `enabled`).
* **Idempotent Execution Engine**: Apply only the required changes (`Create`, `Update`, `Delete`), skipping already compliant resources (`NoOp`).
* **Safety Controls**: Supports `--dry-run`, interactive confirmation prompts (`[y/N]`), `-y` / `--auto-approve` for automation, and automatic `.bak` file backups via `--backup`.
* **CI/CD Ready**: Native `--json` output across all subcommands and semantic exit codes (`0`, `1`, `2`).

---

## Architecture

![Architecture Diagram](./architecture.jpeg)

1. **Manifest Parser & Validator (`src/manifest.rs`)**: Parses YAML, validates schema version (`"1.0"`), checks octal permissions, verifies source files exist when `state: present`, and prevents duplicate resources or path collisions.
2. **Inspector (`src/inspector.rs`)**: Queries the host filesystem, computes SHA-256 hashes, inspects symlink targets, checks installed packages, and queries `systemd` service states.
3. **Diff Engine (`src/engine/diff.rs`)**: Generates an `ExecutionPlan` categorizing changes into `Create`, `Update`, `Delete`, and `NoOp`, rendering human-readable colored diffs or structured JSON.
4. **Execution Engine (`src/engine/executor.rs`)**: Executes system mutations safely with optional `.bak` file preservation and dry-run simulation.

---

## Installation

### Build from Source

Requires Rust (`1.75+`) and Cargo:

```bash
git clone https://github.com/seu-usuario/mini-iac.git
cd mini-iac
cargo build --release
sudo cp target/release/mini-iac /usr/local/bin/
```

### Build via Docker (Debian Bookworm)

```bash
docker build -f Dockerfile.dev --target test-target -t mini-iac:latest .
docker run --rm mini-iac:latest --help
```

---

## Usage

```bash
# 1. Validate manifest syntax and semantic rules
mini-iac -f examples/manifest.yaml validate

# 2. Preview planned changes without modifying the system
mini-iac -f examples/manifest.yaml plan

# 3. Apply changes interactively (with automatic .bak file backups)
mini-iac -f examples/manifest.yaml apply --backup

# 4. Non-interactive apply for CI/CD or automation scripts
mini-iac -f examples/manifest.yaml apply -y

# 5. Audit system for configuration drift (exits with code 1 if drift is found)
mini-iac -f examples/manifest.yaml audit --strict

# 6. Output structured JSON for programmatic consumption
mini-iac -f examples/manifest.yaml --json plan
```

### Semantic Exit Codes

| Exit Code | Meaning |
| :--- | :--- |
| `0` | Success / System is compliant with the manifest (no drift). |
| `1` | Inspection or execution error, or drift detected under `audit --strict`. |
| `2` | Manifest file read error, invalid YAML syntax, or semantic validation failure. |

---

## Manifest Specification Example

```yaml
version: "1.0"
metadata:
  name: baseline-server
  description: Base packages, configuration files, symlinks, and services

resources:
  packages:
    - name: curl
      state: present
    - name: telnet
      state: absent

  files:
    - path: /etc/myapp/config.toml
      source: ./configs/config.toml
      mode: "0644"
      state: present

  symlinks:
    - path: /usr/local/bin/myapp
      target: /opt/myapp/bin/myapp
      state: present

  services:
    - name: ssh
      active: true
      enabled: true
```

---

## Development & Testing

```bash
# Check code formatting
cargo fmt --check

# Run linter with strict warnings
cargo clippy --all-targets -- -D warnings

# Run unit test suite
cargo test

# Run isolated End-to-End (E2E) container tests
chmod +x tests/e2e_container.sh
./tests/e2e_container.sh
```

---

## License

This project is licensed under the MIT License. See the [LICENSE](LICENSE) file for details.