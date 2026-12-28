import json
import os
import signal
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request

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

        server.send_signal(signal.SIGTERM)
        assert server.wait(timeout=10) == 0
        log.seek(0)
        text = log.read()
        assert "smoke-private-" not in text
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