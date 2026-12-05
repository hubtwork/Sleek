import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

CHECK = Path(__file__).with_name("validate_release_candidate.sh").resolve()
REPO = "hubtwork/Sleek"


class ReleaseCandidateTest(unittest.TestCase):
    def test_release_uses_the_successful_main_attempt_and_exact_merged_rc(self):
        with tempfile.TemporaryDirectory() as directory:
            repo = Path(directory)

            def git(*args):
                return subprocess.check_output(
                    ["git", "-c", "user.name=Fixture", "-c",
                     "user.email=fixture@example.test", *args],
                    cwd=repo, text=True, stderr=subprocess.STDOUT,
                ).strip()

            def commit(name):
                git("add", "--all")
                git("commit", "-qm", name)
                return git("rev-parse", "HEAD")

            git("init", "--quiet", "--initial-branch=main")
            manifest = repo / "Cargo.toml"
            manifest.write_text('[workspace.package]\nversion = "0.1.1"\n', encoding="utf-8")
            base = commit("base")
            git("switch", "-c", "develop")
            (repo / "README.md").write_text("candidate\n", encoding="utf-8")
            candidate = commit("candidate")
            git("switch", "main")
            git("merge", "--no-ff", "-m", "RC", "develop")
            merged = git("rev-parse", "HEAD")

            manifest.write_text('[workspace.package]\nversion = "0.1.2"\n', encoding="utf-8")
            trusted = commit("workflow checkout and main have advanced")
            git("update-ref", "refs/remotes/origin/main", trusted)

            api = repo / "api"
            api.mkdir()
            fake_gh = api / "gh"
            fake_gh.write_text(
                '#!/bin/bash\nset -euo pipefail\n'
                'case "${*: -1}" in\n'
                '  repos/hubtwork/Sleek/actions/workflows/ci.yml) cat "$RC_FIXTURE/workflow.json";;\n'
                '  repos/hubtwork/Sleek/actions/runs/71/attempts/2) cat "$RC_FIXTURE/run.json";;\n'
                '  repos/hubtwork/Sleek/actions/runs/71/attempts/2/jobs\\?per_page=100) cat "$RC_FIXTURE/jobs.json";;\n'
                '  repos/hubtwork/Sleek/commits/*/pulls\\?per_page=100) cat "$RC_FIXTURE/pulls.json";;\n'
                '  *) exit 42;;\n'
                'esac\n',
                encoding="utf-8",
            )
            fake_gh.chmod(0o755)
            workflow = {"id": 42, "name": "Rust CI", "path": ".github/workflows/ci.yml",
                        "state": "active"}
            run = {
                "id": 71, "run_attempt": 2, "workflow_id": 42, "event": "push",
                "head_branch": "main", "head_sha": merged, "status": "completed",
                "conclusion": "success", "repository": {"full_name": REPO},
                "head_repository": {"full_name": REPO},
            }
            gate = {"name": "CI gate", "status": "completed", "conclusion": "success"}
            payload = {"action": "completed", "workflow_run": dict(run)}
            pull = {
                "merged_at": "2026-01-01T00:00:00Z", "merge_commit_sha": merged,
                "head": {"ref": "develop", "sha": candidate, "repo": {"full_name": REPO}},
                "base": {"ref": "main", "repo": {"full_name": REPO}},
            }

            def invoke(event="workflow_run", ref="refs/heads/develop", enabled="true"):
                event_file, output = api / "event.json", api / "output.txt"
                for name, data in (("event", payload), ("workflow", workflow),
                                   ("run", run), ("jobs", {"jobs": [gate]}), ("pulls", [pull])):
                    (api / f"{name}.json").write_text(json.dumps(data), encoding="utf-8")
                output.unlink(missing_ok=True)
                result = subprocess.run(
                    ["bash", str(CHECK)], cwd=repo, capture_output=True, text=True,
                    env={**os.environ, "GITHUB_EVENT_NAME": event, "GITHUB_REF": ref,
                         "GITHUB_SHA": trusted, "GITHUB_REPOSITORY": REPO,
                         "GITHUB_EVENT_PATH": str(event_file), "GITHUB_OUTPUT": str(output),
                         "RC_PUBLISH_ENABLED": enabled, "RC_FIXTURE": str(api),
                         "PATH": f"{api}{os.pathsep}{os.environ['PATH']}"},
                )
                return result, output.read_text() if output.exists() else ""

            for event, enabled, selected, version, published in (
                ("workflow_run", "true", merged, "0.1.1", "true"),
                ("workflow_run", "", merged, "0.1.1", "false"),
                ("workflow_dispatch", "true", trusted, "0.1.2", "false"),
            ):
                with self.subTest(event=event, enabled=enabled):
                    result, proof = invoke(event=event, enabled=enabled)
                    self.assertEqual(result.returncode, 0, result.stderr)
                    self.assertEqual(proof, f"tag=v{version}\ncommit={selected}\npublish={published}\n")

            for data, key, invalid in (
                (payload["workflow_run"], "event", "pull_request"),
                (payload["workflow_run"], "head_branch", "develop"),
                (payload["workflow_run"], "head_repository", {"full_name": "someone/fork"}),
                (workflow, "id", 7),
                (run, "run_attempt", 1),
                (run, "head_sha", base),
                (run, "conclusion", "failure"),
                (gate, "conclusion", "skipped"),
                (pull, "merged_at", None),
                (pull, "merge_commit_sha", base),
                (pull["head"], "sha", base),
                (pull["head"], "ref", "feature/demo"),
                (pull["head"], "repo", {"full_name": "someone/fork"}),
            ):
                with self.subTest(field=key, invalid=invalid):
                    original = data[key]
                    data[key] = invalid
                    result, proof = invoke()
                    self.assertNotEqual(result.returncode, 0)
                    self.assertEqual(proof, "")
                    data[key] = original

            for event, ref in (("push", "refs/heads/main"),
                               ("workflow_dispatch", "refs/heads/feature/demo")):
                result, proof = invoke(event=event, ref=ref)
                self.assertNotEqual(result.returncode, 0)
                self.assertEqual(proof, "")

            payload["workflow_run"]["head_sha"] = run["head_sha"] = candidate
            result, proof = invoke()
            self.assertIn("two-parent merge commit", result.stderr)
            self.assertEqual(proof, "")
            payload["workflow_run"]["head_sha"] = run["head_sha"] = merged

            git("update-ref", "refs/remotes/origin/main", base)
            result, proof = invoke()
            self.assertIn("not in origin/main", result.stderr)
            self.assertEqual(proof, "")


if __name__ == "__main__":
    unittest.main()
