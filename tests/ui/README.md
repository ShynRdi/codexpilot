# CodexPilot UI behavior regression

This suite exercises the actual built frontend in real Playwright browsers with a
deterministic API/WebSocket fixture. It never uses the production service,
native daemon, live sessions, credentials, or external URLs. The browser
network is intercepted and unexpected API endpoints are reported explicitly.

## Run locally

From the repository root, use a dedicated virtual environment:

```sh
python3 -m venv .venv-ui-test
.venv-ui-test/bin/pip install playwright==1.57.0
.venv-ui-test/bin/python tests/ui/behavior.py --dist web/dist --chromium /usr/bin/chromium --output /tmp/codexpilot-ui-report
```

The --dist directory must be a built frontend; use the verified release archive
for an immutable baseline instead:

```sh
.venv-ui-test/bin/python tests/ui/behavior.py \
  --artifact /path/to/codexpilot-v1.0.2-linux-x86_64.tar.gz \
  --chromium /usr/bin/chromium --output /tmp/codexpilot-ui-baseline
```

The official v1.0.2 SHA-256 is pinned. For other release artifacts provide their
independently verified SHA-256 via --sha256. Only regular frontend assets are
extracted. No installer is run.

For additional browsers (install their dependencies using the official
Playwright tooling in a disposable environment, not production):

```sh
.venv-ui-test/bin/python -m playwright install chromium webkit firefox
.venv-ui-test/bin/python tests/ui/behavior.py --dist web/dist \
  --browser chromium --browser webkit --browser firefox --all-viewports \
  --output /tmp/codexpilot-ui-all
```

Use --case chronology --case latest --viewport iphone-390 for a focused run,
or --screenshots to save all screenshots instead of only failed ones. Without
--all-viewports, all 18 cases execute at the 390px mobile and desktop sizes;
layout and focus cases additionally execute at the other responsive sizes,
including the 320x844, 1440px and 2560px release-gate states. All tests
receive fresh browser contexts. Failures are nonzero and do not stop the rest
of the matrix. Missing browser installations are BLOCKED, never PASS.

## Evidence

report.json and report.md contain per-case outcomes, duration, viewport, engine,
frontend fingerprint, artifact hash when available, and failure screenshots.
The immutable published v1.0.2 frontend was intentionally run as a baseline in
the PR #19 investigation (artifact SHA-256
`c44cbf3153beb82708589128176cdd35210b221f8f5e004349c862f5acb51ca5`); that
run exposed the conversation-order, scroll, context, command-palette,
navigation, focus and short-landscape defects. The corrected checked-out
frontend must pass the same assertions. Do not suppress a baseline failure or
replace it with a weaker assertion.

The fixture supplies descending native-shaped history because src/lib.rs
requests sortDirection=desc. The visible chronological order and Latest
destination are tested separately. The suite also checks scroll preservation
during streamed events, model/effort payloads, restricted commands, escape,
drafts, retry, context presentation, exact-turn steering and interrupt,
stored history/resume, pairing, attachments, manual queue, approval display,
navigation, and focus/target size.

This is not a replacement for existing packaged backend/browser integration,
security checks, real service-worker tests, actual native Codex acceptance,
or physical iPhone/PWA tests. A shortened viewport approximates keyboard
space but does not open a real iOS keyboard. CI captures deterministic synthetic
screenshots for every executed case; they are review evidence, not an
automatically approved golden-image baseline. Accessibility checks are limited
to selected focus and geometry assertions, not a complete WCAG audit.
