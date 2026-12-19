#!/usr/bin/env python3
"""Deterministic properties, parser fuzzing and replica fault injection.

Disposable inputs only. Never open IRONTOMB_DB or a live workspace.
"""

from __future__ import annotations

import argparse
import json
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
HERE = Path(__file__).resolve().parent
ARTIFACTS = ROOT / "target" / "campaign"
# Isolate from the agent shell's stable target/; cargo-fuzz needs nightly rustc.
HOST_TARGET = ARTIFACTS / "host"
PROFILES = {
    "pr": {"fuzz_runs": 256, "property_cases": 32, "timeout": 180},
    "nightly": {"fuzz_runs": 50_000, "property_cases": 256, "timeout": 1800},
    "release": {"fuzz_runs": 200_000, "property_cases": 1024, "timeout": 3600},
}
TARGETS = ("backup", "mcp")


class CampaignError(Exception):
    pass


def require_tool(name: str) -> str:
    path = shutil.which(name)
    if not path:
        raise CampaignError(f"missing tool: {name}")
    return path


def cargo_env() -> dict[str, str]:
    HOST_TARGET.mkdir(parents=True, exist_ok=True)
    return {
        "CARGO_TARGET_DIR": str(HOST_TARGET),
        "CARGO_BUILD_BUILD_DIR": str(HOST_TARGET),
    }


def run(
    command: list[str],
    *,
    timeout: int,
    env: dict | None = None,
    stdin: str | None = None,
    cwd: Path | None = None,
) -> subprocess.CompletedProcess[str]:
    merged = os.environ.copy()
    merged.update(cargo_env())
    if env:
        merged.update(env)
    try:
        return subprocess.run(
            command,
            cwd=cwd or ROOT,
            env=merged,
            input=stdin,
            text=True,
            capture_output=True,
            timeout=timeout,
            check=False,
        )
    except subprocess.TimeoutExpired as error:
        raise CampaignError(f"timeout: {' '.join(command)}") from error


def newest_match(pattern: str) -> Path | None:
    matches = [path for path in HOST_TARGET.rglob(pattern) if path.is_file()]
    if not matches:
        return None
    return max(matches, key=lambda path: path.stat().st_mtime)


def harness_binary(name: str) -> Path:
    direct = HOST_TARGET / "debug" / name
    if direct.is_file() and os.access(direct, os.X_OK):
        return direct
    found = newest_match(name)
    if found is None or not os.access(found, os.X_OK):
        raise CampaignError(f"{name} binary missing after build")
    return found


def compile_all(timeout: int) -> dict[str, Path]:
    require_tool("cargo")
    result = run(
        [
            "cargo",
            "build",
            "--locked",
            "--offline",
            "--manifest-path",
            str(HERE / "Cargo.toml"),
            "--bins",
        ],
        timeout=timeout,
    )
    if result.returncode != 0:
        raise CampaignError(f"harness build failed:\n{result.stderr}")
    return {name: harness_binary(name) for name in ("properties", "replica", "adapter")}


def corpus_dir(target: str, override: Path | None) -> Path:
    if override is not None:
        return override
    return ROOT / "fuzz" / "seeds"


def require_corpus(target: str, override: Path | None) -> Path:
    path = corpus_dir(target, override)
    if not path.is_dir():
        raise CampaignError(f"empty corpus: missing {path}")
    files = [entry for entry in path.iterdir() if entry.is_file()]
    if not files:
        raise CampaignError(f"empty corpus: {path}")
    return path


def run_fuzz(target: str, runs: int, timeout: int, corpus: Path | None) -> dict:
    require_tool("cargo-fuzz")
    seeds = require_corpus(target, corpus)
    # libFuzzer mutates the corpus directory; copy seeds so tracked inputs stay intact.
    work = ARTIFACTS / "corpus" / target
    if work.exists():
        shutil.rmtree(work)
    work.mkdir(parents=True)
    for entry in seeds.iterdir():
        if entry.is_file():
            shutil.copy2(entry, work / entry.name)
    artifact = ARTIFACTS / "fuzz" / target
    artifact.mkdir(parents=True, exist_ok=True)
    command = [
        "cargo",
        "fuzz",
        "run",
        "--fuzz-dir",
        "fuzz",
        target,
        str(work),
        "--",
        f"-runs={runs}",
        f"-artifact_prefix={artifact}/",
        "-print_final_stats=1",
    ]
    result = run(command, timeout=timeout)
    if result.returncode != 0:
        raise CampaignError(f"fuzz {target} failed:\n{result.stderr or result.stdout}")
    return {
        "target": target,
        "runs": runs,
        "corpus": str(seeds.relative_to(ROOT) if seeds.is_relative_to(ROOT) else seeds),
        "exit": result.returncode,
    }


def run_properties(binary: Path, seed: int, cases: int, timeout: int) -> dict:
    result = run(
        [str(binary), str(seed)],
        timeout=timeout,
        env={"IRONTOMB_CASES": str(cases)},
    )
    if result.returncode != 0:
        raise CampaignError(f"properties seed={seed} failed:\n{result.stderr or result.stdout}")
    return {"seed": seed, "cases": cases, "stdout": result.stdout.strip()}


def run_replica(binary: Path, seed: int, timeout: int, corrupt: bool, minimal: bool = False) -> dict:
    command = [str(binary), str(seed)]
    if corrupt:
        command.append("--corrupt")
    if minimal:
        command.append("--minimal")
    result = run(command, timeout=timeout)
    if result.returncode != 0:
        raise CampaignError(result.stderr.strip() or result.stdout.strip() or "replica diverged")
    return {"seed": seed, "stdout": result.stdout.strip()}


def drive_adapter(
    binary: Path,
    db: Path,
    commands: list[str],
    timeout: int,
    corrupt: bool,
    *,
    env: dict | None = None,
    cwd: Path | None = None,
) -> list[str]:
    command = [str(binary), str(db)]
    if corrupt:
        command.append("--corrupt")
    result = run(command, timeout=timeout, stdin="\n".join(commands) + "\n", env=env, cwd=cwd)
    if result.returncode != 0:
        raise CampaignError(result.stderr.strip() or "adapter failed")
    return [line for line in result.stdout.splitlines() if line]


def refuse_adapter(
    binary: Path,
    db: Path | str,
    timeout: int,
    *,
    env: dict | None = None,
    cwd: Path | None = None,
) -> None:
    result = run([str(binary), str(db)], timeout=timeout, stdin="", env=env, cwd=cwd)
    detail = (result.stderr or result.stdout).strip()
    if result.returncode == 0:
        raise CampaignError(f"adapter opened live alias {db}")
    if "refusing to open a live workspace" not in detail:
        raise CampaignError(f"adapter did not refuse live alias {db}: {detail or result.returncode}")


def alias_regression(binary: Path, timeout: int) -> dict:
    # Synthetic temp files only. Never point IRONTOMB_DB at a real user workspace.
    with tempfile.TemporaryDirectory(prefix="irontomb-campaign-alias-") as tmp:
        work = Path(tmp)
        live_dir = work / "live"
        other = work / "other"
        default_dir = work / "xdg" / "irontomb"
        live_dir.mkdir()
        other.mkdir()
        default_dir.mkdir(parents=True)
        seed_db = work / "seed.sqlite3"
        drive_adapter(binary, seed_db, ["load"], timeout, False)
        live = live_dir / "board.sqlite3"
        live.write_bytes(seed_db.read_bytes())
        default_live = default_dir / "board.sqlite3"
        default_live.write_bytes(seed_db.read_bytes())
        link = other / "live-link.sqlite3"
        default_alias = other / "default-alias.sqlite3"
        link.symlink_to(live)
        default_alias.symlink_to(default_live)
        live_env = {"IRONTOMB_DB": str(live)}
        refuse_adapter(binary, "live/board.sqlite3", timeout, env=live_env, cwd=work)
        refuse_adapter(
            binary,
            live,
            timeout,
            env={"IRONTOMB_DB": "live/board.sqlite3"},
            cwd=work,
        )
        refuse_adapter(binary, other / ".." / "live" / "board.sqlite3", timeout, env=live_env)
        refuse_adapter(binary, link, timeout, env=live_env)
        refuse_adapter(binary, default_alias, timeout, env={"IRONTOMB_DB": str(work / "unused.sqlite3")})
        refuse_adapter(binary, live, timeout, env=live_env)
        refuse_adapter(binary, default_live, timeout, env={"IRONTOMB_DB": str(work / "unused.sqlite3")})
        opened = drive_adapter(
            binary,
            other / "ok.sqlite3",
            ["load"],
            timeout,
            False,
            env=live_env,
        )
        if not opened:
            raise CampaignError("disposable database did not open")
        return {"refused": 7, "disposable": True}


def malformed_import_fixture(binary: Path, work: Path, timeout: int) -> dict:
    db = work / "import.sqlite3"
    outputs = drive_adapter(
        binary,
        db,
        [
            "create seed",
            'import {"version":1,"issues":[{"id":0,"title":"bad","description":"","status":"todo","comments":[]}]}',
            "import {not-json",
            "load",
        ],
        timeout,
        False,
    )
    board = json.loads(outputs[-1])
    if [issue["title"] for issue in board["issues"]] != ["seed"]:
        raise CampaignError("malformed import changed the recovered board")
    return {"rejected": outputs.count("rejected"), "titles": ["seed"]}


def disk_full_fixture(binary: Path, work: Path, timeout: int, corrupt: bool) -> dict:
    # Nested so the read-only parent is not the directory Store::open recreates.
    db = work / "locked" / "disk.sqlite3"
    outputs = drive_adapter(
        binary,
        db,
        ["create seed", "disk-full", "load"],
        timeout,
        corrupt,
    )
    board = json.loads(outputs[-1])
    titles = [issue["title"] for issue in board["issues"]]
    if titles != ["seed"]:
        raise CampaignError(f"disk-full recovery diverged: {titles}")
    return {"titles": titles}


def duplicate_and_reorder_fixture(binary: Path, work: Path, timeout: int) -> dict:
    db = work / "dup.sqlite3"
    outputs = drive_adapter(
        binary,
        db,
        ["create alpha", "create alpha", "comment 1 note", "comment 1 note", "load"],
        timeout,
        False,
    )
    board = json.loads(outputs[-1])
    if len(board["issues"]) != 2:
        raise CampaignError("duplicate create deliveries were not applied as distinct commands")
    return {"issues": len(board["issues"])}


def mcp_fixture(timeout: int) -> dict:
    require_tool("cargo")
    build = run(
        ["cargo", "build", "--locked", "-p", "irontomb-mcp", "--offline"],
        timeout=timeout,
    )
    if build.returncode != 0:
        raise CampaignError(f"mcp build failed:\n{build.stderr}")
    binary = harness_binary("irontomb-mcp")
    with tempfile.TemporaryDirectory(prefix="irontomb-campaign-mcp-") as tmp:
        db = Path(tmp) / "board.sqlite3"
        frames = [
            "not-json",
            json.dumps({"jsonrpc": "1.0", "id": 1, "method": "ping"}),
            json.dumps({"jsonrpc": "2.0", "id": 2}),
            json.dumps({"jsonrpc": "2.0", "id": 3, "method": "nope"}),
            json.dumps({"jsonrpc": "2.0", "id": 4, "method": "ping"}),
        ]
        result = run(
            [str(binary)],
            timeout=timeout,
            env={"IRONTOMB_DB": str(db)},
            stdin="\n".join(frames) + "\n",
        )
        if result.returncode != 0:
            raise CampaignError(f"mcp fixture failed:\n{result.stderr}")
        replies = [json.loads(line) for line in result.stdout.splitlines() if line]
        codes = [reply.get("error", {}).get("code") for reply in replies]
        if codes[:4] != [-32700, -32600, -32600, -32601]:
            raise CampaignError(f"malformed MCP frames were not rejected: {codes}")
        if replies[-1].get("result") != {}:
            raise CampaignError("valid MCP ping failed after malformed frames")
        return {"codes": codes}


def command_window(corrupt: bool, minimal: bool) -> list[str]:
    if minimal and corrupt:
        return ["create-first"]
    if minimal:
        return ["create-first", "create-second"]
    if corrupt:
        return ["reordered", "create-first", "duplicate-first"]
    return ["reordered", "create-first", "duplicate-first", "create-second", "duplicate-second"]


def minimize(binary: Path, seed: int, detail: str, timeout: int, corrupt: bool) -> dict:
    original = command_window(corrupt, False)
    reduced = command_window(corrupt, True)
    report = {
        "seed": seed,
        "detail": detail,
        "commands": original,
        "minimized": False,
    }
    if len(reduced) >= len(original):
        return report
    try:
        run_replica(binary, seed, timeout, corrupt, minimal=True)
    except CampaignError as error:
        if "diverged" not in str(error):
            return report
        report["detail"] = str(error)
        report["commands"] = reduced
        report["minimized"] = True
        return report
    return report


def campaign(profile: str, seed: int, corrupt: bool, corpus: Path | None) -> dict:
    if seed <= 0:
        raise CampaignError("seed must be a positive integer")
    config = PROFILES[profile]
    require_tool("python3")
    require_tool("cargo")
    require_tool("cargo-fuzz")
    ARTIFACTS.mkdir(parents=True, exist_ok=True)
    binaries = compile_all(config["timeout"])
    report = {
        "profile": profile,
        "seed": seed,
        "counts": {},
        "fixtures": {},
        "fuzz": [],
    }
    report["properties"] = run_properties(
        binaries["properties"], seed, config["property_cases"], config["timeout"]
    )
    report["counts"]["property_cases"] = config["property_cases"]
    report["replica"] = run_replica(binaries["replica"], seed, config["timeout"], corrupt)
    # Replay the identical seed after the first pass; recovered state is checked below.
    replay = run_properties(
        binaries["properties"], seed, config["property_cases"], config["timeout"]
    )
    if replay["stdout"] != report["properties"]["stdout"]:
        raise CampaignError(f"property replay diverged for seed={seed}")
    report["properties_replay"] = replay
    with tempfile.TemporaryDirectory(prefix="irontomb-campaign-") as tmp:
        work = Path(tmp)
        report["fixtures"]["malformed_import"] = malformed_import_fixture(
            binaries["adapter"], work, config["timeout"]
        )
        report["fixtures"]["disk_full"] = disk_full_fixture(
            binaries["adapter"], work, config["timeout"], corrupt
        )
        report["fixtures"]["duplicate_deliveries"] = duplicate_and_reorder_fixture(
            binaries["adapter"], work, config["timeout"]
        )
        report["fixtures"]["live_alias"] = alias_regression(binaries["adapter"], config["timeout"])
    report["fixtures"]["malformed_mcp"] = mcp_fixture(config["timeout"])
    for target in TARGETS:
        report["fuzz"].append(run_fuzz(target, config["fuzz_runs"], config["timeout"], corpus))
    report["counts"]["fuzz_runs"] = config["fuzz_runs"] * len(TARGETS)
    report["counts"]["fixtures"] = len(report["fixtures"])
    (ARTIFACTS / "report.json").write_text(json.dumps(report, indent=2) + "\n")
    return report


def self_test() -> None:
    require_tool("python3")
    require_tool("cargo")
    require_tool("cargo-fuzz")
    binaries = compile_all(180)
    # Healthy replay must pass.
    run_replica(binaries["replica"], 42, 60, False)
    with tempfile.TemporaryDirectory(prefix="irontomb-campaign-self-") as tmp:
        disk_full_fixture(binaries["adapter"], Path(tmp), 60, False)
    alias_regression(binaries["adapter"], 60)
    # Deliberately corrupt adapter must fail.
    try:
        run_replica(binaries["replica"], 42, 60, True)
    except CampaignError:
        pass
    else:
        raise CampaignError("corrupt replica adapter was not detected")
    with tempfile.TemporaryDirectory(prefix="irontomb-campaign-corrupt-") as tmp:
        try:
            disk_full_fixture(binaries["adapter"], Path(tmp), 60, True)
        except CampaignError:
            pass
        else:
            raise CampaignError("corrupt store adapter was not detected")
    # Empty corpus must fail.
    with tempfile.TemporaryDirectory(prefix="irontomb-campaign-empty-") as tmp:
        empty = Path(tmp)
        try:
            require_corpus("backup", empty)
        except CampaignError as error:
            if "empty corpus" not in str(error):
                raise
        else:
            raise CampaignError("empty corpus was not detected")
    print("self-test passed: corrupt adapter and empty corpus fail closed")


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--profile", choices=sorted(PROFILES), default="pr")
    parser.add_argument("--seed", type=int, default=42)
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("--corrupt-adapter", action="store_true")
    parser.add_argument("--empty-corpus", action="store_true")
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(sys.argv[1:] if argv is None else argv)
    try:
        if args.self_test:
            self_test()
            return 0
        corpus = None
        if args.empty_corpus:
            empty = ARTIFACTS / "empty-corpus"
            empty.mkdir(parents=True, exist_ok=True)
            corpus = empty
        report = campaign(args.profile, args.seed, args.corrupt_adapter, corpus)
        print(json.dumps({"seed": report["seed"], "counts": report["counts"]}, sort_keys=True))
        return 0
    except CampaignError as error:
        print(str(error), file=sys.stderr)
        if "diverged" in str(error):
            ARTIFACTS.mkdir(parents=True, exist_ok=True)
            replica = HOST_TARGET / "debug" / "replica"
            minimized = (
                minimize(replica, args.seed, str(error), 60, args.corrupt_adapter)
                if replica.is_file()
                else {"seed": args.seed, "detail": str(error), "minimized": False}
            )
            (ARTIFACTS / "divergence.json").write_text(json.dumps(minimized, indent=2) + "\n")
        return 1


if __name__ == "__main__":
    sys.exit(main())
