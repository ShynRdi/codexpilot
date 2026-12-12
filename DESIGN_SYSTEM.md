# CodexPilot 2.0 design system

The existing charcoal/lavender interface is the visual baseline. New surfaces
must use the same primitives instead of creating provider-specific dashboards.

- **Layout:** mobile first, safe-area aware, 320–2560 CSS px; desktop uses a
  persistent navigation rail and content column; conversation keeps its own
  scroll context and Latest affordance.
- **Theme:** charcoal surfaces, lavender primary action, muted graphite borders,
  warm attention state, green healthy state; light theme must retain contrast.
- **Typography:** readable body text and code, visible hierarchy, no all-caps
  paragraphs; use labels for status and icons only as reinforcement.
- **Interaction:** 44 CSS px minimum touch targets, visible keyboard focus,
  accessible dialogs, escape/back behavior, no surprise submission, and explicit
  confirmation for destructive or external actions.
- **Capability UX:** unsupported actions are explained and disabled; verified,
  experimental and blocked states are visually distinct; errors include a safe
  recovery action without automatic mutation retry.
- **Content:** chronological messages, safe Markdown/code/diffs/tables, bounded
  history loading, preserved drafts, stable scroll position, and empty/loading/
  disconnected states that explain what the operator can do next.
- **Release evidence:** rendered screenshots must be inspected and attached to a
  reviewed golden-baseline record. Chromium fixture results do not stand in for
  WebKit or physical iPhone evidence.

See `web/src/index.css`, `tests/ui/README.md`, and PR #19 for the verified
implementation and regression boundary.
