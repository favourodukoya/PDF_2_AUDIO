# 0001: Run entirely in the browser

**Status:** accepted, 2026-12-21

## Context

The first version converted documents on a server, inside the web request. Long books timed out. A
modern server version would need a queue, workers, storage, virus scanning and rate limiting, plus a
VPS to run them on. Paid voice APIs would also let strangers spend the owner's money.

## Decision

Parse documents, generate speech and store audio in the visitor's browser. Ship static files only.

## Consequences

- Documents never leave the device, and hosting costs nothing.
- There is no server to attack, so the main threat is a malicious document. See [SECURITY.md](../../SECURITY.md).
- Visitors download a voice model on first use, and speed depends on their device.
- Audio is only generated while the tab is open.
