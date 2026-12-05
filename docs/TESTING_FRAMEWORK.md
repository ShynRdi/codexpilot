# Compatibility and integration testing

The maintained entrypoint is:

    scripts/compatibility/run.sh --mode full --artifact release-artifacts/codexpilot-v1.0.1-linux-x86_64.tar.gz

Available modes:

- binary: seven clean Linux x86_64 containers, with image digest and GLIBC details.
- installer: fresh, repeat, checksum rejection, upgrade-state and management lifecycle checks.
- browser: TypeScript, production build, push regression, real Service Worker lifecycle and responsive Chromium checks.
- backend: the packaged executable against the deterministic version-shaped Unix-socket mock daemon.
- full: all of the above.

The runner writes sanitized JSONL, CSV, Markdown and JUnit files. One failed distribution does not stop the remaining matrix. Use --distro for a single distribution and --registry to select an approved image mirror.

The backend integration is deliberately synthetic. It validates CodexPilot's actual packaged HTTP/WebSocket/authentication boundary and deterministic protocol handling; it is not evidence of real model execution. Real native acceptance remains opt-in and must use a separate disposable Codex setup. Production sockets, credentials, sessions and device cookies are never mounted.

The browser checks use the existing frontend suites rather than duplicating their assertions. Network/registry failures are classified separately from application failures.
