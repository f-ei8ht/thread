from concurrent.futures import ThreadPoolExecutor
import json
import subprocess
from uuid import UUID, uuid4


def exercise(request, register, login, bearer, query_db, origin):
    root = "/api/v1/workspaces"
    inbox = "/api/v1/users/me/invitations"
    accounts = []
    for _ in range(3):
        email = f"workspace-{uuid4()}@example.test"
        code, _, body = register(email)
        assert code == 201
        user = json.loads(body)
        code, _, body = login("token", email)
        assert code == 200
        accounts.append((email, user["id"], bearer(json.loads(body)["token"])))
    (email_a, uid_a, a), (email_b, uid_b, b), (email_c, uid_c, c) = accounts

    def call(path, actor, method="GET", **data):
        headers = {**actor, "Content-Type": "application/json"}
        status, received, body = request(path, json.dumps(data).encode() if data else None, headers, method)
        assert received["Cache-Control"] == "no-store", (path, status)
        assert received["Access-Control-Allow-Origin"] is None
        return status, json.loads(body) if body else None

    def invite(path, actor, email, role="member"):
        return call(path + "/invitations", actor, "POST", email=email, role=role)

    def reply(invitation, actor, verb="accept"):
        return call(f"/api/v1/invitations/{invitation}/{verb}", actor, "POST")[0]

    assert call(root, {}, "POST", name="Denied")[0] == 401
    assert call(root, a) == (200, {"workspaces": []})
    for fields in ({"name": " "}, {"name": "x" * 81}, {"name": "Valid", "owner": uid_b}):
        assert call(root, a, "POST", **fields)[0] == 422
    code, w = call(root, a, "POST", name=" Engineering ", description=" Team work ")
    assert code == 201 and w["role"] == "owner" and w["member_count"] == 1 and w["name"] == "Engineering"
    wid = str(UUID(w["id"]))
    path = f"{root}/{wid}"
    assert query_db(f"SELECT user_id FROM thread.workspace_members WHERE workspace_id = '{wid}' AND role = 'owner'") == [uid_a]
    for sql in ("INSERT INTO thread.workspaces(name) VALUES ('ownerless')",
                f"DELETE FROM thread.workspace_members WHERE workspace_id = '{wid}' AND role = 'owner'",
                f"INSERT INTO thread.workspace_members(workspace_id,user_id,role) VALUES ('{wid}','{UUID(uid_b)}','owner')"):
        try:
            query_db(sql)
        except subprocess.CalledProcessError:
            pass
        else:
            raise AssertionError("database accepted an ownership invariant violation")
    assert call(root + "?offset=1", a) == (200, {"workspaces": []})
    assert call(root + "?offset=1000001", a)[0] == 422
    assert call(root, b) == (200, {"workspaces": []})
    assert call(path, b) == call(f"{root}/{uuid4()}", b)
    assert call(path + "/members", b)[0] == 404
    assert call(path, a, "PATCH", description=None)[1]["description"] is None

    status, headers, body = login("login", email_a, Origin=origin)
    assert status == 200
    cookie = {"Cookie": headers["Set-Cookie"].split(";", 1)[0]}
    assert call(path, cookie, "PATCH", name="CSRF denied")[0] == 403
    assert call(path, {**cookie, "Origin": origin, "X-Thread-CSRF": json.loads(body)["csrf_token"]}, "PATCH", name="Engineering")[0] == 200

    assert invite(path, a, email_b.upper(), "admin") == invite(path, a, f"{uuid4()}@example.test", "admin") == (202, {"accepted": True})
    assert invite(path, a, email_b, "admin")[0] == 202
    _, invites = call(inbox, b)
    assert len(invites["invitations"]) == 1
    invitation = invites["invitations"][0]["id"]
    assert reply(invitation, c) == 404
    with ThreadPoolExecutor(max_workers=2) as pool:
        assert sorted(pool.map(lambda _: reply(invitation, b), range(2))) == [204, 404]
    assert call(path, b)[1]["role"] == "admin"
    assert call(path + "/leave", a, "POST")[0] == 403
    assert call(path, b, "DELETE")[0] == 403
    assert call(path + f"/members/{uid_a}", b, "DELETE")[0] == 403
    assert invite(path, b, email_c, "admin")[0] == 403
    assert invite(path, b, email_c)[0] == 202
    iid = call(inbox, c)[1]["invitations"][0]["id"]
    assert call(path + f"/members/{uid_b}", a, "PATCH", role="member")[0] == 204
    assert reply(iid, c) == 409
    assert call(path + f"/invitations/{iid}", a, "DELETE")[0] == 204
    assert reply(iid, c) == 404
    assert call(path + f"/members/{uid_b}", a, "PATCH", role="admin")[0] == 204
    assert invite(path, b, email_c)[0] == 202
    iid = call(inbox, c)[1]["invitations"][0]["id"]
    assert reply(iid, c, "decline") == 204 and reply(iid, c) == 404
    assert invite(path, a, email_c)[0] == 202
    iid = call(inbox, c)[1]["invitations"][0]["id"]
    query_db(f"UPDATE thread.workspace_invitations SET created_at=now()-interval '8 days', expires_at=now()-interval '1 day' WHERE id='{UUID(iid)}'")
    assert reply(iid, c) == 404 and not call(inbox, c)[1]["invitations"]
    assert invite(path, a, email_c)[0] == 202
    iid = call(inbox, c)[1]["invitations"][0]["id"]
    assert reply(iid, c) == 204
    for actor, role in ((a, "owner"), (b, "admin"), (c, "member")):
        assert call(path, actor)[1]["role"] == role
        rows = call(path + "/members", actor)[1]["members"]
        assert len(rows) == 3 and all(set(row) == {"user_id", "display_name", "role", "joined_at"} for row in rows)
    assert call(path, c, "PATCH", name="Denied")[0] == 403
    assert call(path + "/invitations", c)[0] == 403
    assert call(path + f"/members/{uid_c}", b, "PATCH", role="admin")[0] == 403
    assert call(path + f"/members/{uid_c}", a, "PATCH", role="owner")[0] == 422
    assert call(path, b, "PATCH", name="Updated")[1]["name"] == "Updated"

    _, isolated = call(root, c, "POST", name="Isolated")
    isolated_id = str(UUID(isolated["id"]))
    assert call(f"{root}/{isolated_id}", a)[0] == 404
    assert call(f"{root}/{isolated_id}/invitations/{iid}", c, "DELETE")[0] == 404
    assert call(f"{root}/{isolated_id}", c, "DELETE")[0] == 204
    with ThreadPoolExecutor(max_workers=2) as pool:
        codes = pool.map(lambda _: call(path + "/transfer-ownership", a, "POST", user_id=uid_b)[0], range(2))
        assert sorted(codes) == [204, 403]
    assert call(path, a)[1]["role"] == "admin" and call(path, b)[1]["role"] == "owner"
    assert call(path + f"/members/{uid_c}", b, "DELETE")[0] == 204
    assert call(path, c)[0] == 404
    assert call(path + "/leave", a, "POST")[0] == 204
    assert call(path, a)[0] == 404
    for _ in range(8):
        assert invite(path, b, email_b)[0] == 202
    assert invite(path, b, email_b)[0] == 429
    assert call(path, b, "DELETE")[0] == 204
    assert query_db(f"SELECT (SELECT count(*) FROM thread.workspace_members WHERE workspace_id='{wid}'), (SELECT count(*) FROM thread.workspace_invitations WHERE workspace_id='{wid}')") == ["0|0"]
    print("Workspace authorization and lifecycle smoke passed")
    return accounts
