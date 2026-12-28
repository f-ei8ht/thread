import json
import sys
from pathlib import Path


def walk(node):
    yield node
    for child in node.get("children", []):
        yield from walk(child)


def verify_tree(path, expected_state):
    tree = json.loads(path.read_text(encoding="utf-8"))
    if tree["warnings"]:
        raise SystemExit(f"{path}: {tree['warnings']}")

    elements = [el for el in tree["elements"] if el.get("key") == "home/appearance-switch"]
    if len(elements) != 1 or not elements[0]["focusable"]:
        raise SystemExit(f"{path}: expected one focusable appearance switch")

    switches = [node for node in walk(tree["accessibility"]) if node.get("role") == "switch"]
    if len(switches) != 1 or switches[0].get("name") != "Dark appearance":
        raise SystemExit(f"{path}: expected one accessible switch named Dark appearance")
    if expected_state not in switches[0].get("states", []):
        raise SystemExit(f"{path}: expected the switch to be {expected_state}")


if __name__ == "__main__":
    directory = Path(sys.argv[1])
    for scene, state in (("light", "unchecked"), ("dark", "checked"), ("replay", "checked")):
        verify_tree(directory / f"thread-{scene}.json", state)
    for scene in ("light", "dark"):
        png = directory / f"thread-{scene}.png"
        with png.open("rb") as image:
            if image.read(8) != b"\x89PNG\r\n\x1a\n":
                raise SystemExit(f"{png}: not a PNG")
