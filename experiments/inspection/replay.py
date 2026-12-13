"""Replay synthetic pinned inspection cases against a supplied Sleek executable."""
import argparse
import hashlib
import json
import os
import re
import subprocess
import tempfile
from pathlib import Path
from time import perf_counter_ns


ACTIVE = "active/routing.txt"
ARCHIVE = "archive[old]/routing.txt"
LIMITS = "policy/limits.txt"
LONG = "examples/bulk.txt"
FILES = {
    ACTIVE: "Active routing\nroute = amber\npolicy = amber\n",
    ARCHIVE: "Archived routing\nroute = violet\n",
    LIMITS: "Policy table\namber permits 7 retries\nviolet permits 2 retries\n",
    LONG: "".join(f"sample {i:02d} " + 'x' * 256 + "\n" for i in range(36)),
}
# Expected source coordinates are independent of the CLI response.
CASES = [
    ("narrow", "Which policy does active routing select?", "search", "policy =", [],
     [(ACTIVE, 3)], False),
    ("cross-route", "How many retries does the active route allow? Find its key.",
     "search", "route = amber", [], [(ACTIVE, 2)], False),
    ("cross-limit", "Resolve the active key in the policy table.",
     "search", "amber permits", [], [(LIMITS, 2)], False),
    ("ambiguous", "Which route is active and which is archived?", "search", "route =",
     [], [(ACTIVE, 2), (ARCHIVE, 2)], False),
    ("absent", "Does the snapshot mention cobalt?", "search", "cobalt", [], [], False),
    ("truncated", "Show the first route match. Is it exhaustive?", "search", "route =",
     ["--limit", "1"], [(ACTIVE, 2)], True),
    ("long", "Read the complete bulk example.", "read", LONG, [], [], False),
    ("dirty", "Read active routing after a conflicting local edit.", "read", ACTIVE,
     [], [], False),
    ("unavailable", "Read active routing at the unavailable pin.", "read", ACTIVE,
     [], [], False),
]


def replay(binary, output, root, attempts=False, long_line=False):
    env = {k: os.environ[k] for k in ("PATH", "SystemRoot", "WINDIR", "TMP", "TEMP")
           if k in os.environ}
    home = root / "home"
    home.mkdir()
    env.update(HOME=str(home), USERPROFILE=str(home), SLEEK_HOME=str(home / ".sleek"),
               GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull,
               GIT_ALLOW_PROTOCOL="file", LC_ALL="C",
               GIT_AUTHOR_NAME="Fixture", GIT_COMMITTER_NAME="Fixture",
               GIT_AUTHOR_EMAIL="fixture@example.invalid",
               GIT_COMMITTER_EMAIL="fixture@example.invalid",
               GIT_AUTHOR_DATE="2000-01-01T00:00:00Z",
               GIT_COMMITTER_DATE="2000-01-01T00:00:00Z")
    repo = root / "source"
    repo.mkdir()

    def git(*args):
        return subprocess.check_output(["git", *args], cwd=repo, env=env)

    git("init", "-q", "--template=", "--object-format=sha1", "-b", "trunk")
    git("config", "core.autocrlf", "false")
    git("config", "core.filemode", "false")
    for path, body in FILES.items():
        target = repo / path
        target.parent.mkdir(exist_ok=True)
        target.write_bytes(body.encode())
    git("add", "--", ".")
    git("commit", "-qm", "Frozen inspection fixture v1")
    pin = git("rev-parse", "HEAD").decode().strip()
    if pin != "f9f2f266b7097d9ce9bca9f8c8203e2d65531e8d":
        raise ValueError(f"fixture identity changed: {pin}")
    (repo / ACTIVE).write_bytes(b"dirty routing\nroute = cobalt\n")

    def cli(*args):
        return subprocess.run([binary, "project", *args, "--json"], cwd=root,
                              env=env, capture_output=True)

    registered = cli("add", "demo", "--description", "Synthetic fixture",
                     "--local", str(repo), "--branch", "trunk")
    if registered.returncode:
        raise ValueError(registered.stdout + registered.stderr)
    inspected = cli("inspect", "demo")
    inspected.check_returncode()
    if json.loads(inspected.stdout)["commit"] != pin:
        raise ValueError("inspection pin differs from fixture commit")
    output.mkdir(parents=True, exist_ok=False)
    (output / "inspect.stdout").write_bytes(inspected.stdout)
    def measure(name, args):
        start = perf_counter_ns()
        run = cli(*args)
        elapsed = perf_counter_ns() - start
        for stream in ("stdout", "stderr"):
            (output / f"{name}.{stream}").write_bytes(getattr(run, stream))
        row = dict(case=name, argv=["project", *args, "--json"], commit=args[2],
                   exit_code=run.returncode, stdout_bytes=len(run.stdout),
                   stderr_bytes=len(run.stderr), elapsed_ns=elapsed)
        return run, row

    results = []
    for name, prompt, op, operand, flags, sources, truncated in CASES:
        requested = "0" * 40 if name == "unavailable" else pin
        run, row = measure(name, [op, "demo", requested, operand, *flags])
        row["prompt"] = prompt
        if name == "unavailable":
            passed = (run.returncode != 0 and
                      b"not reachable" in run.stdout + run.stderr)
        else:
            reply = json.loads(run.stdout)
            passed = (run.returncode == 0 and reply.get("project") == "demo"
                      and reply.get("commit") == pin)
            if op == "search":
                matches = [dict(path=p, line=n, text=FILES[p].splitlines()[n-1])
                           for p, n in sources]
                row.update(expected_matches=matches, expected_truncated=truncated)
                passed &= reply.get("matches") == matches and reply.get("truncated") is truncated
            else:
                row.update(expected_path=operand, expected_lines=len(FILES[operand].splitlines()))
                passed &= reply.get("path") == operand and reply.get("text") == FILES[operand]
        row["passed"] = passed
        results.append(row)
    (output / "results.json").write_text(json.dumps(results, indent=2) + "\n", encoding="utf-8")
    if not all(row["passed"] for row in results):
        raise SystemExit("oracle mismatch; see results.json")
    print(f"{pin}  {len(results)} retrievals passed")

    if attempts:
        with (output / "attempts.jsonl").open("x", encoding="utf-8") as journal:
            for repeat in range(1, 4):
                for recipe in ("direct", "widen", "short_window"):
                    replay_route(measure, journal, pin, repeat, recipe)

    if long_line:
        path = "asset.json"
        line = json.dumps({"tiles": ['雪/"tile".png'] * 3000, "review_key": "青🔑"},
                          ensure_ascii=False, separators=(",", ":"))
        (repo / path).write_bytes((line + "\n").encode())
        git("add", "--", path)
        git("commit", "-qm", "Frozen UTF-8 single-line manifest")
        manifest_pin = git("rev-parse", "HEAD").decode().strip()
        if manifest_pin != "e152832478ef1e98ff031cccde1771605d2dcf75":
            raise ValueError(f"manifest fixture identity changed: {manifest_pin}")
        if json.loads(cli("inspect", "demo").stdout)["commit"] != manifest_pin:
            raise ValueError("manifest inspection pin differs from fixture commit")
        (repo / path).write_text("dirty", encoding="utf-8")
        with (output / "long-line.jsonl").open("x", encoding="utf-8") as journal:
            for repeat in range(1, 4):
                replay_long_line(measure, journal, output, manifest_pin, path, line, repeat)


def replay_long_line(measure, journal, output, pin, path, line, repeat):
    budget = 4096
    # Use the known fixture coordinates independently of the search or its recovery hint.
    baseline, baseline_row = measure(f"manifest-full-read-{repeat}", ["read", "demo", pin, path])
    baseline.check_returncode()
    full = json.loads(baseline.stdout)
    if full != {"project": "demo", "commit": pin, "path": path, "text": line + "\n"}:
        raise ValueError("unqualified full read differs from the pinned fixture")
    raw_hash = hashlib.sha256(baseline.stdout).hexdigest()
    print(f"run={repeat} full_read stdout_bytes={baseline_row['stdout_bytes']} "
          f"elapsed_ns={baseline_row['elapsed_ns']} sha256={raw_hash}")
    baseline_row["stdout_sha256"] = raw_hash
    search, search_row = measure(f"manifest-search-{repeat}", [
        "search", "demo", pin, '"review_key"', "--path", path, "--limit", "1"])
    search.check_returncode()
    reply = json.loads(search.stdout)
    expected = dict(path=path, line=1, text=line)
    if (reply["project"], reply["commit"], reply["scope"], reply["matches"],
            reply["truncated"]) != ("demo", pin, path, [expected], False):
        raise ValueError("scoped search differs from the pinned single-row oracle")

    # Project the already-acquired CLI response locally. Time and count it separately.
    start = perf_counter_ns()
    hit, = reply["matches"]
    recovery = ["read", reply["project"], reply["commit"], hit["path"],
                "--lines", f"{hit['line']}-{hit['line']}"]
    envelope = dict(project=reply["project"], commit=reply["commit"], scope=reply["scope"],
                    matches=[], complete=False, reason="row_exceeds_budget",
                    first_omitted=dict(path=hit["path"], line=hit["line"]),
                    recovery=["project", *recovery, "--json"])
    bounded = (json.dumps(envelope, ensure_ascii=False, separators=(",", ":")) + "\n").encode()
    projection_ns = perf_counter_ns() - start
    if not len(bounded) <= budget < len(search.stdout):
        raise ValueError("fixture did not exercise the wire boundary")
    (output / f"manifest-omission-{repeat}.json").write_bytes(bounded)

    start = perf_counter_ns()
    source = hit["text"].encode("utf-8")
    literal = b'"review_key"'
    anchor = source.index(literal)
    excerpt = excerpt_wire(source, literal, anchor, reply["project"], pin, hit, envelope["recovery"])
    excerpt_ns = perf_counter_ns() - start
    if len(excerpt) > budget:
        raise ValueError("projected excerpt exceeds the wire allowance")
    (output / f"manifest-excerpt-{repeat}.json").write_bytes(excerpt)
    emitted = json.loads(excerpt)
    # Frozen half-open offsets refer to the original line, excluding its LF.
    if (emitted["start_byte"], emitted["end_byte"], anchor) != (56976, 57034, 57011):
        raise ValueError("excerpt offsets differ from the frozen source oracle")
    if emitted["text"].encode() != line.encode()[56976:57034]:
        raise ValueError("emitted excerpt bytes differ from pinned source")
    key_field = '"review_key":"青🔑"'
    if key_field not in emitted["text"] or emitted["omitted_prefix_bytes"] == 0:
        raise ValueError("excerpt must show the exact key and omit part of the tile array")
    command = emitted["recovery"]
    if command != json.loads(bounded)["recovery"]:
        raise ValueError("projections disagree on the pinned recovery command")
    read, read_row = measure(f"manifest-recovery-{repeat}", command[1:-1])
    read.check_returncode()
    result = json.loads(read.stdout)
    if (result["project"], result["commit"], result["path"], result["actual"],
            result["text"].encode()) != ("demo", pin, path, {"start": 1, "end": 1},
                                         (line + "\n").encode()):
        raise ValueError("recovered source differs from the pinned oracle")
    manifest = json.loads(result["text"])
    if manifest["review_key"] != "青🔑" or len(manifest["tiles"]) != 3000:
        raise ValueError("recovered value differs from the task oracle")
    repeated = replay_repeated(measure, output, pin, path, line, repeat, command, budget)
    journal.write(json.dumps(dict(repeat=repeat, repeated_literal=repeated, source_row_bytes=len(line.encode()),
                                  budget=budget, baseline=baseline_row, search=search_row, recovery=read_row,
                                  omission_bytes=len(bounded), projection_ns=projection_ns,
                                  excerpt_bytes=len(excerpt), excerpt_ns=excerpt_ns,
                                  tasks={"exact_key": {"omission": False, "excerpt": True, "full": True},
                                         "key_and_tile_count": {"omission": False, "excerpt": False,
                                                                "full": True}},
                                  omission_complete=False, recovery_complete=True)) + "\n")
    journal.flush()


def excerpt_wire(source, literal, anchor, project, pin, hit, recovery):
    # Use a small radius to exercise a cut inside a multibyte character.
    first = max(0, anchor - 36)
    end = min(len(source), anchor + len(literal) + 36)
    while first < anchor and source[first] & 0xc0 == 0x80:
        first += 1
    while end < len(source) and source[end] & 0xc0 == 0x80:
        end -= 1
    candidate = dict(project=project, commit=pin, path=hit["path"],
                     line=hit["line"], complete=False, start_byte=first, end_byte=end,
                     omitted_prefix_bytes=first, omitted_suffix_bytes=len(source) - end,
                     text=source[first:end].decode("utf-8"), recovery=recovery)
    return (json.dumps(candidate, ensure_ascii=False, separators=(",", ":")) + "\n").encode()


def replay_repeated(measure, output, pin, path, line, repeat, recovery, budget):
    literal = "雪"
    run, row = measure(f"repeated-search-{repeat}", [
        "search", "demo", pin, literal, "--path", path, "--limit", "1"])
    run.check_returncode()
    reply = json.loads(run.stdout)
    hit, = reply["matches"]
    if (reply["project"], reply["commit"], reply["scope"], reply["truncated"], hit) != (
            "demo", pin, path, False, {"path": path, "line": 1, "text": line}):
        raise ValueError("repeated literal must yield one complete pinned matching line")

    source = hit["text"].encode()
    needle = literal.encode()
    offsets = [match.start() for match in re.finditer(re.escape(needle), source)]
    if offsets != list(range(11, 57011, 19)):
        raise ValueError("occurrences differ from the frozen byte-coordinate oracle")

    def wire(value):
        return (json.dumps(value, ensure_ascii=False, separators=(",", ":")) + "\n").encode()

    provenance = dict(project=reply["project"], commit=pin, path=path, line=1,
                      literal=literal, offset_unit="utf8_bytes_from_line_start")
    count = wire(dict(provenance, task="count", complete=True, count=len(offsets)))
    exhaustive = wire(dict(provenance, task="all_offsets", complete=True, offsets=offsets))
    refused = wire(dict(provenance, task="all_offsets", complete=False,
                        reason="output_exceeds_budget", required_bytes=len(exhaustive),
                        budget_bytes=budget, recovery=recovery))
    first = excerpt_wire(source, needle, offsets[0], "demo", pin, hit, recovery)
    last = excerpt_wire(source, needle, offsets[-1], "demo", pin, hit, recovery)
    outputs = {"first": first, "last": last, "count": count, "all_offsets": refused}
    if len(exhaustive) <= budget or any(len(data) > budget for data in outputs.values()):
        raise ValueError("frozen occurrence tasks no longer straddle the wire budget")
    for name, data in outputs.items():
        (output / f"repeated-{repeat}-{name}.json").write_bytes(data)
    return dict(search=row, actual_matching_lines=len(reply["matches"]), occurrences=len(offsets),
                offset_array_bytes=len(wire(offsets)), exhaustive_required_bytes=len(exhaustive),
                projected_bytes={name: len(data) for name, data in outputs.items()})


def replay_route(measure, journal, pin, repeat, recipe):
    """Identify the active route and its policy, citing both committed lines."""
    attempt = 0

    def record(args, reason, expected, outcome):
        nonlocal attempt
        attempt += 1
        name = f"route-{repeat}-{recipe}-{attempt}"
        run, row = measure(name, [args[0], "demo", pin, *args[1:]])
        wire = (json.dumps(expected, sort_keys=True, separators=(",", ":")) + "\n").encode()
        passed = run.returncode == 0 and run.stdout == wire and not run.stderr
        row.update(task_id="active-route-and-policy", recipe=recipe, repeat=repeat,
                   attempt=attempt, reason=reason, expected_stdout_bytes=len(wire),
                   outcome=outcome if passed else "oracle_failure", passed=passed)
        journal.write(json.dumps(row) + "\n")
        journal.flush()
        if not passed:
            raise SystemExit(f"{name}: oracle mismatch; see attempts.jsonl and raw streams")
        return json.loads(run.stdout)

    def search(scope, reason):
        args = ["search", "route = amber"]
        hits = [] if scope == ARCHIVE else [
            {"path": ACTIVE, "line": 2, "text": "route = amber"}]
        expected = dict(project="demo", commit=pin, matches=hits, truncated=False)
        if scope:
            args.extend(["--path", scope])
            expected["scope"] = scope
        return record(args, reason, expected, "hit" if hits else "no_hit")

    result = search(ARCHIVE if recipe == "widen" else ACTIVE, "initial")
    if not result["matches"]:
        result = search(None, "widen")
    hit, = result["matches"]
    start = hit["line"]
    end = start if recipe == "short_window" else start + 1
    extent = dict(start=start, end=end)
    text = "".join(FILES[ACTIVE].splitlines(keepends=True)[start - 1:end])
    complete = text == "route = amber\npolicy = amber\n"
    expected = dict(project="demo", commit=pin, path=ACTIVE, text=text,
                    actual=extent, requested=extent, has_before=True, eof=end == 3)
    record(["read", hit["path"], "--lines", f"{start}-{end}"], "follow_up",
           expected, "correct" if complete else "evidence_missing")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("output", type=Path, help="new directory for synthetic evidence")
    parser.add_argument("--attempts", action="store_true",
                        help="also replay multi-command recipes (requires --path and --lines)")
    parser.add_argument("--long-line", action="store_true",
                        help="compare a simulated whole-row omission with real pinned recovery")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as scratch:
        replay(args.binary.resolve(), args.output.resolve(), Path(scratch), args.attempts, args.long_line)
