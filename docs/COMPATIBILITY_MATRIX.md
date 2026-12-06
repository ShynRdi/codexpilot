# Compatibility matrix

## Evidence classes

Binary execution only proves that the ELF can start in a distribution. It does not prove native Codex socket compatibility, systemd behavior, browser packaging, or physical-device behavior.

| Environment | GLIBC | v1.0.0 binary | v1.0.1 binary | v1.0.2 target | Native Codex | Status |
| --- | ---: | --- | --- | --- | --- |
| Debian 13 slim | 2.41 | PASS | PASS | Pending release acceptance | Verified for Codex 0.173.0 | Supported target |
| Debian 12 slim | 2.36 | FAIL_GLIBC | PASS | Pending release acceptance | Not tested | Binary compatibility only |
| Debian 11 slim | 2.31 | FAIL_GLIBC | PASS | Pending release acceptance | Not tested | Binary compatibility only |
| Ubuntu 26.04 | 2.43 | PASS | PASS | Pending release acceptance | Not tested | Binary compatibility only |
| Ubuntu 24.04 | 2.39 | PASS | PASS | Pending release acceptance | Not tested | Binary compatibility only |
| Ubuntu 22.04 | 2.35 | FAIL_GLIBC | PASS | Pending release acceptance | Not tested | Binary compatibility only |
| Ubuntu 20.04 | 2.31 | FAIL_GLIBC | PASS | Pending release acceptance | Not tested | Binary compatibility only |

The matrix is executed by scripts/compatibility/run.sh --mode binary. The image prefix is configurable with --registry; the default uses public.ecr.aws/docker/library because Docker Hub was previously rate-limited in the validation environment.

The v1.0.1 results above are historical. v1.0.2 acceptance must be run against the exact release bytes and recorded in its release report; it must not reuse a temporary CI merge-ref artifact.

## Support boundary

- Officially native-verified: Debian 13 x86_64 with Codex CLI/app-server 0.173.0.
- Binary portability target: Linux x86_64 distributions whose runtime provides the checked GLIBC baseline and required standard libraries.
- Ubuntu and older Debian binary results are compatibility evidence, not native Codex support claims.
- aarch64, macOS, Windows and WSL remain unverified or unsupported.
