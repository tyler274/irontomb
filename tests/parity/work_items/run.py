"""Synthetic work-item differential suite. Fail closed on empty or mismatched traces."""
from __future__ import annotations

import json
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
FIXTURE = Path(__file__).with_name("fixture.json")
HARNESS = Path(__file__).with_name("harness.rs")


def run(command, **kwargs):
    return subprocess.run(command, check=True, timeout=240, stdout=subprocess.PIPE, **kwargs)


def model(fixture):
    items = {
        str(item["id"]): {
            "title": item["title"],
            "description": item["description"],
            "state": item["state"],
            "restricted": item["restricted"],
            "revision": 1,
            "attachments": [],
            "activity": ["created"],
            "draft": None,
        }
        for item in fixture["items"]
    }
    events = []

    def snapshot():
        return json.loads(json.dumps(items))

    draft = fixture["interrupted_draft"]
    items[str(draft["item"])]["draft"] = {
        "title": draft["title"],
        "description": draft["description"],
        "interrupted": True,
        "base_revision": 1,
    }
    events.append({"op": "save_draft", "state": snapshot()})

    attachment = fixture["attachment"]
    items["40"]["attachments"].append(attachment)
    items["40"]["activity"].append("attached")
    events.append({"op": "attach", "state": snapshot()})
    events.append({"op": "duplicate_attach", "state": snapshot()})

    items["40"]["state"] = 12
    items["40"]["revision"] = 2
    items["40"]["activity"].append("moved")
    events.append({"op": "bulk_move_editor", "state": snapshot()})

    concurrent = fixture["concurrent_edit"]
    items[str(concurrent["item"])]["title"] = concurrent["remote_title"]
    items[str(concurrent["item"])]["description"] = concurrent["remote_description"]
    items[str(concurrent["item"])]["revision"] = 3
    items[str(concurrent["item"])]["activity"].append("edited")
    items[str(concurrent["item"])]["draft"] = {
        "title": concurrent["local_title"],
        "description": concurrent["local_description"],
        "interrupted": False,
        "base_revision": 1,
    }
    events.append({"op": "concurrent_edit", "conflict": True, "state": snapshot()})
    return events


def candidate(fixture_path: Path):
    target = ROOT / "target"
    run(["cargo", "build", "--locked", "-p", "irontomb-ui", "--target-dir", str(target)])
    debug = target / "debug"
    binary = target / "work-items-harness"
    rlib = next(debug.glob("libirontomb_ui-*.rlib"), debug / "libirontomb_ui.rlib")
    deps = debug / "deps"
    run(
        [
            "rustc",
            "--edition=2024",
            str(HARNESS),
            "-o",
            str(binary),
            "-L",
            f"dependency={deps}",
            "--extern",
            f"irontomb_ui={rlib}",
        ]
    )
    raw = run([str(binary), str(fixture_path)]).stdout.decode()
    return json.loads(raw)


def compare(expected, actual):
    if not expected or not actual or len(expected) != len(actual):
        raise ValueError("empty or incomplete replay")
    differences = []
    for index, (left, right) in enumerate(zip(expected, actual), 1):
        fields = [field for field in left if left[field] != right.get(field)]
        if fields:
            differences.append({"step": index, "fields": fields})
    return differences


def self_test():
    fixture = json.loads(FIXTURE.read_text())
    baseline = model(fixture)
    if compare(baseline, baseline):
        raise AssertionError("identity")
    try:
        compare([], [])
    except ValueError:
        pass
    else:
        raise AssertionError("empty suite accepted")
    broken = json.loads(json.dumps(baseline))
    broken[-1]["conflict"] = False
    if "conflict" not in compare(baseline, broken)[0]["fields"]:
        raise AssertionError("conflict mismatch not detected")
    print("3 comparator controls passed (synthetic only; not Plane reference evidence)")


def main(argv):
    if "--self-test" in argv:
        self_test()
        return 0
    fixture = json.loads(FIXTURE.read_text())
    if not fixture.get("items"):
        print("empty fixture", file=sys.stderr)
        return 2
    try:
        expected = model(fixture)
        actual = candidate(FIXTURE)
        differences = compare(expected, actual)
    except (OSError, subprocess.SubprocessError, ValueError, json.JSONDecodeError) as error:
        print(f"work_items suite failed: {error}", file=sys.stderr)
        return 2
    print(json.dumps({"suite": "work_items", "count": len(expected), "differences": differences}))
    return int(bool(differences))


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
