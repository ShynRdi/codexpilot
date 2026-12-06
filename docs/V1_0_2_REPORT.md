# CodexPilot v1.0.2 release report

This report records acceptance for the exact v1.0.2 release artifact. The
artifact SHA-256, source commit and final acceptance report are authoritative;
temporary CI merge-ref artifacts must not be substituted.

## Scope

v1.0.2 is a maintenance release containing the Workflow Engine corrections and
executable acceptance infrastructure merged through PR #17. It adds no product
features and does not change production deployment state.

## Corrected defects

- Non-final operator-confirmed workflow steps now return to `ready` rather than
  being treated as final completion.
- Workflow execution reads expose durable checkpoint identity for acceptance and
  recovery reconciliation.
- Checkpoint confirmation requires the current execution state and step index,
  rejecting stale or duplicate confirmation.
- Workflow execution requires an exact loaded thread and, when supplied, an
  exact workspace match.

## Acceptance evidence

The authoritative report must show all mandatory executable definitions passing,
all seven binary environments represented, and the candidate archive hash bound
to every result. Packaged browser acceptance covers restart persistence,
checkpoint/thread restoration, remaining-step completion and no duplicate native
dispatch. Negative workflow paths cover duplicate, stale, wrong-thread,
invalid-checkpoint, native failure, disconnect and uncertain outcomes.

The published v1.0.1 workflow regression remains historical evidence. It is not
rewritten or relabeled as v1.0.2 evidence.

## Evidence boundaries

Deterministic mock-daemon acceptance is not real model execution. Session Resume,
real native Codex execution and physical-device acceptance remain separately
classified where not directly verified.

## Release metadata

The final source commit, artifact size, SHA-256, GLIBC requirement, CI URL and
anonymous download verification are filled from the final release run before
publication.
