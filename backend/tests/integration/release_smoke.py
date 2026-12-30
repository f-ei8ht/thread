import base64
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime, timedelta
from email.utils import parsedate_to_datetime
import hashlib
import json
import os
import signal
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request
import uuid

from board_smoke import exercise as exercise_boards
from workspace_smoke import exercise as exercise_workspaces

port = os.environ.get("PORT", "8080")
base = f"http://127.0.0.1:{port}"
password = "smoke-private-password-fixture"
origin = "https://thread.example.test"


def request(path, data=None, headers=None, method=None):
    req = urllib.request.Request(base + path, data=data, headers=headers or {}, method=method)
    try:
        response = urllib.request.urlopen(req, timeout=5)
    except urllib.error.HTTPError as error:
        response = error
    with response:
        return response.status, response.headers, response.read()


def register(email):
    return request(
        "/api/v1/auth/register",
        json.dumps({
            "email": email,
            "password": password,
            "display_name": " Smoke Account ",
        }).encode(),
        {"Content-Type": "application/json"},
    )


def login(path, email, secret=password, **headers):
    return request(
        f"/api/v1/auth/{path}",
        json.dumps({"email": email, "password": secret}).encode(),
        {"Content-Type": "application/json", **headers},
    )


def bearer(token):
    return {"Authorization": f"Bearer {token}"}


def issue_native(email):
    status, headers, body = login("token", email)
    assert status == 200 and headers["Cache-Control"] == "no-store"
    assert headers["Set-Cookie"] is None and headers["Access-Control-Allow-Origin"] is None
    result = json.loads(body)
    assert set(result) == {"user", "token", "token_type", "expires_at"}
    assert result["token_type"] == "Bearer" and result["expires_at"].endswith("Z")
    datetime.fromisoformat(result["expires_at"])
    return result


def token_digest(token):
    raw = base64.urlsafe_b64decode(token + "=")
    assert len(raw) == 32 and base64.urlsafe_b64encode(raw).decode().rstrip("=") == token
    return hashlib.sha256(raw).hexdigest()


def query_db(query):
    command = sys.argv[2:] or [
        "psql", "-h", "127.0.0.1", "-U", os.environ["POSTGRES_USER"], "-d", os.environ["POSTGRES_DB"],
    ]
    result = subprocess.run(
        [*command, "-X", "-v", "ON_ERROR_STOP=1", "-At", "-c", query],
        check=True, capture_output=True, text=True, timeout=10,
        env={**os.environ, "PGPASSWORD": os.environ["POSTGRES_PASSWORD"]},
    )
    return result.stdout.splitlines()


def verify_sessions(user_id, tokens):
    identifier = str(uuid.UUID(user_id))
    lines = query_db(f"""
        SELECT encode(token_hash, 'hex'), expires_at - created_at = interval '720 hours',
            created_at = last_seen_at, revoked_at IS NULL, row_to_json(s)::text
        FROM thread.sessions AS s WHERE user_id = '{identifier}'
    """)
    rows = [line.split("|", 4) for line in lines]
    expected = {token_digest(token) for token in tokens}
    assert len(rows) == len(tokens) and {row[0] for row in rows} == expected
    for _, lifetime, initial_activity, active, record in rows:
        assert (lifetime, initial_activity, active) == ("t", "t", "t")
        assert not any(token in record for token in tokens)
    return expected


with tempfile.TemporaryFile(mode="w+") as log:
    server = subprocess.Popen([sys.argv[1]], stderr=log, env={
        **os.environ, "LOG_LEVEL": "debug", "AUTH_BROWSER_ORIGIN": origin,
        "AUTH_LOCAL_HTTP": "false", "AUTH_TRUST_PROXY": "false", "CORS_ORIGIN": origin,
    })
    try:
        for _ in range(50):
            if server.poll() is not None:
                raise AssertionError("server exited before listening")
            try:
                health = request("/health")
                break
            except urllib.error.URLError:
                time.sleep(0.1)
        else:
            raise AssertionError("server did not listen")

        ready = request("/readyz")
        for status, headers, body in (health, ready):
            assert status == 200 and json.loads(body) == {"status": "ok"}
            assert headers["X-Request-ID"]
        assert health[1]["X-Request-ID"] != ready[1]["X-Request-ID"]

        status, headers, _ = request("/api/v1/validate")
        assert status == 405 and headers["Allow"] == "POST"
        assert request("/healthz")[0] == 404
        status, headers, _ = request(
            "/api/v1/validate?token=smoke-private-query",
            b"{",
            {"Content-Type": "application/json", "Authorization": "Bearer smoke-private-token"},
        )
        assert status == 422 and headers.get_content_type() == "application/problem+json"
        request_id = headers["X-Request-ID"]
        assert request_id
        assert request("/api/v1/validate", b"x" * 65537)[0] == 413

        email = f"{uuid.uuid4()}@example.test"
        status, headers, body = register(f" {email.upper()} ")
        assert status == 201 and headers.get_content_type() == "application/json"
        assert headers["Cache-Control"] == "no-store" and headers["Set-Cookie"] is None
        account = json.loads(body)
        assert set(account) == {"id", "email", "display_name", "email_verified", "created_at"}
        assert account["email"] == email and account["display_name"] == "Smoke Account"
        assert account["email_verified"] is False
        assert uuid.UUID(account["id"]).version == 4
        assert account["created_at"].endswith("Z")
        datetime.fromisoformat(account["created_at"])
        status, headers, _ = register(email)
        assert status == 409 and headers.get_content_type() == "application/problem+json"

        competing_email = f"{uuid.uuid4()}@example.test"
        with ThreadPoolExecutor(max_workers=2) as pool:
            attempts = list(pool.map(register, [competing_email, competing_email.upper()]))
        codes = sorted(response[0] for response in attempts)
        assert codes in ([201, 409], [201, 429])
        if codes == [201, 429]:
            assert register(competing_email)[0] == 409

        assert login("login", email)[0] == 403
        assert login("token", email, Origin=origin)[0] == 403
        wrong = login("token", email, "smoke-private-wrong-password")
        unknown = login("token", f"{uuid.uuid4()}@example.test", "smoke-private-wrong-password")
        assert wrong[0] == unknown[0] == 401 and wrong[2] == unknown[2]
        assert wrong[1].get_content_type() == "application/problem+json"
        assert wrong[1]["Cache-Control"] == "no-store" and wrong[1]["Set-Cookie"] is None

        user = {field: account[field] for field in ("id", "email", "display_name")}
        status, headers, body = login("login", f" {email.upper()} ", Origin=origin)
        assert status == 200 and headers["Cache-Control"] == "no-store"
        cookie_parts = headers["Set-Cookie"].split("; ")
        name, browser_token = cookie_parts[0].split("=", 1)
        assert name == "thread_session"
        assert {"Path=/", "SameSite=Lax", "Secure", "HttpOnly"}.issubset(cookie_parts[1:])
        assert not any(part.lower().startswith("domain=") for part in cookie_parts[1:])
        assert browser_token.encode() not in body and headers["Access-Control-Allow-Origin"] is None
        web = json.loads(body)
        assert set(web) == {"user", "session", "csrf_token"} and web["user"] == user
        assert set(web["session"]) == {"expires_at"}
        csrf = web["csrf_token"]
        assert len(csrf) == 43 and csrf != browser_token
        expires = next(part.removeprefix("Expires=") for part in cookie_parts if part.startswith("Expires="))
        assert timedelta() <= datetime.fromisoformat(web["session"]["expires_at"]) - parsedate_to_datetime(expires) < timedelta(seconds=1)

        native = issue_native(email)
        assert native["user"] == user
        foreign = issue_native(competing_email)
        assert foreign["user"]["id"] != user["id"]
        extra = issue_native(email)
        tokens = [browser_token, native["token"], extra["token"], foreign["token"]]
        assert tokens[0] != tokens[1]
        profile_path = "/api/v1/users/me"
        cookie_header = {"Cookie": cookie_parts[0]}
        status, headers, body = request(profile_path, headers=cookie_header)
        assert status == 200 and json.loads(body) == account
        assert headers["Cache-Control"] == "no-store" and headers["Set-Cookie"] is None
        bearer_header = bearer(native["token"])
        status, headers, body = request(profile_path, headers=bearer_header)
        assert status == 200 and json.loads(body) == account
        assert headers["Cache-Control"] == "no-store"
        for credentials in ({}, {"Authorization": "Bearer smoke-private-invalid"}):
            status, headers, _ = request(profile_path, headers=credentials)
            assert status == 401 and headers.get_content_type() == "application/problem+json"
            assert headers["Cache-Control"] == "no-store" and headers["WWW-Authenticate"] == "Bearer"
        assert request(profile_path, headers={**cookie_header, **bearer_header})[0] == 400

        digests = verify_sessions(user["id"], tokens[:3])
        sessions_path = "/api/v1/auth/sessions"
        logout_path = "/api/v1/auth/logout"
        logout_all_path = "/api/v1/auth/logout-all"
        status, headers, body = request(sessions_path, headers=bearer_header)
        assert status == 200 and headers["Cache-Control"] == "no-store" and headers["Set-Cookie"] is None
        assert not any(secret.encode() in body for secret in (*tokens, *digests, csrf))
        sessions = json.loads(body)["sessions"]
        assert len(sessions) == 3 and sessions[0]["current"]
        assert sum(session["current"] for session in sessions) == 1
        for session in sessions:
            assert set(session) == {"id", "current", "user_agent", "created_at", "expires_at"}
            assert uuid.UUID(session["id"]).version == 4
        assert sessions[0]["expires_at"] == native["expires_at"]
        status, _, body = request(sessions_path, headers=bearer(foreign["token"]))
        other_sessions = json.loads(body)["sessions"]
        assert status == 200 and len(other_sessions) == 1 and other_sessions[0]["current"]
        foreign_target = f"{sessions_path}/{other_sessions[0]['id']}"
        assert request(foreign_target, headers=bearer_header, method="DELETE")[0] == 404

        status, _, body = request(sessions_path, headers=bearer(extra["token"]))
        extra_id = json.loads(body)["sessions"][0]["id"]
        assert status == 200 and extra_id in {session["id"] for session in sessions[1:]}
        extra_target = f"{sessions_path}/{extra_id}"
        with ThreadPoolExecutor(max_workers=2) as pool:
            results = list(pool.map(lambda _: request(extra_target, headers=bearer_header, method="DELETE"), range(2)))
        assert sorted(result[0] for result in results) == [204, 404]
        assert request(profile_path, headers=bearer(extra["token"]))[0] == 401
        assert request(profile_path, headers=bearer_header)[0] == 200
        assert request(profile_path, headers=cookie_header)[0] == 200

        for csrf_headers in ({"X-Thread-CSRF": csrf}, {"Origin": origin}, {"Origin": "https://other.example.test", "X-Thread-CSRF": csrf}):
            status, headers, _ = request(logout_path, headers={**cookie_header, **csrf_headers}, method="POST")
            assert status == 403 and headers["Set-Cookie"] is None and headers["Cache-Control"] == "no-store"
        status, headers, body = request(logout_path, headers={**cookie_header, "Origin": origin, "X-Thread-CSRF": csrf}, method="POST")
        assert status == 204 and not body and headers["Cache-Control"] == "no-store"
        clear_parts = headers["Set-Cookie"].split("; ")
        assert clear_parts[0] == "thread_session=" and not any(part.lower().startswith("domain=") for part in clear_parts)
        assert {"Path=/", "SameSite=Lax", "Secure", "HttpOnly", "Max-Age=0"}.issubset(clear_parts[1:])
        assert request(profile_path, headers=cookie_header)[0] == 401
        assert request(profile_path, headers=bearer_header)[0] == 200
        status, headers, body = request(logout_path, headers=bearer_header, method="POST")
        assert status == 204 and not body and headers["Set-Cookie"] is None
        assert request(profile_path, headers=bearer_header)[0] == 401

        remaining = [issue_native(email)["token"] for _ in range(2)]
        tokens.extend(remaining)
        digests.update(token_digest(token) for token in (foreign["token"], *remaining))
        assert all(request(profile_path, headers=bearer(token))[0] == 200 for token in remaining)
        status, headers, body = request(logout_all_path, headers=bearer(remaining[0]), method="POST")
        assert status == 204 and not body and headers["Cache-Control"] == "no-store" and headers["Set-Cookie"] is None
        assert all(request(profile_path, headers=bearer(token))[0] == 401 for token in remaining)
        assert request(profile_path, headers=bearer(foreign["token"]))[0] == 200

        def mutate(path, data, credentials, method="POST"):
            return request(path, json.dumps(data).encode(),
                           {"Content-Type": "application/json", **credentials}, method)

        profile_email = f"{uuid.uuid4()}@example.test"
        status, _, body = register(profile_email)
        assert status == 201
        profile_account = json.loads(body)
        editor = issue_native(profile_email)["token"]
        tokens.append(editor)
        edit = {"display_name": "  Updated Smoke Account  "}
        assert mutate(profile_path, edit, {}, "PATCH")[0] == 401
        assert mutate(profile_path, edit, bearer(remaining[0]), "PATCH")[0] == 401
        for invalid in ({"display_name": "  "}, {"display_name": "a" * 81}, {**edit, "id": foreign["user"]["id"]}, {**edit, "email_verified": True}):
            assert mutate(profile_path, invalid, bearer(editor), "PATCH")[0] == 422
        status, headers, body = mutate(profile_path, edit, bearer(editor), "PATCH")
        expected_profile = {**profile_account, "display_name": "Updated Smoke Account"}
        assert status == 200 and headers["Cache-Control"] == "no-store"
        assert json.loads(body) == expected_profile
        assert json.loads(request(profile_path, headers=bearer(editor))[2]) == expected_profile
        assert json.loads(request(profile_path, headers=bearer(foreign["token"]))[2])["display_name"] == "Smoke Account"
        assert query_db(f"SELECT display_name, updated_at > created_at FROM thread.users WHERE id = '{uuid.UUID(profile_account['id'])}'") == ["Updated Smoke Account|t"]

        change_path = "/api/v1/auth/change-password"
        replacement = "smoke-private-changed-password"
        change = {"current_password": password, "new_password": replacement}
        status, headers, body = login("login", profile_email, Origin=origin)
        assert status == 200
        change_cookie = headers["Set-Cookie"].split(";", 1)[0]
        change_csrf = json.loads(body)["csrf_token"]
        tokens.extend([change_cookie.split("=", 1)[1], change_csrf])
        assert mutate(profile_path, edit, {"Cookie": change_cookie}, "PATCH")[0] == 403
        assert mutate(change_path, change, {"Cookie": change_cookie})[0] == 403
        assert mutate(change_path, change, {})[0] == 401
        assert mutate(change_path, {**change, "current_password": "smoke-private-wrong"}, bearer(editor))[0] == 403
        assert mutate(change_path, {**change, "new_password": "short"}, bearer(editor))[0] == 422
        status, headers, body = mutate(change_path, change, {
            "Cookie": change_cookie, "Origin": origin, "X-Thread-CSRF": change_csrf,
        })
        assert status == 204 and not body and headers["Cache-Control"] == "no-store"
        assert "Max-Age=0" in headers["Set-Cookie"]
        assert request(profile_path, headers={"Cookie": change_cookie})[0] == 401
        assert request(profile_path, headers=bearer(editor))[0] == 401
        assert request(profile_path, headers=bearer(foreign["token"]))[0] == 200
        assert login("token", profile_email)[0] == 401
        status, _, body = login("token", profile_email, replacement)
        assert status == 200
        new_token = json.loads(body)["token"]
        tokens.append(new_token)
        assert json.loads(request(profile_path, headers=bearer(new_token))[2]) == expected_profile
        query_db(f"""
            UPDATE thread.sessions SET created_at = now() - interval '2 hours',
                expires_at = now() - interval '1 hour'
            WHERE token_hash = decode('{token_digest(new_token)}', 'hex')
        """)
        assert mutate(profile_path, edit, bearer(new_token), "PATCH")[0] == 401
        assert mutate(change_path, change, bearer(new_token))[0] == 401
        for _ in range(5):
            assert mutate(change_path, {**change, "new_password": "short"}, bearer(foreign["token"]))[0] == 422
        status, headers, _ = mutate(change_path, change, bearer(foreign["token"]))
        assert status == 429 and headers["Retry-After"] == "60"

        accounts = exercise_workspaces(request, register, login, bearer, query_db, origin)
        exercise_boards(request, login, query_db, origin, accounts)

        server.send_signal(signal.SIGTERM)
        assert server.wait(timeout=10) == 0
        log.seek(0)
        text = log.read()
        assert "smoke-private-" not in text and "$argon2id$" not in text
        assert all(value not in text for value in (*tokens, *digests, csrf, extra_id))
        events = [json.loads(line) for line in text.splitlines()]
        assert any(event["event"] == "database.probe" and event["ok"] for event in events)
        assert any(event["event"] == "http.request" and event["request_id"] == request_id
                   and event["status"] == 422 and event["route"] == "/api/v1/validate" for event in events)
        profile_statuses = {event["status"] for event in events
                            if event["event"] == "http.request" and event["route"] == profile_path}
        assert profile_statuses == {200, 400, 401, 403, 422}
        assert events[-1]["event"] == "server.stopped"
        print("Release smoke passed")
    finally:
        if server.poll() is None:
            server.kill()
            server.wait()