"""Run against a disposable live Thread backend with an unused origin."""
import json
import os
from pathlib import Path
import subprocess
from urllib.error import HTTPError
from urllib.request import Request, urlopen
from uuid import uuid4

origin = os.environ["THREAD_BACKEND_URL"]
keyring = os.environ.get("THREAD_PHASE08_KEYRING") == "1"
email = f"phase08-{uuid4()}@example.test"
other_email = f"phase08-{uuid4()}@example.test"
old = "phase08-fixture-original-password"
new = "phase08-fixture-replacement-password"


def api(path, data=None, token=None):
    headers = {"Content-Type": "application/json"}
    if token:
        headers["Authorization"] = f"Bearer {token}"
    req = Request(origin + "/api/v1/" + path, json.dumps(data).encode() if data else None, headers)
    try:
        response = urlopen(req, timeout=5)
    except HTTPError as error:
        response = error
    with response:
        return response.status, json.load(response)


def tap(t, key):
    return {"t": t, "type": "tap", "key": key}


def enter(t, key, value):
    return [tap(t, key), {"t": t + 0.1, "type": "paste", "text": value}]


def sign_in(password):
    start = [] if keyring else [tap(0.2, "auth/login")]
    finish = [] if keyring else [tap(2, "auth/memory")]
    return [*start, *enter(0.5, "auth/email", email),
            *enter(0.8, "auth/password", password), tap(1.1, "auth/submit"), *finish]


def capture(name, events, end):
    stem = Path(f"target/phase08-{name}")
    script = stem.with_suffix(".script.json")
    tree = stem.with_suffix(".json")
    script.write_text(json.dumps(events))
    subprocess.run(["target/debug/thread-desktop", "--realtime", "--settle", "--size", "620x560",
                    "--script", str(script), "--at", str(end), "--tree", str(tree),
                    "--snap", str(stem.with_suffix(".png"))], check=True, timeout=20)
    doc = json.loads(tree.read_text())
    assert not doc.get("warnings"), doc.get("warnings")
    return doc["accessibility"]


for address in (email, other_email):
    assert api("auth/register", {"email": address, "password": old, "display_name": "Fixture User"})[0] == 201
status, own = api("auth/token", {"email": email, "password": old})
assert status == 200
status, other = api("auth/token", {"email": other_email, "password": old})
assert status == 200

profile = capture("profile", [*sign_in(old), tap(2.4, "nav/settings"),
                              *enter(3, "profile/display-name", " Updated"), tap(3.4, "profile/save")], 4.2)
status, record = api("users/me", token=own["token"])
assert status == 200 and "Updated" in record["display_name"]
assert str(profile).count(record["display_name"]) >= 2 and "Profile saved." in str(profile)

restart = [] if keyring else sign_in(old)
security = capture("security", [*restart, tap(2.4, "nav/security")], 3)
assert "Confirm new password" in str(security) and record["display_name"] in str(security)

result = capture("changed", [*restart, tap(2.4, "nav/security"),
                             *enter(2.7, "security/current", old), *enter(3, "security/new", new),
                             *enter(3.3, "security/confirm", new), tap(3.6, "security/change"),
                             tap(3.9, "confirm/yes")], 5)
assert "Password changed. Sign in with your new password." in str(result)
assert api("users/me", token=own["token"])[0] == 401
assert api("users/me", token=other["token"])[0] == 200
assert api("auth/token", {"email": email, "password": old})[0] == 401
status, signed_in = api("auth/token", {"email": email, "password": new})
assert status == 200 and signed_in["user"]["display_name"] == record["display_name"]
if keyring:
    after = capture("after-restart", [], 0.3)
    assert "auth/email" in str(after) and "nav/security" not in str(after)
    assert "Session ended" not in str(after), "Restart fell back to revoked-credential handling"
print("Phase 08 headless profile and password flows passed")
