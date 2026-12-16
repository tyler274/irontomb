"""Compile against the workspace's locked store and its existing dev dependencies."""

import json
import os
from pathlib import Path
import re
import signal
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
    if result != "winner schedules: 53 36\n":
        sys.exit(f"Missing coverage: {result!r}")
    print(result, end="", flush=True)
    if sys.argv[1:] == ["--self-test"]:
        control = subprocess.run([binary, "--lost-wakeup"], capture_output=True, text=True, timeout=30)
        panic = re.match(
            r"\nthread 'main' \(\d+\) panicked at [^\n]+/loom-0\.7\.3/src/rt/execution.rs:\d+:\d+:\n"
            r"deadlock; threads = \[\(Id\(0\), Blocked\(Location\(None\)\)\), "
            r"\(Id\(1\), Terminated\), \(Id\(2\), Terminated\)\]\n",
            control.stderr,
        )
        if control.returncode != -signal.SIGABRT or control.stdout or not panic:
            sys.exit(f"Missing Loom deadlock diagnostic: {control.stderr}")
        print("Detected lost wakeup: Loom deadlock")

    source = Path("crates/store/src/transaction.rs").resolve()
    args[2] = "verification/loom/transaction.rs"
    if sys.argv[1:] == ["--self-test"]:
        # Release the real production guard between read and change, then
        # reacquire before commit. Both writers can now accept the same board.
        original = source.read_text()
        marker = "let result = change(&mut board)?;"
        if original.count(marker) != 1:
            sys.exit("Cannot inject transaction guard regression")
        broken = Path(tmp) / "broken.rs"
        broken.write_text(original.replace(marker, f"drop(tx); {marker} let tx = backend.begin_immediate()?;"))
        subprocess.run(args, check=True, env=dict(os.environ, TRANSACTION_SOURCE=str(broken)))
        control = subprocess.run([binary], capture_output=True, text=True, timeout=30)
        if control.returncode != 101 or control.stdout or not re.match(
            r"\nthread 'main' \(\d+\) panicked at verification/loom/transaction.rs:\d+:\d+:\n"
            r"two commits from one snapshot\n", control.stderr,
        ):
            sys.exit(f"Missing double commit counterexample: {control.returncode} {control.stderr[:500]}")
        print("Detected early writer release: two commits from one snapshot")

    subprocess.run(args, check=True, env=dict(os.environ, TRANSACTION_SOURCE=str(source)))
    result = subprocess.check_output([binary], text=True, timeout=120)
    print(result, end="", flush=True)
    if result != "transaction schedules: 7 7\n":
        sys.exit(f"Missing transaction coverage: {result!r}")
