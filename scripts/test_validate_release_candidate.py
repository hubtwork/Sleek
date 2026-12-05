import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

CHECK = Path(__file__).with_name("validate_release_candidate.sh").resolve()
REPO = "hubtwork/Sleek"


class ReleaseCandidateTest(unittest.TestCase):
    def test_publication_requires_the_exact_two_parent_rc_merge(self):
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
            (repo / "Cargo.toml").write_text(
                '[package]\nname="sleek"\nversion="0.1.1"\nedition="2021"\n',
                encoding="utf-8",
            )
            (repo / "src").mkdir()
            (repo / "src/main.rs").write_text("fn main() {}\n", encoding="utf-8")
            base = commit("base")
            git("switch", "-c", "develop")
            (repo / "README.md").write_text("candidate\n", encoding="utf-8")
            candidate = commit("candidate")
            git("switch", "main")
            git("merge", "--no-ff", "-m", "RC", "develop")
            merged = git("rev-parse", "HEAD")
            (repo / "next.txt").write_text("main has advanced\n", encoding="utf-8")
            git("update-ref", "refs/remotes/origin/main", commit("next"))
            git("checkout", "--detach", merged)

            event_file, output = repo / "event.json", repo / "output.txt"
            payload = {
                "action": "closed",
                "pull_request": {
                    "merged": True, "merge_commit_sha": merged,
                    "head": {"ref": "develop", "sha": candidate, "repo": {"full_name": REPO}},
                    "base": {"ref": "main", "repo": {"full_name": REPO}},
                },
            }

            def invoke(event="pull_request_target", ref="refs/heads/main", sha=merged,
                       enabled="true"):
                event_file.write_text(json.dumps(payload), encoding="utf-8")
                output.unlink(missing_ok=True)
                result = subprocess.run(
                    ["bash", str(CHECK)], cwd=repo, capture_output=True, text=True,
                    env={**os.environ, "GITHUB_EVENT_NAME": event, "GITHUB_REF": ref,
                         "GITHUB_SHA": sha, "GITHUB_REPOSITORY": REPO,
                         "GITHUB_EVENT_PATH": str(event_file), "GITHUB_OUTPUT": str(output),
                         "RC_PUBLISH_ENABLED": enabled},
                )
                return result, output.read_text() if output.exists() else ""

            result, proof = invoke()
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(proof, f"tag=v0.1.1\ncommit={merged}\npublish=true\n")

            result, proof = invoke(enabled="")
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(proof, f"tag=v0.1.1\ncommit={merged}\npublish=false\n")

            result, proof = invoke(event="workflow_dispatch", ref="refs/heads/develop")
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(proof, f"tag=v0.1.1\ncommit={merged}\npublish=false\n")

            pr = payload["pull_request"]
            for data, key, invalid in (
                (pr, "merged", False),
                (pr["head"], "ref", "feature/demo"),
                (pr["head"]["repo"], "full_name", "someone/fork"),
                (pr, "merge_commit_sha", candidate),
            ):
                with self.subTest(field=key):
                    previous = data[key]
                    data[key] = invalid
                    result, proof = invoke()
                    self.assertNotEqual(result.returncode, 0)
                    self.assertEqual(proof, "")
                    data[key] = previous

            git("checkout", "--detach", candidate)
            pr["merge_commit_sha"] = candidate
            result, proof = invoke()
            self.assertIn("must use a merge commit", result.stderr)
            self.assertEqual(proof, "")

            git("checkout", "--detach", merged)
            pr["merge_commit_sha"] = merged
            git("update-ref", "refs/remotes/origin/main", base)
            result, proof = invoke()
            self.assertIn("not in origin/main", result.stderr)
            self.assertEqual(proof, "")

            for event, ref in (("push", "refs/tags/v0.1.1"),
                               ("workflow_dispatch", "refs/heads/feature/demo")):
                with self.subTest(event=event):
                    result, proof = invoke(event=event, ref=ref)
                    self.assertNotEqual(result.returncode, 0)
                    self.assertEqual(proof, "")


if __name__ == "__main__":
    unittest.main()
