#!/usr/bin/env python3
"""Behavioral UI regression tests for CodexPilot's real built frontend.

No production server, credentials, native socket or filesystem writes to a
workspace. All API and WebSocket traffic is handled by deterministic fixtures.
Use --artifact for exact published bytes or --dist for a candidate build.
"""
import argparse
import hashlib
import json
import mimetypes
import re
import shutil
import sys
import tarfile
import tempfile
import time
import traceback
from datetime import datetime, timezone
from pathlib import Path, PurePosixPath
from urllib.parse import urlparse

from playwright.sync_api import sync_playwright, expect

ORIGIN = "http://127.0.0.1:18472"
PUBLISHED_SHA = "c44cbf3153beb82708589128176cdd35210b221f8f5e004349c862f5acb51ca5"
A, B, STORED = "fixture-thread-a", "fixture-thread-b", "fixture-stored"
WORKSPACE = "/tmp/codexpilot-ui-test-only"
VIEWPORTS = [
    ("iphone-small", 320, 568, True),
    ("iphone-small-tall", 320, 844, True),
    ("iphone-375", 375, 667, True),
    ("iphone-390", 390, 844, True),
    ("iphone-430", 430, 932, True),
    ("keyboard-like", 390, 480, True),
    ("landscape", 844, 390, True),
    ("tablet", 768, 1024, True),
    ("tablet-wide", 820, 1180, True),
    ("desktop-compact", 1024, 768, False),
    ("desktop", 1280, 900, False),
    ("desktop-wide", 1440, 900, False),
    ("desktop-full-hd", 1920, 1080, False),
    ("desktop-ultrawide", 2560, 1200, False),
]


def require(condition, message):
    if not condition:
        raise AssertionError(message)


def turn(n, prefix="TURN", long=False):
    user = f"{prefix}_{n:02d}_USER"
    answer = f"{prefix}_{n:02d}_ANSWER"
    if long:
        answer += "\n\n" + "A deliberately long paragraph. " * 18
        answer += "\n\n| Field | Value |\n| --- | --- |\n| Example | " + "x" * 100 + " |"
        answer += "\n\n~~~python\n" + "identifier_" * 45 + "\n~~~"
    return {"turn": {"id": f"{prefix}-{n}", "items": [
        {"id": f"{prefix}-{n}-u", "type": "userMessage",
         "content": [{"type": "text", "text": user}]},
        {"id": f"{prefix}-{n}-a", "type": "agentMessage", "text": answer}
    ]}}


def extract_dist(archive, expected, destination):
    digest = hashlib.sha256(archive.read_bytes()).hexdigest()
    require(digest == expected, "Archive SHA-256 mismatch; refusing to run")
    count = 0
    with tarfile.open(archive, "r:gz") as tar:
        for member in tar:
            path = PurePosixPath(member.name)
            parts = path.parts
            if len(parts) < 4 or parts[1:3] != ("web", "dist"):
                continue
            require(not path.is_absolute() and ".." not in parts,
                    "Unsafe archive path")
            require(parts[0].startswith("codexpilot-v"), "Unexpected archive root")
            if member.isdir():
                continue
            require(member.isfile(), "Non-regular frontend asset")
            target = destination.joinpath(*parts[3:])
            target.parent.mkdir(parents=True, exist_ok=True)
            with tar.extractfile(member) as source, target.open("wb") as out:
                shutil.copyfileobj(source, out)
            count += 1
    require(count > 0 and (destination / "index.html").is_file(), "Missing packaged frontend")
    return digest


def tree_digest(root):
    h = hashlib.sha256()
    for path in sorted(root.rglob("*")):
        if path.is_file():
            h.update(path.relative_to(root).as_posix().encode() + b"\0")
            h.update(hashlib.sha256(path.read_bytes()).digest())
    return h.hexdigest()


class Fixture:
    def __init__(self, dist, paired=True):
        self.dist = dist.resolve()
        self.paired = paired
        self.loaded = {A: True, B: True, STORED: False}
        # This is the actual v1.0.2 history contract: turn/turns/list uses desc.
        self.history = {
            A: [turn(i, long=True) for i in range(12, 0, -1)],
            B: [turn(1, "OTHER")],
            STORED: [turn(1, "STORED")],
        }
        self.requests = []
        self.unknown = []
        self.sockets = {}
        self.history_error = False
        self.approvals = []
        self.v2_messages = []
        self.v2_permissions = []
        self.v2_sequence = 1
        self.v2_turn_id = None
        self.v2_socket = None
        self.v2_catalog_pages = 0
        self.thread = {
            A: {"id": A, "name": "UI test alpha", "model": "fixture-model",
                "status": {"type": "idle"}, "updatedAt": "2026-12-01T10:00:00Z"},
            B: {"id": B, "name": "UI test beta", "model": "fixture-model",
                "status": {"type": "idle"}, "updatedAt": "2026-12-01T09:00:00Z"},
            STORED: {"id": STORED, "name": "UI test stored", "model": "fixture-model",
                "status": {"type": "notLoaded"}, "updatedAt": "2026-12-01T08:00:00Z"},
        }

    def ws(self, route):
        url = urlparse(route.url)
        if url.netloc != urlparse(ORIGIN).netloc or not (
                url.path.startswith("/api/events/")
                or url.path == "/api/v2/sessions/internal-fixture-session/events"):
            route.close()
            return
        if url.path.startswith("/api/v2/"):
            self.v2_socket = route
            route.on_message(lambda _: None)
            return
        thread = url.path.rsplit("/", 1)[-1]
        if thread not in self.thread:
            route.close()
            return
        self.sockets[thread] = route
        route.on_message(lambda _: None)

    def event(self, thread, method, params):
        require(thread in self.sockets, "No fixture WebSocket for thread")
        self.sockets[thread].send(json.dumps({"method": method, "params": params}))

    def v2_event(self, kind, payload=None, sequence=None, turn_id=None):
        require(self.v2_socket is not None, "No fixture v2 WebSocket")
        if sequence is None:
            self.v2_sequence += 1
            sequence = self.v2_sequence
        else:
            self.v2_sequence = max(self.v2_sequence, sequence)
        self.v2_socket.send(json.dumps({"schemaVersion": 1,
                                        "sessionId": "internal-fixture-session",
                                        "turnId": turn_id or self.v2_turn_id,
                                        "sequence": sequence,
                                        "kind": kind,
                                        "timestamp": 1796342400,
                                        "payload": payload or {}}))

    def posts(self, suffix=None):
        return [r for r in self.requests if r["method"] != "GET"
                and (suffix is None or r["path"].endswith(suffix))]

    def route(self, route):
        req = route.request
        url = urlparse(req.url)
        if url.scheme != "http" or url.netloc != urlparse(ORIGIN).netloc:
            route.abort()
            return
        p = url.path
        if not p.startswith("/api/"):
            candidate = (self.dist / p.lstrip("/")).resolve() if p != "/" else self.dist / "index.html"
            if not candidate.is_relative_to(self.dist) or not candidate.is_file():
                route.fulfill(status=404, body="Not found")
                return
            mime = mimetypes.guess_type(candidate.name)[0] or "application/octet-stream"
            if candidate.suffix == ".js":
                mime = "application/javascript"
            route.fulfill(status=200, path=str(candidate), content_type=mime)
            return
        body = req.post_data_json if req.post_data else None
        self.requests.append({"method": req.method, "path": p, "body": body})
        def send(value, status=200):
            route.fulfill(status=status, json=value, headers={"Cache-Control": "no-store"})

        if p == "/api/auth/state":
            return send({"paired": self.paired})
        if p == "/api/auth/pair" and req.method == "POST":
            if body.get("code") != "fixture-code":
                return send({"error": "Invalid fixture pairing code"}, 401)
            self.paired = True
            return send({"paired": True})
        if not self.paired:
            return send({"error": "Unauthenticated fixture"}, 401)
        if p == "/api/sessions":
            return send({"workspaces": {WORKSPACE: [
                {"loadedOnDaemon": self.loaded[t], "thread": data}
                for t, data in self.thread.items()]}})
        if p == "/api/v2/sessions":
            if req.method == "POST":
                require(body.get("instanceId") == "fixture-acp", "Managed session used the wrong agent instance")
                require(body.get("workspace") == WORKSPACE, "Managed session used an unapproved workspace")
                return send({"id": "internal-fixture-session", "providerId": "custom-acp",
                             "instanceId": "fixture-acp", "nativeSessionId": "native-fixture-session",
                             "workspace": WORKSPACE, "title": "Fixture ACP session", "state": "idle"}, 201)
            self.v2_catalog_pages += 1
            cursor = urlparse(req.url).query
            if "cursor=fixture-page-2" in cursor:
                return send({"items": [{"id": "internal-fixture-session-2", "providerId": "custom-acp", "instanceId": "fixture-acp", "nativeSessionId": "native-fixture-session-2", "workspace": WORKSPACE, "title": "Fixture paginated session", "state": "idle"}], "nextCursor": None})
            return send({"items": [], "nextCursor": "fixture-page-2"})
        if p == "/api/v2/agents":
            return send({"providers": [], "instances": [], "runtime": {
                "configured": True,
                "providers": [{"provider": {"providerId": "custom-acp", "displayName": "Fixture ACP"},
                               "instance": {"instanceId": "fixture-acp"},
                               "workspaceRoots": [WORKSPACE]}],
                "sessions": []}})
        if p == "/api/v2/sessions/internal-fixture-session/snapshot":
            return send({"session": {"id": "internal-fixture-session", "state": "idle"},
                         "messages": self.v2_messages,
                         "pendingPermissions": self.v2_permissions,
                         "activeTurn": {"id": self.v2_turn_id, "state": "running"} if self.v2_turn_id else None,
                         "lastEventSequence": self.v2_sequence, "runtimeAvailable": True,
                         "capabilities": {"streaming": "EXPERIMENTAL", "cancellation": True, "resume": True}})
        if p == "/api/v2/sessions/internal-fixture-session/messages":
            return send({"items": self.v2_messages[:1], "nextCursor": None})
        if p == "/api/v2/sessions/internal-fixture-session/turns" and req.method == "POST":
            client_request_id = body.get("clientRequestId")
            self.v2_turn_id = "fixture-turn"
            self.v2_messages.append({"id": "fixture-user-message", "role": "user", "content": body.get("text", ""), "state": "complete", "clientRequestId": client_request_id})
            self.v2_event("message.created", {"messageId": "fixture-user-message", "message": {"id": "fixture-user-message", "role": "user", "text": body.get("text", "")}}, turn_id=self.v2_turn_id)
            self.v2_event("turn.started", {"state": "running"}, turn_id=self.v2_turn_id)
            return send({"id": self.v2_turn_id, "turnId": self.v2_turn_id, "clientRequestId": client_request_id, "userMessageId": "fixture-user-message"}, 202)
        if p == "/api/v2/sessions/internal-fixture-session/permissions" and req.method == "GET":
            return send({"items": self.v2_permissions})
        permission_match = re.fullmatch(r"/api/v2/sessions/internal-fixture-session/permissions/([^/]+)", p)
        if permission_match and req.method == "POST":
            permission_id = permission_match.group(1)
            permission = next((item for item in self.v2_permissions if item.get("id") == permission_id), None)
            require(permission is not None, "Unknown permission fixture")
            require(not permission.get("resolved"), "Permission was submitted twice")
            if not body.get("cancel") and body.get("optionId") not in [option.get("optionId") for option in permission.get("options", [])]:
                return send({"error": "Invalid fixture permission option"}, 422)
            permission["resolved"] = True
            self.v2_event("permission.resolved", {"permissionId": permission_id}, turn_id=permission.get("turnId"))
            return send({"resolved": True})
        if p == "/api/capabilities":
            return send({"commands": []})  # Exercise the shipped command registry.
        if p == "/api/agents":
            return send({"providers": [{"providerId": "codex", "displayName": "Codex app-server",
                                         "protocol": "fixture", "version": "test", "status": "VERIFIED"}],
                         "instances": [], "runtime": {"configured": False, "sessions": []}})
        if p == "/api/connections":
            return send({"bind": "127.0.0.1:8787", "loopback": True, "secureOrigin": False,
                         "providers": [{"id": "loopback", "displayName": "Loopback", "status": "ready",
                                        "limitation": "Fixture private path"}]})
        if p == "/api/models":
            return send({"data": [
                {"id": "fixture-catalog", "model": "fixture-model", "displayName": "Fixture model",
                 "description": "Deterministic UI fixture", "isDefault": True,
                 "defaultReasoningEffort": "medium", "supportedReasoningEfforts": [
                     {"reasoningEffort": "medium", "description": "Default"},
                     {"reasoningEffort": "high", "description": "Careful"}]},
                {"id": "fixture-catalog-2", "model": "fixture-mini", "displayName": "Fixture mini",
                 "defaultReasoningEffort": "low", "supportedReasoningEfforts": [
                     {"reasoningEffort": "low", "description": "Fast"}]}]})
        if p == "/api/approvals":
            return send({"approvals": self.approvals})
        if p == "/api/productivity/preferences":
            return send({"pinnedSessions": [], "favoriteWorkspaces": []})
        if p == "/api/productivity/search":
            return send([])
        if p == "/api/telemetry":
            return send({"collectedAt": 1796342400, "native": {"usage": {}, "rateLimits": {}},
                         "analytics": {"coverage": {"partial": True}, "totals": {}, "daily": [],
                                       "byModel": [], "byWorkspace": []},
                         "host": {"codexDaemonConnected": True}})
        if p == "/api/productivity/prompts" or p == "/api/productivity/workflows" or p == "/api/productivity/executions":
            return send([])
        if p == "/api/productivity/agents":
            return send({"supported": False, "agents": [], "reason": "Fixture native hierarchy unavailable"})
        if p == "/api/host":
            return send({"hostId": "fixture-host", "hostName": "Fixture host", "secureOrigin": False})
        if p == "/api/auth/devices":
            return send({"devices": [{"id": "fixture-device", "name": "Fixture browser", "current": True,
                                      "createdAt": 1796342400, "lastSeen": 1796342400}], "limit": 8})
        if p == "/api/auth/security-events":
            return send({"events": []})
        if p == "/api/auth/push/status":
            return send({"supported": True, "secureOrigin": True, "vapid": {"configured": False},
                         "subscription": {"subscribed": False}, "preferences": {}})
        if p == "/api/auth/push/preferences":
            return send({"preferences": {}})
        match = re.fullmatch(r"/api/sessions/([^/]+)(/.*)", p)
        if match and match.group(1) in self.thread:
            t, action = match.groups()
            if action == "/history":
                return send({"error": "Fixture history unavailable"}, 503) if self.history_error else send(self.history[t])
            if action == "/approvals":
                return send({"approvals": [a for a in self.approvals if a["threadId"] == t]})
            if action == "/resume" and req.method == "POST":
                self.loaded[t] = True
                self.thread[t]["status"] = {"type": "idle"}
                return send({"thread": self.thread[t]})
            if action == "/settings" and req.method == "POST":
                self.thread[t].update({"model": body.get("model", "fixture-model"),
                                       "reasoningEffort": body.get("effort", "")})
                return send({"ok": True})
            if action == "/turns" and req.method == "POST":
                return send({"turn": {"id": "fixture-active-turn"}})
            if action in ("/turns/fixture-active-turn/steer", "/turns/fixture-active-turn/interrupt") and req.method == "POST":
                return send({"ok": True})
            if action == "/goal":
                return send({"goal": None})
            if action == "/changes":
                return send({"status": "?? fixture.txt", "diff": ""})
            if action == "/files":
                return send({"entries": [{"name": "fixture.txt", "type": "file"}]})
            if action == "/approvals/respond" and req.method == "POST":
                self.approvals = [a for a in self.approvals if a["requestId"] != body.get("requestId")]
                return send({"ok": True})
        self.unknown.append(f"{req.method} {p}")
        return send({"error": "Unimplemented test fixture endpoint"}, 501)


def home(page):
    page.goto(ORIGIN, wait_until="domcontentloaded")
    expect(page.locator(".app-shell")).to_be_visible(timeout=10000)


def open_session(page, name="UI test alpha"):
    page.locator(".session-row-card, .session-card-large").filter(has_text=name).first.click()
    expect(page.locator(".conversation-screen")).to_be_visible()
    expect(page.locator(".message-row, .error-banner, .conversation-empty").first).to_be_visible(timeout=10000)
    expect(page.locator(".loading-card")).to_have_count(0, timeout=10000)


def open_command(page, name):
    page.get_by_role("button", name="Commands", exact=True).click()
    expect(page.locator(".command-popover")).to_be_visible()
    page.locator(".command-item").filter(has=page.get_by_text("/" + name, exact=True)).click()
    expect(page.locator(".native-panel")).to_be_visible()


def wait_socket(page, fixture, thread=A):
    # Playwright's own wait pumps protocol events; avoid time.sleep here.
    for _ in range(50):
        if thread in fixture.sockets:
            return
        page.wait_for_timeout(100)
    raise AssertionError("Fixture WebSocket did not connect")


def geometry(page, selector=None):
    info = page.evaluate("""() => ({
        width: document.documentElement.clientWidth,
        scroll: document.documentElement.scrollWidth,
        height: window.visualViewport?.height || innerHeight
    })""")
    require(info["scroll"] <= info["width"] + 1, f"Document horizontal overflow: {info}")
    if selector:
        box = page.locator(selector).bounding_box()
        require(box is not None, f"{selector} is not visible")
        require(box["x"] >= -1 and box["x"] + box["width"] <= info["width"] + 1,
                f"{selector} exceeds viewport width: {box}")
        require(box["y"] >= -1 and box["y"] + box["height"] <= info["height"] + 1,
                f"{selector} is clipped vertically: {box}")


def scroll_info(page):
    return page.locator(".message-scroll").evaluate(
        "e => ({top:e.scrollTop,height:e.clientHeight,total:e.scrollHeight,gap:e.scrollHeight-e.scrollTop-e.clientHeight})")


def layout(page, f):
    home(page)
    geometry(page)
    open_session(page)
    expect(page.locator(".message-row.user")).to_have_count(12)
    geometry(page, ".composer")
    geometry(page, ".send-button")
    page.locator(".composer textarea").fill("Draft " + "x" * 500)
    geometry(page, ".composer")
    page.get_by_role("button", name="Commands", exact=True).click()
    geometry(page, ".command-popover")
    expect(page.get_by_role("button", name="Close commands")).to_be_visible()
    page.get_by_role("button", name="Close commands").click()
    expect(page.locator(".command-popover")).to_have_count(0)


def chronology(page, f):
    home(page)
    open_session(page)
    # WebKit can expose the final row count before asynchronous history text
    # updates have settled. Waiting for the exact sequence keeps this a strict
    # ordering assertion while avoiding an engine-specific rendering race.
    expected = [f"TURN_{i:02d}_USER" for i in range(1, 13)]
    bubbles = page.locator(".message-row.user .message-bubble")
    expect(bubbles).to_have_text(expected, use_inner_text=True)
    actual = [text.strip() for text in bubbles.all_inner_texts()]
    require(actual == expected, f"History is not oldest-to-newest: {actual}")
    roles = page.locator(".message-row").evaluate_all(
        "rows => rows.map(e => e.classList.contains('user') ? 'user' : 'assistant')")
    require(roles == ["user", "assistant"] * 12, "Items lost their within-turn ordering")


def latest(page, f):
    home(page)
    open_session(page)
    page.locator(".message-scroll").evaluate("e => { e.scrollTop = 0; e.dispatchEvent(new Event('scroll', {bubbles: true})); }")
    page.wait_for_timeout(100)
    expect(page.get_by_role("button", name="Latest", exact=True)).to_be_visible()
    page.get_by_role("button", name="Latest", exact=True).click()
    for _ in range(30):
        if scroll_info(page)["gap"] < 5:
            break
        page.wait_for_timeout(100)
    require(scroll_info(page)["gap"] < 5, "Latest did not scroll to the bottom")
    require("TURN_12_ANSWER" in page.locator(".message-row.assistant").last.inner_text(),
            "Latest lands at an old turn instead of the newest turn")


def scroll_preservation(page, f):
    home(page)
    open_session(page)
    wait_socket(page, f)
    page.locator(".message-scroll").evaluate("e => { e.scrollTop = 0; e.dispatchEvent(new Event('scroll', {bubbles: true})); }")
    page.wait_for_timeout(100)
    expect(page.get_by_role("button", name="Latest", exact=True)).to_be_visible()
    # Playwright may scroll an overlaid control into view while asserting it;
    # establish the user's reading position immediately before the live event.
    page.locator(".message-scroll").evaluate("e => { e.scrollTop = 0; e.dispatchEvent(new Event('scroll', {bubbles: true})); }")
    page.wait_for_timeout(100)
    f.event(A, "item/agentMessage/delta", {"threadId": A, "delta": "LIVE_SCROLL_MARKER"})
    expect(page.get_by_text("LIVE_SCROLL_MARKER", exact=True)).to_be_attached()
    page.wait_for_timeout(300)
    info = scroll_info(page)
    require(info["top"] < 20, f"Incoming delta stole the user's reading position: {info}")


def model(page, f):
    home(page)
    open_session(page)
    open_command(page, "model")
    expect(page.get_by_role("radio", name=re.compile("Fixture mini"))).to_be_visible()
    page.get_by_role("radio", name=re.compile("Fixture mini")).click()
    expect(page.locator(".reasoning-option").filter(has_text="High")).to_have_count(0)
    page.locator(".reasoning-option").filter(has_text=re.compile("^Low")).click()
    geometry(page, ".native-panel")
    page.get_by_role("button", name="Apply to future turns").click()
    expect(page.locator(".native-panel")).to_have_count(0)
    calls = f.posts("/settings")
    require(len(calls) == 1 and calls[0]["path"] == f"/api/sessions/{A}/settings"
            and calls[0]["body"] == {"model": "fixture-mini", "effort": "low"},
            f"Wrong model settings payload: {calls}")


def command_keyboard(page, f):
    home(page)
    open_session(page)
    page.get_by_role("button", name="Commands", exact=True).click()
    search = page.get_by_placeholder("Search commands")
    search.fill("daemon")
    expect(page.locator(".command-item").filter(has=page.get_by_text("/daemon", exact=True))).to_be_disabled()
    search.press("Escape")
    expect(page.locator(".command-popover")).to_have_count(0)
    require(not f.posts(), "Disabled command emitted a mutation")


def draft(page, f):
    home(page)
    open_session(page)
    editor = page.locator(".composer textarea")
    editor.fill("PRIVATE_DRAFT_A")
    page.locator(".back-button").click()
    open_session(page, "UI test beta")
    expect(page.locator(".composer textarea")).to_have_value("")
    page.locator(".composer textarea").fill("PRIVATE_DRAFT_B")
    page.reload(wait_until="domcontentloaded")
    expect(page.locator(".app-shell")).to_be_visible()
    open_session(page, "UI test alpha")
    expect(page.locator(".composer textarea")).to_have_value("PRIVATE_DRAFT_A")
    page.locator(".back-button").click()
    open_session(page, "UI test beta")
    expect(page.locator(".composer textarea")).to_have_value("PRIVATE_DRAFT_B")


def history_retry(page, f):
    f.history_error = True
    home(page)
    open_session(page)
    expect(page.get_by_text("Fixture history unavailable", exact=True)).to_be_visible()
    f.history_error = False
    page.locator(".error-banner").get_by_role("button", name="Retry").click()
    expect(page.locator(".message-row.user")).to_have_count(12)
    expect(page.locator(".error-banner")).to_have_count(0)


def context_usage(page, f):
    home(page)
    open_session(page)
    wait_socket(page, f)
    meter = page.locator(".context-meter")
    expect(meter).to_contain_text("Native context usage unavailable")
    f.event(A, "thread/tokenUsage/updated", {
        "threadId": A, "tokenUsage": {"modelContextWindow": 10000,
                                    "last": {"totalTokens": 2500},
                                    "total": {"totalTokens": 4500}}})
    expect(meter).to_contain_text("last turn")
    # The fixture has no authoritative contextUsed value. Do not equate total
    # historical billing tokens or last-turn tokens with exact context occupancy.
    require(not re.search(r"\b0%", meter.inner_text()),
            "Unknown context occupancy is rendered as a misleading 0%")


def send_stream(page, f):
    home(page)
    open_session(page)
    wait_socket(page, f)
    page.locator(".composer textarea").fill("FIXTURE_NEW_PROMPT")
    page.locator(".send-button").click()
    expect(page.get_by_placeholder(re.compile("Steer the active turn"))).to_be_visible()
    require(len(f.posts("/turns")) == 1 and f.posts("/turns")[0]["body"]["text"] == "FIXTURE_NEW_PROMPT",
            "Submission did not dispatch exactly once")
    f.event(A, "item/agentMessage/delta", {"threadId": A, "delta": "LIVE_PART_ONE"})
    expect(page.get_by_text("LIVE_PART_ONE", exact=True)).to_be_visible()
    f.event(A, "item/agentMessage/delta", {"threadId": A, "delta": "_TWO"})
    expect(page.get_by_text("LIVE_PART_ONE_TWO", exact=True)).to_be_visible()
    f.history[A].insert(0, {"turn": {"id": "fixture-active-turn", "items": [
        {"type": "userMessage", "text": "FIXTURE_NEW_PROMPT"},
        {"type": "agentMessage", "text": "LIVE_PART_ONE_TWO"}]}})
    f.event(A, "turn/completed", {"threadId": A, "turn": {"id": "fixture-active-turn"}})
    expect(page.get_by_placeholder(re.compile("Ask Codex anything"))).to_be_visible()
    expect(page.get_by_text("LIVE_PART_ONE_TWO", exact=True)).to_have_count(1)
    expect(page.get_by_text("FIXTURE_NEW_PROMPT", exact=True)).to_have_count(1)


def steer_interrupt(page, f):
    home(page)
    open_session(page)
    wait_socket(page, f)
    page.locator(".composer textarea").fill("FIXTURE_START")
    page.locator(".send-button").click()
    expect(page.get_by_placeholder(re.compile("Steer the active turn"))).to_be_visible()
    page.locator(".composer textarea").fill("FIXTURE_STEER")
    page.locator(".send-button").click()
    expect(page.locator(".composer textarea")).to_have_value("")
    calls = f.posts("/steer")
    require(len(calls) == 1 and calls[0]["path"] == f"/api/sessions/{A}/turns/fixture-active-turn/steer"
            and calls[0]["body"] == {"text": "FIXTURE_STEER"}, "Steer did not target exact turn")
    page.get_by_role("button", name="Interrupt", exact=True).click()
    for _ in range(30):
        if f.posts("/interrupt"):
            break
        page.wait_for_timeout(100)
    require(len(f.posts("/interrupt")) == 1
            and f.posts("/interrupt")[0]["path"] == f"/api/sessions/{A}/turns/fixture-active-turn/interrupt",
            "Interrupt did not target exact turn")
    f.event(A, "turn/interrupted", {"threadId": A, "turn": {"id": "fixture-active-turn"}})
    expect(page.get_by_placeholder(re.compile("Ask Codex anything"))).to_be_visible()


def stored_resume(page, f):
    home(page)
    open_session(page, "UI test stored")
    expect(page.locator(".composer textarea")).to_have_count(0)
    expect(page.get_by_text("STORED_01_USER", exact=True)).to_be_visible()
    require(not f.posts(), "Stored history resumed without consent")
    page.get_by_role("button", name="Resume exact session").click()
    expect(page.locator(".composer textarea")).to_be_visible()
    require(len(f.posts("/resume")) == 1 and f.posts("/resume")[0]["path"] == f"/api/sessions/{STORED}/resume",
            "Resume did not target exact stored thread")
    require(not f.posts("/turns"), "Resume implicitly started a turn")


def pairing(page, f):
    f.paired = False
    page.goto(ORIGIN, wait_until="domcontentloaded")
    field = page.get_by_label("Device pairing code")
    expect(field).to_be_visible()
    expect(page.get_by_role("button", name="Connect this device")).to_be_disabled()
    field.fill("wrong")
    page.get_by_role("button", name="Connect this device").click()
    expect(page.get_by_text("Invalid fixture pairing code")).to_be_visible()
    field.fill("fixture-code")
    page.get_by_role("button", name="Connect this device").click()
    expect(page.locator(".app-shell")).to_be_visible()
    require(len(f.posts("/auth/pair")) == 2, "Pairing request count mismatch")


def attachment(page, f):
    home(page)
    open_session(page)
    page.locator("input[type=file]").set_input_files({
        "name": "fixture.txt", "mimeType": "text/plain", "buffer": b"synthetic only"})
    expect(page.locator(".attachment-chip")).to_contain_text("fixture.txt")
    page.get_by_role("button", name="Remove fixture.txt").click()
    expect(page.locator(".attachment-chip")).to_have_count(0)
    page.locator("input[type=file]").set_input_files({
        "name": "fixture.exe", "mimeType": "application/octet-stream", "buffer": b"synthetic only"})
    expect(page.locator(".error-banner")).to_be_visible()
    expect(page.locator(".attachment-chip")).to_have_count(0)
    require(not f.posts("/turns"), "Attachment selection dispatched without consent")


def queue(page, f):
    home(page)
    open_session(page)
    open_command(page, "queue")
    page.get_by_placeholder(re.compile("Add a task to this session")).fill("QUEUE_FIXTURE")
    page.get_by_role("button", name="Add to queue").click()
    expect(page.locator(".queue-item")).to_contain_text("QUEUE_FIXTURE")
    require(not f.posts("/turns"), "Queue dispatched automatically")
    page.reload(wait_until="domcontentloaded")
    expect(page.locator(".app-shell")).to_be_visible()
    open_session(page)
    open_command(page, "queue")
    expect(page.locator(".queue-item")).to_contain_text("QUEUE_FIXTURE")
    page.get_by_role("button", name="Run once").click()
    expect(page.locator(".queue-item")).to_have_count(0)
    require(len(f.posts("/turns")) == 1 and f.posts("/turns")[0]["body"]["text"] == "QUEUE_FIXTURE",
            "Manual queue dispatch mismatch")


def approval_readonly(page, f):
    f.approvals = [{"requestId": "fixture-approval", "nativeMethod": "item/permissions/requestApproval",
                    "threadId": A, "turnId": "fixture-active-turn", "respondable": False,
                    "availableDecisions": ["accept"], "reason": "Fixture foreign approval"}]
    home(page)
    open_session(page)
    expect(page.locator(".approval-card")).to_contain_text("owning Codex client")
    expect(page.get_by_role("button", name="Approve once")).to_have_count(0)
    require(not f.posts("/approvals/respond"), "Foreign approval was answered")


def nav(page, f):
    home(page)
    mobile = page.viewport_size["width"] < 768
    names = ("Projects", "Agents", "Activity", "More", "Home") if mobile else ("Projects", "Agents", "Activity", "Usage", "More", "Home")
    for name in names:
        page.get_by_role("button", name=re.compile(r"^" + name + r"\b")).filter(visible=True).first.click()
        expect(page.locator(".screen")).to_be_visible()
        if name == "Agents":
            expect(page.locator(".topbar-title")).to_contain_text("Agents")
        if name == "Usage":
            expect(page.locator(".topbar-title")).to_contain_text("Usage")
            expect(page.get_by_text("Know the shape of the work.")).to_be_visible()
        geometry(page)
    if mobile:
        page.get_by_role("button", name=re.compile(r"^More\b")).filter(visible=True).first.click()
        expect(page.get_by_test_id("more-root")).to_be_visible()
        page.get_by_role("button", name=re.compile(r"^Usage\b")).click()
        expect(page.get_by_text("Know the shape of the work.")).to_be_visible()
        geometry(page)
    require(not f.posts(), "Read-only navigation emitted mutations")


def agent_connectivity_surfaces(page, f):
    home(page)
    page.locator('[data-testid="more-primary-nav"]:visible, [data-testid="more-primary-mobile"]:visible').first.click()
    expect(page.get_by_test_id("more-root")).to_be_visible()
    page.get_by_role("button", name=re.compile(r"Agent monitor")).click()
    expect(page.get_by_text("Managed ACP runtime is not configured")).to_be_visible()
    geometry(page)
    page.get_by_test_id("more-back").click()
    expect(page.get_by_test_id("more-root")).to_be_visible()
    page.get_by_role("button", name=re.compile(r"Connectivity")).click()
    expect(page.get_by_text("Private by default.")).to_be_visible()
    expect(page.get_by_text("Loopback")).to_be_visible()
    require(not f.posts(), "Agent/connectivity read-only surfaces emitted mutations")


def unified_new_session(page, f):
    home(page)
    page.get_by_role("button", name="New session", exact=True).first.click()
    expect(page.get_by_role("dialog", name="Choose an agent and workspace")).to_be_visible()
    page.get_by_label("Agent instance").select_option("fixture-acp")
    page.locator("#cwd").select_option(WORKSPACE)
    page.get_by_role("button", name="Create session", exact=True).click()
    expect(page.locator(".conversation-screen")).to_be_visible()
    expect(page.get_by_text("Fixture ACP session")).to_be_visible()
    created = f.posts("/api/v2/sessions")
    require(len(created) == 1 and created[0]["body"]["instanceId"] == "fixture-acp",
            f"Managed session was not created through v2: {created}")


def create_unified(page, f):
    home(page)
    page.get_by_role("button", name="New session", exact=True).first.click()
    expect(page.get_by_role("dialog", name="Choose an agent and workspace")).to_be_visible()
    page.get_by_label("Agent instance").select_option("fixture-acp")
    page.locator("#cwd").select_option(WORKSPACE)
    page.get_by_role("button", name="Create session", exact=True).click()
    expect(page.locator(".conversation-screen")).to_be_visible()
    page.wait_for_timeout(200)
    require(f.v2_socket is not None, "Unified conversation did not open its event stream")


def unified_rendering_and_permissions(page, f):
    f.v2_messages = [{"id": "fixture-assistant", "role": "assistant",
                      "content": "# Fixture response\n\n- safe list\n- `/very/long/path`\n\n| key | value |\n| --- | --- |\n| one | two |\n\n```rust\nfn main() {}\n```"}]
    f.v2_permissions = [{"id": "fixture-permission", "turnId": "fixture-turn",
                         "agent": "Fixture ACP", "action": "Run fixture command",
                         "expiresAt": 4102444800,
                         "options": [{"optionId": "allow-once", "label": "Allow once"},
                                     {"optionId": "deny", "label": "Deny"}]}]
    create_unified(page, f)
    expect(page.get_by_role("heading", name="Fixture response")).to_be_visible()
    expect(page.locator(".message-bubble table")).to_be_visible()
    expect(page.locator(".code-block code.language-rust")).to_contain_text("fn main")
    expect(page.get_by_role("article", name="Agent permission request")).to_contain_text("Run fixture command")
    page.get_by_role("button", name="Allow once").click()
    expect(page.locator(".approval-card")).to_have_count(0)
    require(len(f.posts("/permissions/fixture-permission")) == 1,
            "Permission decision was not sent exactly once")


def unified_event_reconciliation(page, f):
    create_unified(page, f)
    editor = page.get_by_label("Message agent")
    editor.fill("fixture prompt")
    page.locator(".send-button").click()
    require(len(f.posts("/api/v2/sessions/internal-fixture-session/turns")) == 1,
            "Prompt was not accepted exactly once")
    f.v2_event("message.delta", {"messageId": "fixture-assistant", "text": "streamed once"}, sequence=50, turn_id="fixture-turn")
    f.v2_event("message.delta", {"messageId": "fixture-assistant", "text": "streamed once"}, sequence=50, turn_id="fixture-turn")
    f.v2_event("message.completed", {"messageId": "fixture-assistant"}, sequence=51, turn_id="fixture-turn")
    expect(page.locator('[data-message-id="fixture-assistant"]')).to_have_count(1)
    expect(page.locator('[data-message-id="fixture-assistant"]')).to_contain_text("streamed once")
    require(page.locator('[data-message-id="fixture-assistant"] >> text=streamed once').count() == 1,
            "Duplicate normalized event duplicated assistant text")


def unified_catalog_pagination(page, f):
    home(page)
    page.wait_for_timeout(300)
    require(f.v2_catalog_pages >= 2, "Unified catalog stopped after its first cursor page")
    require(not f.unknown, f"Unexpected catalog fixture endpoints: {f.unknown}")


def focus_touch(page, f):
    home(page)
    open_session(page)
    editor = page.locator(".composer textarea")
    editor.focus()
    page.wait_for_timeout(150)
    expect(editor).to_be_focused()
    # Mobile usability target; not a claim of full WCAG compliance.
    for name in (".send-button", ".back-button", ".conversation-actions .icon-button"):
        box = page.locator(name).first.bounding_box()
        require(box and min(box["width"], box["height"]) >= 24,
                f"Interactive target is smaller than 24 CSS px: {name} {box}")


CASES = {
    "layout": layout, "chronology": chronology, "latest": latest,
    "scroll-preservation": scroll_preservation, "model": model,
    "command-keyboard": command_keyboard, "draft": draft, "history-retry": history_retry,
    "context-usage": context_usage, "send-stream": send_stream,
    "steer-interrupt": steer_interrupt, "stored-resume": stored_resume, "pairing": pairing,
    "attachment": attachment, "queue": queue, "approval-readonly": approval_readonly,
    "navigation": nav, "focus-touch": focus_touch,
    "agent-connectivity": agent_connectivity_surfaces,
    "unified-new-session": unified_new_session,
    "unified-rendering-permissions": unified_rendering_and_permissions,
    "unified-event-reconciliation": unified_event_reconciliation,
    "unified-catalog-pagination": unified_catalog_pagination,
}


def run(args, dist, digest):
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=True)
    results = []
    with sync_playwright() as pw:
        for engine in args.browser:
            browser_type = getattr(pw, engine)
            opts = {"headless": not args.headed}
            if engine == "chromium" and args.chromium:
                opts["executable_path"] = args.chromium
            try:
                browser = browser_type.launch(**opts)
            except Exception as error:
                results.append({"id": f"{engine}:startup", "status": "BLOCKED", "error": str(error)})
                continue
            try:
                for view, width, height, mobile in VIEWPORTS:
                    if args.viewport and view not in args.viewport:
                        continue
                    for name, case in CASES.items():
                        if args.case and name not in args.case:
                            continue
                        # Run full interactions on representative iPhone and desktop.
                        # Layout and keyboard/focus cases cover every viewport.
                        if not args.all_viewports and not args.viewport and name not in ("layout", "focus-touch") and view not in ("iphone-390", "desktop"):
                            continue
                        ident = f"{engine}:{view}:{name}"
                        row = {"id": ident, "browser": engine, "browserVersion": browser.version,
                               "viewport": [width, height], "status": "FAIL"}
                        start = time.monotonic()
                        context = None
                        page = None
                        errors = []
                        fixture = Fixture(dist)
                        try:
                            options = {"viewport": {"width": width, "height": height},
                                       "has_touch": mobile, "device_scale_factor": 1,
                                       "service_workers": "block", "locale": "en-US",
                                       "reduced_motion": "reduce"}
                            if engine != "firefox":
                                options["is_mobile"] = mobile
                            context = browser.new_context(**options)
                            if args.theme:
                                context.add_init_script(f"localStorage.setItem('codexpilot-theme', {json.dumps(args.theme)});")
                            context.set_default_timeout(6000)
                            context.route("**/*", fixture.route)
                            context.route_web_socket("**/*", fixture.ws)
                            page = context.new_page()
                            page.on("pageerror", lambda error: errors.append(str(error)))
                            case(page, fixture)
                            page.wait_for_timeout(100)
                            require(not errors, f"Uncaught browser errors: {errors}")
                            require(not fixture.unknown, f"Fixture coverage missing: {fixture.unknown}")
                            row["status"] = "PASS"
                        except Exception as error:
                            row["error"] = str(error)
                            row["traceback"] = traceback.format_exc(limit=5)
                        finally:
                            if page and (row["status"] != "PASS" or args.screenshots):
                                try:
                                    path = output / (ident.replace(":", "-") + ".png")
                                    page.screenshot(path=str(path), timeout=5000, animations="disabled")
                                    row["screenshot"] = path.name
                                except Exception as error:
                                    row["screenshotError"] = str(error)
                            row["pageErrors"] = errors
                            row["unhandledFixtureEndpoints"] = fixture.unknown
                            row["durationMs"] = round((time.monotonic() - start) * 1000)
                            if context:
                                context.close()
                            results.append(row)
                            detail = f" — {row['error']}" if row.get("error") else ""
                            print(f"{row['status']:7} {ident}{detail}", flush=True)
            finally:
                browser.close()
    counts = {s: sum(r["status"] == s for r in results) for s in ("PASS", "FAIL", "BLOCKED")}
    report = {"generatedAt": datetime.now(timezone.utc).isoformat(),
              "evidenceLayer": "real-built-frontend-with-deterministic-API-and-WebSocket-fixtures",
              "artifactSha256": digest, "frontendSha256": tree_digest(dist),
              "counts": counts, "tests": results,
              "limitations": ["Not real native Codex or packaged backend acceptance",
                              "No physical iPhone, actual keyboard, push or service-worker acceptance",
                              "Screenshots are evidence, not approved visual golden comparisons"]}
    (output / "report.json").write_text(json.dumps(report, indent=2) + "\n")
    lines = ["# UI behavior regression", "", f"Counts: {counts}", "",
             "| Test | Result |", "| --- | --- |"]
    lines.extend(f"| {r['id']} | {r['status']} |" for r in results)
    (output / "report.md").write_text("\n".join(lines) + "\n")
    print(json.dumps(counts), flush=True)
    return 0 if results and counts["PASS"] == len(results) else 1


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("--artifact", type=Path)
    source.add_argument("--dist", type=Path)
    parser.add_argument("--sha256", default=PUBLISHED_SHA)
    parser.add_argument("--browser", choices=("chromium", "webkit", "firefox"), action="append")
    parser.add_argument("--chromium", help="Optional installed Chromium executable path")
    parser.add_argument("--viewport", choices=[v[0] for v in VIEWPORTS], action="append")
    parser.add_argument("--case", choices=CASES, action="append")
    parser.add_argument("--all-viewports", action="store_true")
    parser.add_argument("--screenshots", action="store_true")
    parser.add_argument("--theme", choices=("dark", "light"), help="Set the application theme before loading the fixture")
    parser.add_argument("--headed", action="store_true")
    parser.add_argument("--output", type=Path, default=Path("ui-behavior-results"))
    args = parser.parse_args()
    args.browser = args.browser or ["chromium"]
    with tempfile.TemporaryDirectory(prefix="codexpilot-ui-") as tmp:
        digest = None
        if args.artifact:
            dist = Path(tmp) / "dist"
            dist.mkdir()
            digest = extract_dist(args.artifact, args.sha256, dist)
        else:
            dist = args.dist.resolve()
            require((dist / "index.html").is_file(), "--dist must contain built index.html")
        return run(args, dist, digest)


if __name__ == "__main__":
    sys.exit(main())
