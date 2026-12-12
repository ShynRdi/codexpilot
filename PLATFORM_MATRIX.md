# CodexPilot 2.0 platform matrix

This matrix separates build compatibility from native-agent and physical-client
acceptance. A build or cross-compile never promotes a platform to Supported.

| Host runtime | Architectures | Build | Native Codex runtime | Installer | Status / next evidence |
| --- | --- | --- | --- | --- | --- |
| Debian 13 Linux | x86_64 | PASS on v1.0.2 baseline | PASS with Codex 0.173.0 | PASS user-level installer | Supported baseline |
| Linux distributions | x86_64 | Existing binary matrix | Not uniformly verified | POSIX path | U01/U02 target; distro evidence required |
| Linux | aarch64 | Experimental build path | Not verified | Not packaged | Experimental; native runner required |
| macOS | Intel, Apple Silicon | Not verified | Not verified | launchd installer pending | U01/U02 blocked on native runners |
| Windows | x86_64, ARM64 | Not verified | Not verified | PowerShell installer pending | U01/U02 blocked on native runners |
| WSL2 | x86_64 | Not verified | Not verified | Windows/WSL guidance pending | Must be tested separately from Windows |

| Client | Layout/browser | Physical acceptance | Status |
| --- | --- | --- | --- |
| iOS/iPadOS | Chromium fixture proxy only; WebKit unavailable on Debian host | Required for keyboard, safe areas, PWA and background behavior | Operator gate |
| Android | Responsive fixture only | Required before support claim | Exploratory |
| Desktop browsers | Chromium regression suite on PR #19 | Firefox/WebKit runner evidence still separate | Partial |

Current verified evidence is documented in `docs/PLATFORM_SUPPORT.md`,
`docs/RELEASE_ACCEPTANCE_MATRIX.md`, and the issue #20 progress ledger. Unknown
or unavailable platform prerequisites are recorded as NOT_TESTED or BLOCKED.
