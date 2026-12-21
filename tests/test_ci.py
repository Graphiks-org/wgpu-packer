import json
import os
import re
import sys
import unittest

sys.path.insert(0, os.path.dirname(__file__))
import matrix

try:
    import yaml
except ImportError:
    yaml = None


@unittest.skipIf(yaml is None, "pyyaml missing: pip install pyyaml")
class CI(unittest.TestCase):
    def setUp(self):
        with open(".github/workflows/build.yml") as f:
            self.wf = yaml.safe_load(f)

    def test_matrix_covers_all_ten_targets(self):
        build = self.wf["jobs"]["build"]
        entries = {inc["target"] for inc in build["strategy"]["matrix"]["include"]}
        expected = {t["kotlinTarget"] for t in matrix.load()["targets"] if t["status"] == "v1"}
        self.assertEqual(entries, expected)

    def test_oracles_on_three_hosts_both_profiles(self):
        for host in ("oracle_macos", "oracle_linux", "oracle_windows"):
            self.assertIn(host, self.wf["jobs"])
            runs = str(self.wf["jobs"][host]["steps"])
            self.assertIn("cargo test ", runs)
            self.assertIn("--release", runs)

    def test_oracles_run_on_an_ios_simulator(self):
        job = self.wf["jobs"]["oracle_ios_simulator"]
        self.assertEqual("macos-15", job["runs-on"])
        steps = str(job["steps"])
        self.assertIn("aarch64-apple-ios-sim", steps)
        self.assertIn("scripts/test-ios-simulator.sh", steps)

    def test_carried_patches_are_checked_in_ci(self):
        runs = str(self.wf["jobs"]["oracle_linux"]["steps"])
        self.assertIn("tests/test_patches.py", runs)

    def test_simulator_script_boots_a_simulator_and_spawns_the_test_executables(self):
        with open("scripts/test-ios-simulator.sh") as f:
            script = f.read()
        self.assertIn("simctl boot ", script)
        self.assertIn("simctl spawn ", script)
        self.assertIn("--no-run", script)
        # The CI forces cargo's colour on: its codes precede the executable
        # lines, so the script must ask for plain text itself.
        self.assertIn("CARGO_TERM_COLOR=never", script)

    def test_release_workflow_gated_on_tag_and_build(self):
        # Publication lives in its own workflow now, triggered by the `build`
        # run completing: artifacts are run-scoped, so a push-on-tag workflow
        # cannot see them. The tag is read from workflow_run.head_branch.
        with open(".github/workflows/release.yml") as f:
            rel = yaml.safe_load(f)
        # pyyaml parses the `on:` key as the boolean True (YAML 1.1)
        trigger = rel.get("on", rel.get(True))
        self.assertEqual(trigger["workflow_run"]["workflows"], ["build"])
        self.assertEqual(trigger["workflow_run"]["types"], ["completed"])
        guard = rel["jobs"]["release"]["if"]
        self.assertIn("conclusion == 'success'", guard)
        # Without this test, a workflow_dispatch run on a v... branch would publish.
        self.assertIn("github.event.workflow_run.event == 'push'", guard)
        self.assertIn("startsWith(github.event.workflow_run.head_branch, 'v')", guard)
        # The download must target the triggering run, and the checkout its revision.
        # We inspect the parsed structure (str() of a YAML dict uses single
        # quotes, so `run-id: ...` would never appear there literally).
        steps = rel["jobs"]["release"]["steps"]
        downloads = [s for s in steps if s.get("uses", "").startswith("actions/download-artifact")]
        self.assertEqual(len(downloads), 1)
        self.assertEqual(downloads[0]["with"]["run-id"], "${{ github.event.workflow_run.id }}")
        checkouts = [s for s in steps if s.get("uses", "").startswith("actions/checkout")]
        self.assertEqual(len(checkouts), 1)
        self.assertEqual(checkouts[0]["with"]["ref"], "${{ github.event.workflow_run.head_branch }}")
        # `build` must still run on tag pushes, or workflow_run never fires.
        build_trigger = self.wf.get("on", self.wf.get(True))
        self.assertIn("v*", build_trigger["push"]["tags"])

    def test_cross_link_test_in_build_job(self):
        runs = str(self.wf["jobs"]["build"]["steps"])
        self.assertIn("cross-link-test", runs)
        script = open("scripts/cross-link-test.sh").read()
        self.assertIn("headers_compile.c", script)  # embedded C translation unit
        self.assertIn("link_main.c", script)

    def test_shared_packaging_covers_every_shared_target(self):
        # The `package.sh <target> shared` step gates on a hardcoded fromJSON
        # allowlist. It must name exactly the v1 targets whose matrix linkage
        # includes "shared": a target declared shared but missing from the list
        # silently ships no archive at all (the androidNative gap), and a
        # static-only target on the list would make package.sh fail (no
        # shared:* case matches a static-only triple kind it never builds).
        steps = [
            s for s in self.wf["jobs"]["build"]["steps"]
            if s.get("run", "").strip().endswith("shared")
        ]
        self.assertEqual(len(steps), 1, "exactly one shared packaging step expected")
        guard = steps[0]["if"]
        match = re.search(r"fromJSON\('(\[[^\]]*\])'\)", guard)
        self.assertIsNotNone(match, f"no fromJSON allowlist found in: {guard}")
        allowlist = set(json.loads(match.group(1)))
        expected = {
            t["kotlinTarget"]
            for t in matrix.load()["targets"]
            if t["status"] == "v1" and "shared" in t.get("linkages", ["static", "shared"])
        }
        self.assertEqual(allowlist, expected)


unittest.main()
