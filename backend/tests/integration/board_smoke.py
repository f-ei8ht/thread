from concurrent.futures import ThreadPoolExecutor
import json
import subprocess
from uuid import UUID, uuid4


def exercise(request, login, query_db, origin, accounts):
    (email_a, uid_a, a), (email_b, uid_b, b), (email_c, uid_c, c) = accounts
    spaces = "/api/v1/workspaces"
    stars = "/api/v1/users/me/starred-boards"

    def call(path, actor, method="GET", **data):
        result, headers, body = request(path, json.dumps(data).encode() if data else None,
                                        {**actor, "Content-Type": "application/json"}, method)
        assert headers["Cache-Control"] == "no-store"
        assert headers["Access-Control-Allow-Origin"] is None
        return result, json.loads(body) if body else None

    def join(path, email, actor, role):
        assert call(path + "/invitations", a, "POST", email=email, role=role)[0] == 202
        invitations = call("/api/v1/users/me/invitations", actor)[1]["invitations"]
        invite = next(row for row in invitations if row["workspace_id"] == path.rsplit("/", 1)[1])
        assert call(f"/api/v1/invitations/{invite['id']}/accept", actor, "POST")[0] == 204

    def route(ws):
        return f"{spaces}/{ws['id']}"

    def board_path(board):
        return f"/api/v1/boards/{board['id']}"

    _, outside = call(spaces, c, "POST", name="Unrelated")
    _, ws = call(spaces, a, "POST", name="Board Smoke Workspace")
    w = route(ws)
    listing = w + "/boards"
    assert call(listing, {})[0] == 401
    assert call(listing, b)[0] == 404
    assert call(listing, c, "POST", name="Denied")[0] == 404
    assert call(route(outside) + "/boards", a)[0] == 404
    _, outside_board = call(route(outside) + "/boards", c, "POST", name="Outside board")
    assert call(board_path(outside_board) + "/members", c, "POST", user_id=uid_b, role="member")[0] == 404
    for invalid in ({"name": " "}, {"name": "Valid", "visibility": "public"}, {"name": "Valid", "background_color": "#ffffff"},
                    {"name": "Valid", "workspace_id": ws["id"]}, {"name": "Valid", "description": "x" * 1001}):
        assert call(listing, a, "POST", **invalid)[0] == 422
    join(w, email_b, b, "admin")
    join(w, email_c, c, "member")
    code, board = call(listing, a, "POST", name="  Private Board Fixture  ")
    assert code == 201 and board["visibility"] == "private" and board["background_color"] == "slate"
    assert board["board_role"] == "admin" and board["admin_count"] == 1
    assert board["name"] == "Private Board Fixture" and board["workspace_id"] == ws["id"]
    board_id = str(UUID(board["id"]))
    p = board_path(board)
    assert query_db(f"SELECT user_id FROM thread.board_members WHERE board_id='{board_id}' AND role='admin'") == [uid_a]
    assert call(p + f"/members/{uid_a}", a, "PATCH", role="member")[0] == 409
    assert call(p + f"/members/{uid_a}", a, "DELETE")[0] == 409
    assert call(p, a, "DELETE")[0] == 409
    assert call(p + "/members", a, "POST", user_id=str(uuid4()), role="member")[0] == 404
    assert call(p + "/members", a, "POST", user_id=uid_b, role="owner")[0] == 422
    for actor in (b, c):
        assert call(p, actor)[0] == call(f"/api/v1/boards/{uuid4()}", actor)[0] == 404
        assert call(listing, actor) == (200, {"boards": []})
        assert call(p + "/members", actor)[0] == 404
        assert call(p + "/star", actor, "PUT")[0] == 404
    assert call(listing + "?scope=recovery", c)[0] == 403
    assert call(listing + "?scope=recovery", b) == (200, {"boards": [{"id": board_id, "archived": False}]})
    assert call(p, b, "PATCH", name="Hidden update")[0] == 404
    assert call(p + "/archive", b, "POST")[0] == 204
    assert call(p + "/restore", b, "POST")[0] == 204

    code, headers, body = login("login", email_a, Origin=origin)
    assert code == 200
    cookie = {"Cookie": headers["Set-Cookie"].split(";", 1)[0]}
    assert call(p + "/star", cookie, "PUT")[0] == 403
    csrf = json.loads(body)["csrf_token"]
    assert call(p + "/star", {**cookie, "Origin": origin, "X-Thread-CSRF": csrf}, "PUT")[0] == 204
    assert call(p + "/star", a, "PUT")[0] == 204
    assert call(stars, a)[1]["boards"][0]["id"] == board_id
    assert call(stars, b) == (200, {"boards": []})
    assert call(p + "/star", a, "DELETE")[0] == call(p + "/star", a, "DELETE")[0] == 204
    assert call(p + "/star", a, "PUT")[0] == 204
    picker = w + f"/members?eligible_board={board_id}&offset=0"
    assert call(picker, b)[0] == 404
    assert call(route(outside) + f"/members?eligible_board={board_id}", c)[0] == 404
    assert {m["user_id"] for m in call(picker, a)[1]["members"]} == {uid_b, uid_c}
    assert call(p + "/members", a, "POST", user_id=uid_b, role="admin")[0] == 204
    assert {m["user_id"] for m in call(picker, a)[1]["members"]} == {uid_c}
    assert call(p + "/members", a, "POST", user_id=uid_b, role="admin")[0] == 409
    assert call(p, b)[1]["can_manage"] is True
    members = call(p + "/members", b)[1]["members"]
    assert len(members) == 2 and all(set(row) == {"user_id", "display_name", "role", "joined_at"} for row in members)
    assert call(p, a, "PATCH", visibility="workspace", background_color="green", description="Board smoke description")[0] == 200
    data = call(p, c)[1]
    assert data["board_role"] is None and not data["can_manage"] and data["background_color"] == "green"
    assert call(p, c, "PATCH", name="Denied")[0] == 403
    assert call(p + "/archive", c, "POST")[0] == 403
    assert call(p + "/star", c, "PUT")[0] == 204
    assert call(p, a, "PATCH", visibility="private")[0] == 200
    assert call(p, c)[0] == 404 and call(stars, c)[1]["boards"] == []

    with ThreadPoolExecutor(max_workers=2) as pool:
        results = list(pool.map(lambda pair: call(p + f"/members/{pair[0]}", pair[1], "PATCH", role="member")[0], [(uid_a, a), (uid_b, b)]))
        assert sorted(results) == [204, 409]
    sole_user, sole = (uid_a, a) if results[0] == 409 else (uid_b, b)
    assert call(w + "/leave", sole, "POST")[0] == (403 if sole_user == uid_a else 409)
    if sole_user == uid_b:
        assert call(w + f"/members/{uid_b}", a, "DELETE")[0] == 409
    assert call(p + "/archive", sole, "POST")[0] == 204
    assert call(p + "/archive", sole, "POST")[0] == 204
    assert call(p, sole, "PATCH", name="Read only")[0] == 409
    assert call(p + "/members", sole, "POST", user_id=uid_c, role="member")[0] == 409
    assert call(p + "/star", sole, "PUT")[0] == 409
    assert call(listing, a)[1]["boards"] == [] and call(stars, a)[1]["boards"] == []
    assert call(listing + "?archived=true&offset=0", a)[1]["boards"][0]["id"] == board_id
    assert call(p + "/restore", sole, "POST")[0] == 204
    assert call(stars, a)[1]["boards"][0]["id"] == board_id
    assert call(p + "/archive", sole, "POST")[0] == 204
    assert call(p, sole, "DELETE")[0] == 204
    assert query_db(f"SELECT (SELECT count(*) FROM thread.board_members WHERE board_id='{board_id}'), (SELECT count(*) FROM thread.board_stars WHERE board_id='{board_id}')") == ["0|0"]

    _, abandoned = call(listing, b, "POST", name="Blind recovery fixture")
    blind = board_path(abandoned)
    assert call(blind, a)[0] == 404 and call(blind + "/members", a)[0] == 404
    assert call(w + "/leave", b, "POST")[0] == 409
    assert call(w + f"/members/{uid_b}", a, "DELETE")[0] == 409
    assert call(blind + "/archive", a, "POST")[0] == 204
    assert call(blind, a, "DELETE")[0] == 204

    _, visible = call(listing, a, "POST", name="Membership race", visibility="workspace")
    v = board_path(visible)
    assert call(v + "/star", b, "PUT")[0] == 204
    with ThreadPoolExecutor(max_workers=2) as pool:
        add = pool.submit(call, v + "/members", a, "POST", user_id=uid_b, role="member")
        remove = pool.submit(call, w + f"/members/{uid_b}", a, "DELETE")
        assert add.result()[0] in (204, 404) and remove.result()[0] == 204
    assert call(v, b)[0] == 404 and call(stars, b)[1]["boards"] == []
    assert len(call(v + "/members", a)[1]["members"]) == 1
    raw_id = str(UUID(visible["id"]))
    try:
        query_db(f"DELETE FROM thread.board_members WHERE board_id='{raw_id}'")
    except subprocess.CalledProcessError:
        pass
    else:
        raise AssertionError("database accepted an adminless board")
    assert call(w, a, "DELETE")[0] == 204 and call(v, a)[0] == 404
    assert query_db(f"SELECT count(*) FROM thread.boards WHERE id='{raw_id}'") == ["0"]
    assert call(route(outside), c, "DELETE")[0] == 204
    print("Board authorization, membership, stars and lifecycle smoke passed")
