"""Compile against the workspace's locked store and its existing dev dependencies."""

import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

# Do not allow checkpoints, iteration caps or time limits to truncate coverage.
if any(key.startswith("LOOM_") for key in os.environ):
    sys.exit("Remove LOOM_* overrides before running the bounded suite")

os.environ["CARGO_TARGET_DIR"] = str(Path.cwd() / "target")
os.environ["CARGO_BUILD_BUILD_DIR"] = os.environ["CARGO_TARGET_DIR"]
build = subprocess.check_output([
    "cargo", "build", "--locked", "-p", "irontomb-store", "--lib", "--tests",
    "--message-format=json-render-diagnostics",
])
needed = {"irontomb_core", "irontomb_store", "loom", "tempfile"}
artifacts = {}
for record in map(json.loads, build.splitlines()):
    if record["reason"] != "compiler-artifact":
        continue
    name = record["target"]["name"]
    if name in needed:
        for path in record["filenames"]:
            if path.endswith(".rlib"):
                artifacts[name] = path

with tempfile.TemporaryDirectory() as tmp:
    binary = str(Path(tmp) / "race")
    args = ["rustc", "--edition=2024", "verification/loom/race.rs", "-o", binary]
    for name in sorted(needed):
        path = artifacts[name]
        args.extend(["--extern", f"{name}={path}", "-L", f"dependency={Path(path).parent}"])
    subprocess.run(args, check=True)
    result = subprocess.check_output([binary], text=True, timeout=120)
    if not re.fullmatch(r"winner schedules: [1-9]\d* [1-9]\d*\n", result):
        sys.exit(f"Missing coverage: {result!r}")
    print(result, end="", flush=True)
    if sys.argv[1:] == ["--self-test"]:
        control = subprocess.run([binary, "--lost-wakeup"], capture_output=True, text=True, timeout=30)
        if not control.returncode or "deadlock; threads =" not in control.stderr:
            sys.exit(f"Missing Loom deadlock diagnostic: {control.stderr}")
        print("Detected lost wakeup: Loom deadlock")
