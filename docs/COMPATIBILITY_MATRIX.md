# Compatibility matrix

## Evidence classes

Binary execution only proves that the ELF can start in a distribution. It does not prove native Codex socket compatibility, systemd behavior, browser packaging, or physical-device behavior.

| Environment | GLIBC | v1.0.0 binary | v1.0.1 candidate | Native Codex | Status |
| --- | ---: | --- | --- | --- | --- |
| Debian 13 slim | 2.41 | PASS | PASS | Verified for Codex 0.173.0 | Supported target |
| Debian 12 slim | 2.36 | FAIL_GLIBC | PASS | Not tested | Binary compatibility only |
| Debian 11 slim | 2.31 | FAIL_GLIBC | PASS | Not tested | Binary compatibility only |
| Ubuntu 26.04 | 2.43 | PASS | PASS | Not tested | Binary compatibility only |
| Ubuntu 24.04 | 2.39 | PASS | PASS | Not tested | Binary compatibility only |
| Ubuntu 22.04 | 2.35 | FAIL_GLIBC | PASS | Not tested | Binary compatibility only |
| Ubuntu 20.04 | 2.31 | FAIL_GLIBC | PASS | Not tested | Binary compatibility only |

The matrix is executed by scripts/compatibility/run.sh --mode binary. The image prefix is configurable with --registry; the default uses public.ecr.aws/docker/library because Docker Hub was previously rate-limited in the validation environment.

The v1.0.1 candidate tested on 2026-12-05 was built from the maintenance branch with Rust 1.89.0/Debian 11 and required GLIBC 2.29. The seven matrix runs all passed binary startup and version/help execution. Exact image digests are retained in the local sanitized JUnit/CSV report and are not release inputs.

## Support boundary

- Officially native-verified: Debian 13 x86_64 with Codex CLI/app-server 0.173.0.
- Binary portability target: Linux x86_64 distributions whose runtime provides the checked GLIBC baseline and required standard libraries.
- Ubuntu and older Debian binary results are compatibility evidence, not native Codex support claims.
- aarch64, macOS, Windows and WSL remain unverified or unsupported.
