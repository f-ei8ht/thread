from concurrent.futures import ThreadPoolExecutor
from datetime import datetime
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

port = os.environ.get("PORT", "8080")
base = f"http://127.0.0.1:{port}"


def request(path, data=None, headers=None):
    req = urllib.request.Request(base + path, data=data, headers=headers or {})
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
            "password": "smoke-private-password-fixture",
            "display_name": " Smoke Account ",
        }).encode(),
        {"Content-Type": "application/json"},
    )


with tempfile.TemporaryFile(mode="w+") as log:
    server = subprocess.Popen([sys.argv[1]], stderr=log, env={**os.environ, "LOG_LEVEL": "debug"})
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

        server.send_signal(signal.SIGTERM)
        assert server.wait(timeout=10) == 0
        log.seek(0)
        text = log.read()
        assert "smoke-private-" not in text and "$argon2id$" not in text
        events = [json.loads(line) for line in text.splitlines()]
        assert any(event["event"] == "database.probe" and event["ok"] for event in events)
        assert any(event["event"] == "http.request" and event["request_id"] == request_id
                   and event["status"] == 422 and event["route"] == "/api/v1/validate" for event in events)
        assert events[-1]["event"] == "server.stopped"
        print("Release smoke passed")
    finally:
        if server.poll() is None:
            server.kill()
            server.wait()