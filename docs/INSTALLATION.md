# Installation

The release installer accepts a local archive and checksum file; it never downloads or executes an unchecked remote script.

```sh
./scripts/install.sh --artifact codexpilot-v1.0.2-linux-x86_64.tar.gz --checksums SHA256SUMS
```

Use `--no-service` for an isolated install. Use `--prefix`, `--bin-dir` and `--service-dir` for user-owned locations. Existing configuration and databases are outside the release directory and are preserved across upgrades.

After installation run `codexpilot doctor`, `codexpilot start` and `codexpilot pair`. The safe backend default is `127.0.0.1:8787`; iPhone access requires deliberately configured trusted private HTTPS and the existing LAN/VPN.
