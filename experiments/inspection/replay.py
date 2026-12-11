"""Replay synthetic pinned inspection cases against a supplied Sleek executable."""
import argparse
import json
import os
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


def replay(binary, output, root):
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
    results = []
    for name, prompt, op, operand, flags, sources, truncated in CASES:
        requested = "0" * 40 if name == "unavailable" else pin
        args = [op, "demo", requested, operand, *flags]
        start = perf_counter_ns()
        run = cli(*args)
        elapsed = perf_counter_ns() - start
        for stream in ("stdout", "stderr"):
            (output / f"{name}.{stream}").write_bytes(getattr(run, stream))
        row = dict(case=name, prompt=prompt, argv=["project", *args, "--json"],
                   commit=requested, exit_code=run.returncode,
                   stdout_bytes=len(run.stdout), stderr_bytes=len(run.stderr),
                   elapsed_ns=elapsed)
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


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("output", type=Path, help="new directory for synthetic evidence")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as scratch:
        replay(args.binary.resolve(), args.output.resolve(), Path(scratch))
