# Operator acceptance checklist

This checklist is intentionally short. It records actions that cannot be
proved by the Debian host or Chromium fixtures. Do not repeat an item already
verified on the same unchanged deployment unless the operator wants to.

## Existing device and direct access

- [ ] Open the trusted HTTPS origin in iPhone Safari or the installed PWA.
- [ ] Confirm the existing paired device still discovers sessions and history.
- [ ] On a disposable workspace/session only, submit a harmless task and watch
      streaming output and completion.
- [ ] Focus the composer and verify the keyboard does not zoom or cover Send.
- [ ] Open model selection, Usage, Prompt Library and a manual workflow step.

## Connected ecosystem

- [ ] From Devices, pair one additional disposable operator device, then revoke
      only that device and confirm the original device remains available.
- [ ] In Notifications, confirm permission/subscription state and use the
      explicit test-notification action.
- [ ] Verify the notification while the PWA is backgrounded. Verify closed-PWA
      delivery only if supported by the installed iOS version.
- [ ] If a disposable native turn completion is tested, record it separately
      from generic test-notification delivery.

## Evidence already supplied by the operator

The operator reported successful physical iPhone notification testing after the
v15 Service Worker fix. This is retained as operator evidence; it is not
expanded into separate claims of closed-PWA delivery, native completion-event
delivery, or second-device acceptance.

## Safety

Do not revoke the established device during acceptance, answer approvals in
real project sessions, expose pairing codes or credentials, or restart the
native Codex daemon. Any uncertain native mutation must be reconciled from
status/history before another explicit action.
