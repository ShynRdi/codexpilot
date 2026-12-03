# Codex 0.173.0 protocol artifacts

These files were generated from the installed Codex CLI/app-server, not from a newer checkout:

```text
codex-cli 0.173.0
codex app-server daemon version -> managedCodexVersion/appServerVersion 0.173.0
official source tag: rust-v0.173.0
```

Generation commands used on the workstation:

```sh
codex app-server generate-json-schema --experimental --out SCHEMA_DIR
codex app-server generate-ts --experimental --out TS_DIR
```

The checked-in request/notification schemas and the selected v2 operation schemas are sanitized protocol artifacts. They contain no session data, credentials, paths or daemon logs.
