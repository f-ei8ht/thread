"""Exercise real board screens from desktop/ on an isolated Linux D-Bus session."""
import json
import os
from pathlib import Path
import subprocess
from urllib.error import HTTPError
from urllib.request import Request, urlopen
from uuid import uuid4

origin = os.environ["THREAD_BACKEND_URL"]
password = "phase10-fake-desktop-password"


def api(path, body=None, token=None, method=None):
    headers = {"Content-Type": "application/json"}
    if token:
        headers["Authorization"] = f"Bearer {token}"
    req = Request(origin + "/api/v1/" + path, json.dumps(body).encode() if body is not None else None,
                  headers, method=method)
    try:
        response = urlopen(req, timeout=7)
    except HTTPError as error:
        response = error
    with response:
        body = response.read()
        return response.status, json.loads(body) if body else None


def account(label):
    email = f"{'-'.join(label.lower().split())}-{uuid4().hex[:10]}@example.test"
    assert api("auth/register", {"email": email, "password": password, "display_name": label})[0] == 201
    status, data = api("auth/token", {"email": email, "password": password})
    assert status == 200
    return email, data["token"], data["user"]["id"]


def tap(t, key):
    return {"t": t, "type": "tap", "key": key}


def paste(t, key, text):
    return [tap(t, key), {"t": t + 0.1, "type": "paste", "text": text}]


def login(email):
    return [tap(0.2, "auth/login"), *paste(0.5, "auth/email", email), *paste(0.8, "auth/password", password),
            tap(1.1, "auth/submit"), tap(2.2, "auth/memory")]


def capture(name, events, end):
    stem = Path(f"target/phase10-{name}")
    script = stem.with_suffix(".script.json")
    script.write_text(json.dumps(events))
    tree = stem.with_suffix(".json")
    subprocess.run(["target/debug/thread-desktop", "--realtime", "--settle", "--size", "620x560",
                    "--script", str(script), "--at", str(end), "--tree", str(tree),
                    "--snap", str(stem.with_suffix(".png"))], check=True, timeout=30)
    document = json.loads(tree.read_text())
    assert not document.get("warnings"), document.get("warnings")
    return str(document["accessibility"])


email_a, a, _ = account("Board Owner")
email_b, b, uid_b = account("Board Collaborator")
status, workspace = api("workspaces", {"name": "Engineering"}, a)
assert status == 201
wid = workspace["id"]
path = f"workspaces/{wid}"
assert api(path + "/invitations", {"email": email_b, "role": "member"}, a)[0] == 202
invitation = api("users/me/invitations", token=b)[1]["invitations"][0]["id"]
assert api(f"invitations/{invitation}/accept", token=b, method="POST")[0] == 204
open_workspace = tap(2.85, f"workspace/switch/{wid}")
create = tap(3.6, "boards/create")
form = capture("create-board", [*login(email_a), open_workspace, create], 4.2)
assert "Only explicit board members" in form and "board/color/Violet" in form
created = capture("created", [*login(email_a), open_workspace, create,
                              *paste(4.1, "board/name", "Backend"), *paste(4.42, "board/description", "Services and migrations"),
                              tap(4.8, "board/color/Violet"), tap(5.1, "board/save")], 6.3)
assert "Your board is ready" in created and "Backend" in created
status, records = api(path + "/boards", token=a)
assert status == 200 and len(records["boards"]) == 1
board = records["boards"][0]
bid = board["id"]
resource = f"boards/{bid}"
assert board["visibility"] == "private" and board["background_color"] == "violet"
assert api(resource, token=b)[0] == 404
assert api(path + "/boards", {"name": "Roadmap", "visibility": "workspace", "background_color": "blue"}, a)[0] == 201

open_board = tap(3.6, f"board/open/{bid}")
canvas = capture("board-canvas", [*login(email_a), open_workspace, open_board, tap(4.35, f"board/star/{bid}")], 5.45)
assert f"board/starred/{bid}" in canvas and "Your board is ready" in canvas
assert not api("users/me/starred-boards", token=b)[1]["boards"]
overview = capture("board-overview", [*login(email_a), open_workspace], 3.65)
assert all(label in overview for label in ("Starred here", "Backend", "Roadmap", "Create board"))

settings = capture("board-settings", [*login(email_a), open_workspace, open_board, tap(4.35, "board/settings"),
                                      tap(5.1, "board/workspace-visible"), tap(5.4, "board/color/Green"),
                                      tap(5.7, "board/save")], 6.6)
assert "Board settings" in settings and "Background: Green" in settings
assert api(resource, token=b)[1]["board_role"] is None

members = capture("board-members", [*login(email_a), open_workspace, open_board, tap(4.35, "board/members"),
                                    tap(5.05, "board/add-member"), tap(5.75, f"board/add/member/{uid_b}")], 6.7)
assert "Explicit board members" in members and "Board Collaborator" in members
assert f"board/remove/{uid_b}" in members
viewer = capture("board-member-view", [*login(email_b), open_workspace, open_board], 4.5)
assert "Your board is ready" in viewer and "board/settings" not in viewer

archived = capture("archived-boards", [*login(email_a), open_workspace, open_board, tap(4.35, "board/settings"),
                                       tap(5.05, f"board/archive/{bid}"), tap(5.5, "board/confirm"),
                                       tap(6.2, "board/back-boards")], 7.1)
assert "Archived boards" in archived and "Backend" in archived
assert all(item["id"] != bid for item in api(path + "/boards", token=a)[1]["boards"])
assert not api("users/me/starred-boards", token=a)[1]["boards"]
assert api(resource + "/restore", token=a, method="POST")[0] == 204
assert api(resource + f"/members/{uid_b}", {"role": "admin"}, a, "PATCH")[0] == 204
assert api(resource + "/archive", token=b, method="POST")[0] == 204

archived_nav = [*login(email_b), open_workspace, tap(3.6, "boards/archived"), tap(4.35, f"board/open/{bid}"),
                tap(5.05, "board/settings")]
restored = capture("restored-board", [*archived_nav, tap(5.75, f"board/restore/{bid}"), tap(6.1, "board/confirm")], 7.2)
assert "Archived · Read-only" not in restored and f"board/archive/{bid}" in restored
assert api(resource + "/archive", token=a, method="POST")[0] == 204
confirm = capture("delete-confirmation", [*archived_nav, tap(5.75, f"board/delete/{bid}")], 6.25)
assert "Permanently delete this archived board?" in confirm and api(resource, token=a)[0] == 200
removed = capture("deleted-board", [*archived_nav, tap(5.75, f"board/delete/{bid}"), tap(6.15, "board/confirm")], 7.2)
assert "No archived boards" in removed and api(resource, token=a)[0] == 404
assert not api("users/me/starred-boards", token=a)[1]["boards"]
print("Phase 10 Rune board flows passed")
