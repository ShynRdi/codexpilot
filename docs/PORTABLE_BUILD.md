# Portable Linux build

The release Linux x86_64 executable is built in the pinned image:

public.ecr.aws/docker/library/rust:1.89.0-slim-bullseye@sha256:a7a758a6c8493b507a3d75fa4dc3f41e2902f8f2eeb124ae5527df3d625539e6

This keeps the linker and glibc headers older than the supported runtime baseline without bundling or replacing system GLIBC. Audited locked dependency versions are preserved. Bundled SQLite remains enabled and TLS/Web Push use the existing Rust implementations.

Build locally:

    CODEXPILOT_SKIP_PULL=1 scripts/build-portable.sh
    CODEXPILOT_BINARY=target-portable/release/codexpilot CODEXPILOT_BUILD_MODE=portable scripts/package-release.sh release-artifacts

scripts/check-elf-compatibility.sh rejects a binary whose highest required GLIBC symbol exceeds 2.31. The resulting artifact must still be tested in the full matrix before release review.

The host build is not used for official Linux release artifacts. Docker is only a build/test dependency; it does not change host Docker configuration, firewall, VPN or service state.
