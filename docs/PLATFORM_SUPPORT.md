# Platform support

| Target | Build | Native runtime | Installer | Status |
| --- | --- | --- | --- | --- |
| Debian 13, Linux x86_64 | Verified | Verified with Codex 0.173.0 | Verified user-level installer | Supported |
| Ubuntu Linux x86_64 | Expected | Not independently verified here | Linux installer path | Unverified; not part of the official v1.0.0 verification claim |
| Linux aarch64 | Build path only | Not verified | Experimental when explicitly built | Experimental |
| macOS Apple Silicon | Not packaged | Native runtime not verified | No launchd installer | Unsupported claim |
| macOS Intel | Not packaged | Native runtime not verified | No launchd installer | Unsupported claim |
| Windows / WSL | Not supported | Not supported | None | Unsupported |

The official v1.0.0 runtime claim is limited to Debian 13 Linux x86_64. Compilation does not establish native protocol or service-manager support on a platform.
