# CodexPilot v1.0.1

CodexPilot v1.0.1 is a maintenance release focused on Linux portability and reproducible compatibility testing.

## Changes

- Builds the official Linux x86_64 candidate in a pinned Debian 11/Rust 1.89 environment.
- Verifies the ELF interpreter and GLIBC symbol ceiling before packaging.
- Makes release version and artifact metadata derive from Cargo and frontend metadata.
- Prevents an incompatible or failed candidate from replacing an existing installation.
- Adds a maintained seven-distribution binary matrix with registry-mirror support.
- Adds machine-readable JSONL, CSV, Markdown and JUnit compatibility reports.
- Adds a deterministic mock app-server integration path for the packaged executable.

## Compatibility

The v1.0.1 binary target is Linux x86_64 with a GLIBC 2.31 compatibility baseline. Binary execution is tested independently from native Codex compatibility, browser support and service-manager support. Debian 13 remains the only real native Codex runtime verified by the project.

This project remains independent of OpenAI and requires a separately installed compatible Codex CLI/app-server.
