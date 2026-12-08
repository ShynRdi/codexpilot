# Installation

The release installer accepts a local archive and checksum file; it never downloads or executes an unchecked remote script.

```sh
./scripts/install.sh --artifact codexpilot-v1.0.2-linux-x86_64.tar.gz --checksums SHA256SUMS
```

Use `--no-service` for an isolated install. Use `--prefix`, `--bin-dir` and `--service-dir` for user-owned locations. Existing configuration and databases are outside the release directory and are preserved across upgrades.

After installation run `codexpilot doctor`, `codexpilot start` and `codexpilot pair`. The safe backend default is `127.0.0.1:8787`; iPhone access requires deliberately configured trusted private HTTPS and the existing LAN/VPN.
## Windows preview

The repository includes `scripts/install.ps1` for a local, checksum-verified
ZIP artifact. It is intentionally artifact-driven and never downloads or runs a
remote script:

```powershell
pwsh -File .\scripts\install.ps1 -Artifact .\codexpilot-windows.zip -Checksums .\SHA256SUMS -NoService
```

The installer stages the candidate, preserves a rollback directory until the
move succeeds, refuses a stale rollback directory, and preserves configuration
outside the release directory. Windows service registration is not automated in
this preview; review the operator-owned launch method after installation.
Native named-pipe and Windows lifecycle acceptance require a Windows runner and
remain separate from the verified Debian release evidence.
