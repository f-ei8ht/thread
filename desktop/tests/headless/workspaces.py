"""Run from desktop/ on an isolated Linux D-Bus session against a disposable backend."""
import json
import os
from pathlib import Path
import subprocess
from urllib.error import HTTPError
from urllib.request import Request, urlopen
from uuid import uuid4

origin = os.environ["THREAD_BACKEND_URL"]
password = "phase09-fake-desktop-password"


def api(path, body=None, token=None, method=None):
    headers = {"Content-Type": "application/json"}
    if token:
        headers["Authorization"] = f"Bearer {token}"
    request = Request(origin + "/api/v1/" + path, json.dumps(body).encode() if body is not None else None,
                      headers, method=method)
    try:
        response = urlopen(request, timeout=7)
    except HTTPError as error:
        response = error
    with response:
        body = response.read()
        return response.status, json.loads(body) if body else None


def account(label):
    email = f"{'-'.join(label.lower().split())}-{uuid4().hex[:12]}@example.test"
    assert api("auth/register", {"email": email, "password": password, "display_name": label})[0] == 201
    status, signed_in = api("auth/token", {"email": email, "password": password})
    assert status == 200
    return email, signed_in["token"], signed_in["user"]["id"]


def tap(t, key):
    return {"t": t, "type": "tap", "key": key}


def fill(t, key, value):
    return [tap(t, key), {"t": t + 0.1, "type": "paste", "text": value}]


def login(email):
    return [tap(0.2, "auth/login"), *fill(0.5, "auth/email", email), *fill(0.8, "auth/password", password),
            tap(1.1, "auth/submit"), tap(2.2, "auth/memory")]


def capture(name, events, end):
    stem = Path(f"target/phase09-{name}")
    script = stem.with_suffix(".script.json")
    script.write_text(json.dumps(events))
    tree = stem.with_suffix(".json")
    subprocess.run(["target/debug/thread-desktop", "--realtime", "--settle", "--size", "620x560",
                    "--script", str(script), "--at", str(end), "--tree", str(tree),
                    "--snap", str(stem.with_suffix(".png"))], check=True, timeout=25)
    document = json.loads(tree.read_text())
    assert not document.get("warnings"), document.get("warnings")
    return str(document["accessibility"])


email_a, a, uid_a = account("Workspace Owner")
email_b, b, uid_b = account("Workspace Admin")
empty = capture("empty", login(email_a), 3.1)
assert "No workspaces on this page" in empty and "workspace/create" in empty

created = capture("created", [*login(email_a), tap(2.8, "workspace/create"),
                              *fill(3.05, "workspace/name", "Engineering"),
                              *fill(3.35, "workspace/description", "Shared development projects"),
                              tap(3.7, "workspace/save")], 4.7)
assert "Engineering" in created and "workspace/members" in created
status, body = api("workspaces", token=a)
assert status == 200 and len(body["workspaces"]) == 1
wid = body["workspaces"][0]["id"]
assert body["workspaces"][0]["role"] == "owner"
assert api("workspaces", {"name": "Personal", "description": "My personal projects"}, a)[0] == 201

overview = capture("overview", login(email_a), 3.1)
assert all(label in overview for label in ("Your workspaces", "Engineering", "Personal"))
open_workspace = tap(2.8, f"workspace/switch/{wid}")
settings = capture("settings", [*login(email_a), open_workspace, tap(3.5, "workspace/settings"),
                                *fill(4.1, "workspace/description", " and planning"), tap(4.5, "workspace/save")], 5.4)
assert "Workspace settings" in settings and "workspace/delete" in settings
assert api(f"workspaces/{wid}", token=a)[1]["description"] != "Shared development projects"

invited = capture("pending", [*login(email_a), open_workspace, tap(3.4, "workspace/members"),
                              tap(4.1, "workspace/new-invite"), *fill(4.4, "workspace/invite-email", email_b),
                              tap(4.7, "workspace/choose-admin"), tap(5, "workspace/send-invite")], 6)
assert "Pending invitations" in invited and "Workspace Admin" in invited
status, body = api("users/me/invitations", token=b)
assert status == 200 and len(body["invitations"]) == 1
invitation = body["invitations"][0]["id"]
invitations = capture("invitations", [*login(email_b), tap(2.8, "nav/invitations")], 3.6)
assert f"workspace/accept/{invitation}" in invitations and "Engineering" in invitations
accepted = capture("accepted", [*login(email_b), tap(2.8, "nav/invitations"),
                                tap(3.5, f"workspace/accept/{invitation}"), open_workspace | {"t": 4.2},
                                tap(4.8, "workspace/members")], 5.7)
assert "Workspace Owner" in accepted and "Workspace Admin" in accepted
assert "workspace/transfer/" not in accepted and f"workspace/remove/{uid_a}" not in accepted
members = capture("members", [*login(email_a), open_workspace, tap(3.5, "workspace/members")], 4.3)
assert f"workspace/transfer/{uid_b}" in members and f"workspace/remove/{uid_b}" in members
transferred = capture("transferred", [*login(email_a), open_workspace, tap(3.5, "workspace/members"),
                                       tap(4.2, f"workspace/transfer/{uid_b}"), tap(4.6, "workspace/confirm")], 5.5)
assert "workspace/transfer/" not in transferred
assert api(f"workspaces/{wid}", token=a)[1]["role"] == "admin"
assert api(f"workspaces/{wid}", token=b)[1]["role"] == "owner"
confirmation = capture("delete-confirmation", [*login(email_b), open_workspace, tap(3.5, "workspace/settings"),
                                              tap(4.2, "workspace/delete")], 4.7)
assert "workspace/confirm" in confirmation and api(f"workspaces/{wid}", token=a)[0] == 200
removed = capture("deleted", [*login(email_b), open_workspace, tap(3.5, "workspace/settings"),
                              tap(4.2, "workspace/delete"), tap(4.6, "workspace/confirm")], 5.5)
assert "Your workspaces" in removed and api(f"workspaces/{wid}", token=a)[0] == 404
print("Phase 09 Rune workspace flows passed")
