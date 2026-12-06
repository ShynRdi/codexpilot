# Platform support

| Target | Build | Native runtime | Installer | Status |
| --- | --- | --- | --- | --- |
| Debian 13, Linux x86_64 | Verified | Verified with Codex 0.173.0 | Verified user-level installer | Supported |
| Debian 11/12, Linux x86_64 | v1.0.2 binary matrix target | Native runtime not verified | Installer candidate coverage | Binary compatibility evidence only |
| Ubuntu 20.04/22.04/24.04/26.04, Linux x86_64 | v1.0.2 binary matrix target | Native runtime not verified | Installer candidate coverage | Binary compatibility evidence only |
| Linux aarch64 | Build path only | Not verified | Experimental when explicitly built | Experimental |
| macOS Apple Silicon | Not packaged | Native runtime not verified | No launchd installer | Unsupported claim |
| macOS Intel | Not packaged | Native runtime not verified | No launchd installer | Unsupported claim |
| Windows / WSL | Not supported | Not supported | None | Unsupported |

The official native runtime claim is limited to Debian 13 Linux x86_64. A passing binary matrix result establishes ELF startup compatibility only; it does not establish native protocol or service-manager support on a platform.
