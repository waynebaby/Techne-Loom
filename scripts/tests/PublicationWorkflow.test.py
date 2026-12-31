"""Check the actual beta DAG without invoking any provider, credential or upload action."""
import json
import re
import shutil
import subprocess
import sys
import tempfile
import textwrap
import unittest
from pathlib import Path

WORKFLOWS = Path(__file__).resolve().parents[2] / ".github/workflows"
BETA = (WORKFLOWS / "publish-development.yml").read_text()
RUST = (WORKFLOWS / "rust-runtime-ci.yml").read_text()


def job(text, name):
    body = text.split(f"\n  {name}:\n", 1)[1]
    return re.split(r"\n  [a-z0-9-]+:\n", body, maxsplit=1)[0]


class BetaWorkflowTests(unittest.TestCase):
    def test_refresh_keeps_the_apphost_quote_intact_for_both_routes_and_channels(self):
        skills = WORKFLOWS.parents[1] / ".agents/skills"
        for branch in ("development", "main"):
            workflow = (WORKFLOWS / f"publish-{branch}.yml").read_text(encoding="utf-8")
            start = workflow.index("apphost_route_block = ")
            block = workflow[start:workflow.index("])", start) + len("])")]
            for module, skill in (("agent", "loom-plan-execution"), ("skill", "loom-skill-enhancement")):
                with self.subTest(branch=branch, module=module):
                    context = dict(module_route=module, apphost_start_marker="start", apphost_end_marker="end")
                    exec(block, context)
                    _, paragraph, _ = context["apphost_route_block"].splitlines()
                    page = (skills / skill / "reference/packages.released.md").read_text(encoding="utf-8")
                    original = page.split("<!-- runtime-apphost-invocation:start -->")[1].splitlines()[1]
                    self.assertIn(f"`loom {module}`", original)
                    self.assertIn(original.split(" Set `LOOM_NO_COMPAT_HINT=1`")[0], paragraph)
                    self.assertEqual(paragraph.count("LOOM_NO_COMPAT_HINT=1"), 1)

    def test_stable_refresh_updates_file_names_as_well_as_version_directories(self):
        workflow = (WORKFLOWS / "publish-main.yml").read_text(encoding="utf-8")
        pattern = re.search('released_version_pattern = r"([^"]+)"', workflow).group(1)
        source = workflow[workflow.index("          def replace_active_version_literals("):
                          workflow.index("          released_index_paths = [")]
        namespace = {"re": re}
        exec(textwrap.dedent(source), namespace)
        refresh = namespace["replace_active_version_literals"]
        for literal in [
            "/0.5.9/pkg.0.5.9.nupkg",
            "<PackageId>.0.5.9.nupkg",
            "Techne.Loom.Runtime.linux-x64.0.5.9.nupkg.sha512",
            "`dotnet add package Techne.Loom.Abstractions --version 0.5.9`",
        ]:
            with self.subTest(literal=literal):
                self.assertEqual(refresh(literal, pattern, "1.23.45"), literal.replace("0.5.9", "1.23.45"))
        for pinned in ["0.5.0-beta", "0.5.9-beta.nupkg", "0.5.9.1", "v0.5.9",
                       "12.34.56.78", "pkg.0.5.9.1.nupkg", "bad: pkg.0.5.9.nupkg"]:
            self.assertEqual(refresh(pinned, pattern, "1.23.45"), pinned)

    def test_dependency_failure_prevents_login(self):
        body = job(BETA, "publish")
        headers, steps = body.split("    steps:\n", 1)
        # A normal Actions job with no explicit conditional requires success of all needs.
        self.assertNotRegex(headers, r"(?m)^    if:")
        needs = re.search(r"(?m)^    needs: \[(.+)\]$", headers).group(1).split(", ")
        expected = {"version", "managed-tests", "rust-candidate", "runtime-packages", "abstractions-package"}
        self.assertEqual(set(needs), expected)
        for failed in expected:
            with self.subTest(failed=failed):
                results = {name: name != failed for name in expected}
                self.assertFalse(all(results[n] for n in needs))
        self.assertEqual(BETA.count("uses: NuGet/login@"), 1)
        self.assertLess(steps.index("scripts/PublicationGate.py"), steps.index("uses: NuGet/login@"))
        self.assertEqual(steps.count("if: steps.preflight.outputs.required == 'true'"), 2)
        self.assertIn("contents: read", job(BETA, "managed-tests"))
        self.assertNotIn("id-token:", BETA.split("\n  publish:\n")[0])
        self.assertIn("needs: version", job(BETA, "managed-tests"))
        self.assertIn("dotnet test Techne.Loom.sln", job(BETA, "managed-tests"))

    def test_development_push_builds_the_matrix_once_and_keeps_pr_checks(self):
        triggers = RUST.split("\npermissions:", 1)[0]
        push, pr = triggers.split("\n  pull_request:", 1)
        self.assertNotRegex(push, r"(?m)^      - development$")
        self.assertIn("      - development", pr)
        self.assertIn("  workflow_call:", triggers)
        self.assertIn("uses: ./.github/workflows/rust-runtime-ci.yml", job(BETA, "rust-candidate"))
        self.assertIn("scripts/RunOfflineTests.py", job(RUST, "version"))

    def test_post_upload_checks_do_not_wait_on_a_separate_visibility_barrier(self):
        publish = job(BETA, "publish")
        self.assertIn("--require-complete --wait-seconds 3600", publish)
        self.assertNotIn("VerifyNuGetPackagePublication.py", publish)
        self.assertLess(publish.index("--require-complete"), publish.index("gh release create"))

    def test_candidate_origin_and_promotion_order(self):
        self.assertNotIn("dotnet pack ", BETA)
        self.assertIn("candidate-pair-${{ matrix.rid }}", job(BETA, "runtime-packages"))
        self.assertIn("candidate-pair-linux-x64", job(BETA, "abstractions-package"))
        self.assertIn("scripts/PublicationResume.py prepare", job(RUST, "closure"))
        publish = job(BETA, "publish")
        ordering = ["name: package-evidence", "--previous artifacts/previous", "NuGet/login@",
                    ">> artifacts/publication/attempted.txt", "dotnet nuget push",
                    "done < artifacts/publication/preflight/missing.txt", "--require-complete",
                    "gh release create", "gh release download", 'cmp "$original"', "Refresh README"]
        indices = [publish.index(part) for part in ordering]
        self.assertEqual(indices, sorted(indices))
        self.assertEqual(publish.count("dotnet nuget push"), 1)
        self.assertNotIn("--skip-duplicate", publish)
        self.assertIn("beta-attempt-${{ github.run_attempt }}", publish)


class RefreshFixture:
    """Run only the offline Markdown generator and its validator in a scratch tree."""

    workflow = BETA
    channel = "beta"
    # A version containing 17 must not mask an incorrect package count.
    version = "2.34.17-beta"
    refresh = "Refresh README release notes"
    verify = "Verify generated 17-package beta indexes and stable release-set scope"

    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)
        repository = WORKFLOWS.parents[1]
        manifest = json.loads((repository / "release-set.json").read_text(encoding="utf-8"))
        self.beta = [Path(path) for path in manifest["channels"]["beta"]["package_index_paths"]]
        self.stable = [Path(path) for path in manifest["channels"]["released"]["package_index_paths"]]
        self.readmes = [Path("README.md"), Path("README.zh-CN.md")]
        for path in self.readmes + self.beta + self.stable + [Path("release-set.json")]:
            (self.root / path).parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(repository / path, self.root / path)

        rids = manifest["packages"]["runtime"]["rids"]
        managed = [f"Techne.Loom.Runtime.{rid}" for rid in rids]
        rust = [f"Techne.Loom.Runtime.Rust.{rid}" for rid in rids]
        sdk = "Techne.Loom.Abstractions"
        self.expected = managed + rust + [sdk]
        self.assertEqual(len(set(self.expected)), 17)
        # The publisher checks this legacy .NET view separately from the 17-package evidence.
        active = self.root / "artifacts/active-nuget"
        active.mkdir(parents=True)
        for package in managed + [sdk]:
            (active / f"{package}.{self.version}.nupkg").touch()

    def offline_step(self, name, error=None, **overrides):
        step = job(self.workflow, "publish").split(f"      - name: {name}\n", 1)[1].split("\n      - name:", 1)[0]
        body = step.split("<<'PY'\n", 1)[1].split("\n          PY\n", 1)[0]
        script = self.root / "offline.py"
        script.write_text(textwrap.dedent(body), encoding="utf-8")
        env = dict(CHANNEL=self.channel, PACKAGE_VERSION=self.version, README_YEAR_ZH="2030",
                   README_MONTH_NUMBER_ZH="03", README_MONTH_EN="March 2030", PYTHONUTF8="1")
        env.update(overrides)
        completed = subprocess.run([sys.executable, str(script)], cwd=self.root, env=env,
                                   capture_output=True, text=True, encoding="utf-8", timeout=15)
        if error is None:
            self.assertEqual(completed.returncode, 0, completed.stderr)
        else:
            self.assertNotEqual(completed.returncode, 0)
            self.assertIn(error, completed.stderr)

    def snapshot(self, paths):
        return {path: (self.root / path).read_bytes() for path in paths}

    def test_release_note_links_resolve_in_both_languages(self):
        self.offline_step(self.refresh)
        for readme, suffix in zip(self.readmes, ("", ".zh-CN")):
            with self.subTest(page=readme, channel=self.channel):
                name = f"packages.{self.channel}{suffix}.md"
                note = (self.root / readme).read_text(encoding="utf-8").split("<!-- release-notes:end -->")[0]
                self.assertIn(f"[`{name}`]({name})", note)
                self.assertTrue((self.root / name).is_file())

    def test_verify_rejects_stale_cross_channel_and_wrong_language_links(self):
        self.offline_step(self.refresh)
        alternate = "released" if self.channel == "beta" else "beta"
        for readme, suffix in zip(self.readmes, ("", ".zh-CN")):
            path = self.root / readme
            original = path.read_text(encoding="utf-8")
            name = f"packages.{self.channel}{suffix}.md"
            wrong_language = "" if suffix else ".zh-CN"
            for wrong in (f"packages.stable{suffix}.md", f"packages.{alternate}{suffix}.md",
                          f"packages.{self.channel}{wrong_language}.md"):
                with self.subTest(page=readme, target=wrong):
                    damaged = original.replace(f"]({name})", f"]({wrong})", 1)
                    self.assertNotEqual(original, damaged)
                    path.write_text(damaged, encoding="utf-8")
                    self.offline_step(self.verify, "package index link")
            path.write_text(original, encoding="utf-8")

    def check_skill_refresh(self, unchanged, channel):
        repository = WORKFLOWS.parents[1]
        for language in ("en", "zh-cn"):
            guides = Path("docs") / language / "guides"
            shutil.copytree(repository / guides, self.root / guides)
        for name in ("loom-plan-execution", "loom-skill-enhancement", "loom-ask-user"):
            skill = Path(".agents/skills") / name
            shutil.copytree(repository / skill, self.root / skill, dirs_exist_ok=True)

        # This offline fixture supplies only the guide tree and bytes used to record provenance.
        docs = "artifacts/published-docs"
        shutil.copytree(repository / "docs/en/guides", self.root / docs / "loom/tools/linux-x64/docs/en/guides")
        packages = self.root / "artifacts/nuget"
        packages.mkdir()
        (packages / f"Techne.Loom.Runtime.linux-x64.{self.version}.nupkg").write_bytes(b"fixture")

        stable = self.snapshot(unchanged)
        self.offline_step(self.refresh)
        marker = "<!-- guide-version:end -->"
        tails = {}
        for i, tail in enumerate(("", "\n", "\n## Heading\n", "\n\n\n### Evidence\n")):
            for language in ("en", "zh-cn"):
                path = self.root / "docs" / language / "guides" / f"fixture-{i}-guide.md"
                body = f"<!-- guide-version:start -->\nold\nold build\n{marker}{tail}"
                # Windows-origin guide text must preserve the same logical line numbers.
                path.write_bytes((body.replace("\n", "\r\n") if language == "zh-cn" else body).encode())
                tails[path] = tail
        self.offline_step("Refresh skill package version blocks", PUBLISHED_DOCS_ROOT=docs)
        for path, tail in tails.items():
            text = path.read_text(encoding="utf-8")
            self.assertIn(self.version, text)
            self.assertEqual(text.split(marker)[1], tail, str(path))
        self.offline_step(self.verify)
        for name in ("loom-plan-execution", "loom-skill-enhancement"):
            assets = self.root / ".agents/skills" / name / "assets/so-workflow"
            lock = json.loads((assets / "so-package-lock.json").read_text(encoding="utf-8"))
            self.assertEqual(lock["resolved_version"], self.version)
            for suffix in ("--so-template.json", "--so-template.lua.json"):
                template = json.loads((assets / (name + suffix)).read_text(encoding="utf-8"))
                self.assertEqual(template["runtimeVersion"], self.version)
                # Check the regenerated pages, including references that cross version blocks.
                root = assets.parents[1]
                references = 0
                for gate, rule in template["validation"]["gates"].items():
                    if "failureGuidance" not in rule:
                        continue
                    evidence = rule["failureGuidance"]["evidenceReferences"]
                    self.assertTrue(evidence, (name, suffix, gate))
                    for ref in evidence:
                        with self.subTest(skill=name, template=suffix, gate=gate, page=ref["path"]):
                            path = (root / ref["path"]).resolve(strict=True)
                            self.assertTrue(path.is_relative_to(root.resolve()))
                            lines = path.read_text(encoding="utf-8-sig").splitlines()
                            first, last = ref["startLine"], ref["endLine"]
                            self.assertTrue(1 <= first <= last <= len(lines))
                            self.assertTrue(ref["quote"].strip())
                            self.assertIn(ref["quote"], "\n".join(lines[first - 1:last]))
                            references += 1
                self.assertGreater(references, 0)
            instructions = (root / f"reference/packages.{channel}.md").read_text(encoding="utf-8")
            self.assertEqual(instructions.count("LOOM_NO_COMPAT_HINT=1"), 1)
        before = self.snapshot(path.relative_to(self.root) for path in self.root.rglob("*.md"))
        self.offline_step("Refresh skill package version blocks", PUBLISHED_DOCS_ROOT=docs)
        for path, contents in before.items():
            self.assertEqual(contents, (self.root / path).read_bytes(), str(path))
        self.assertEqual(stable, self.snapshot(unchanged))

class StableIndexRefreshTests(RefreshFixture, unittest.TestCase):
    workflow = (WORKFLOWS / "publish-main.yml").read_text(encoding="utf-8")
    channel = "released"
    version = "3.27.18"
    verify = "Verify generated 17-package stable indexes and stable release-set scope"

    def test_stable_requires_shared_rust_matrix_and_verified_uploads(self):
        publish = job(self.workflow, "publish")
        self.assertIn("rust-candidate", publish.split("steps:")[0])
        self.assertIn("rust-runtime-ci.yml", job(self.workflow, "rust-candidate"))
        self.assertIn("--include-rust-candidate", job(self.workflow, "version"))
        self.assertIn("environment: release-main", publish)
        self.assertIn("stable-attempt-", publish)
        self.assertLess(publish.index("PublicationGate.py"), publish.index("NuGet/login@"))
        self.assertLess(publish.index("--require-complete"), publish.index("gh release create"))
        self.assertNotIn("nuget-beta-latest", publish)

    def test_stable_guide_refresh_keeps_template_quotes_and_locks(self):
        self.check_skill_refresh(self.beta, "released")

    def test_stable_emits_all_17_without_beta_drift(self):
        before = self.snapshot(self.beta)
        self.offline_step(self.refresh)
        self.offline_step(self.verify)
        for f in self.stable:
            text = (self.root / f).read_text(encoding="utf-8")
            for package in self.expected[:-1]:
                self.assertIn(f"`{package}` | `{self.version}`", text)
            self.assertNotIn("nuget-beta-latest/", text)
        self.assertEqual(before, self.snapshot(self.beta))

    def test_wrong_versions_fail_before_stable_write(self):
        before = self.snapshot(self.stable + self.readmes)
        for value in ("3.27.18-beta", "latest", "3.27.18.1"):
            self.offline_step(self.refresh, "exact stable versions only", PACKAGE_VERSION=value)
        self.assertEqual(before, self.snapshot(self.stable + self.readmes))

    def test_stable_rejects_missing_rust_and_damaged_downloads(self):
        self.offline_step(self.refresh)
        path = self.root / "packages.released.md"
        original = path.read_text(encoding="utf-8")
        for part, error in (("Techne.Loom.Runtime.Rust.osx-arm64", "runtime rows"),
                            ("nuget-stable-latest/", "fallback assets"),
                            ("nupkg.sha512)", "fallback assets")):
            path.write_text(original.replace(part, "broken"), encoding="utf-8")
            self.offline_step(self.verify, error)


class BetaIndexRefreshTests(RefreshFixture, unittest.TestCase):
    def test_refresh_upgrades_old_nine_package_indexes_and_is_repeatable(self):
        stable = self.snapshot(self.stable)
        targets = self.beta + self.readmes
        # Simulate the preceding .NET-only development refresh, including the old summary.
        for path in targets:
            target = self.root / path
            old = target.read_text(encoding="utf-8")
            old = "".join(line for line in old.splitlines(keepends=True) if "Techne.Loom.Runtime.Rust." not in line)
            old = old.replace("17 packages", "9 packages").replace("17 个包", "9 个包")
            target.write_text(old, encoding="utf-8")
        self.offline_step(self.refresh)
        self.offline_step(self.verify)
        first = self.snapshot(targets)
        for path in self.readmes:
            rendered = first[path].decode()
            self.assertIn(f"Designer `{self.version}`", rendered)
            self.assertEqual(rendered.count("loom --no-compat-hint --version"), 1)
            self.assertIn("CHANGELOG", rendered)
            self.assertEqual(set(re.findall(r"(?m)^(Techne\.Loom\.\S+) " + re.escape(self.version) + "$",
                                           first[path].decode())), set(self.expected))
        for path in self.beta:
            text = first[path].decode()
            self.assertIn("17", text)
            for package in self.expected[:-1]:
                self.assertIn(f"`{package}` | `{self.version}`", text)
            self.assertIn(f"Techne.Loom.Abstractions --version {self.version}", text)
            if path.parent == Path("."):
                summary = text.split("<!-- package-version-block:start -->")[1].split("<!-- package-version-block:end -->")[0]
                for token in ("17", ".NET", "Rust", self.version):
                    self.assertIn(token, summary)
                for package in self.expected:
                    self.assertIn(f"/{package}.{self.version}.nupkg.sha512)", text)
        self.offline_step(self.refresh)
        self.assertEqual(first, self.snapshot(targets))
        self.assertEqual(stable, self.snapshot(self.stable))

    def test_skill_sdk_block_refresh_does_not_accumulate_blank_lines(self):
        path = self.root / next(p for p in self.beta if p.parent != Path("."))
        original = path.read_text(encoding="utf-8")
        start, end = "<!-- abstractions-sdk-version:start -->", "<!-- abstractions-sdk-version:end -->"
        prefix = original.split(start)[0]
        for suffix in ("", "\n", "\n## Following section\n", "\n\n\n[footer](#verify)\n"):
            with self.subTest(suffix=suffix):
                path.write_text(prefix + start + "\nold\n" + end + suffix, encoding="utf-8")
                self.offline_step(self.refresh)
                first = path.read_text(encoding="utf-8")
                self.assertEqual(first.split(end)[1], suffix)
                self.offline_step(self.refresh)
                self.assertEqual(first, path.read_text(encoding="utf-8"))
        path.write_text(prefix, encoding="utf-8")
        self.offline_step(self.refresh)
        self.assertEqual(path.read_text(encoding="utf-8").count(start), 1)
        self.offline_step(self.verify)

    def test_damaged_index_markers_cannot_leave_two_version_authorities(self):
        path = self.root / "packages.beta.md"
        original = path.read_text(encoding="utf-8")
        start, end = "<!-- package-version-block:start -->", "<!-- package-version-block:end -->"
        for damaged in [
            original.replace(start, start + start),
            original.replace(end, end + end),
            original.replace(end, ""),
            original.replace(start, "TEMP_MARKER").replace(end, start).replace("TEMP_MARKER", end),
        ]:
            with self.subTest(marker_counts=(damaged.count(start), damaged.count(end))):
                path.write_text(damaged, encoding="utf-8")
                self.offline_step(self.refresh, "Invalid markers")
                self.assertEqual(path.read_text(encoding="utf-8"), damaged)

    def test_skill_refresh_matches_both_templates_and_preserves_guide_line_numbers(self):
        self.check_skill_refresh(self.stable, "beta")

    def test_wrong_channel_or_non_beta_version_cannot_overwrite_stable_indexes(self):
        original = self.snapshot(self.stable + self.beta + self.readmes)
        for overrides in [{"CHANNEL": "released"}, {"PACKAGE_VERSION": "2.34.567"},
                          {"PACKAGE_VERSION": "latest"}, {"PACKAGE_VERSION": "2.34.17-beta.1"}]:
            with self.subTest(**overrides):
                self.offline_step(self.refresh, "exact beta versions only", **overrides)
                self.assertEqual(original, self.snapshot(original))
        staging = job(BETA, "publish").split("git add README.md", 1)[1].split("if git diff --cached", 1)[0]
        self.assertNotIn("packages.released", staging)

    def test_stable_default_validator_view_rejects_nine_files_with_a_wrong_version(self):
        self.offline_step(self.refresh)
        packages = self.root / "artifacts/active-nuget"
        sdk = "Techne.Loom.Abstractions"
        for original, replacement in [
            (sdk, f"{sdk}.1.0.3.nupkg"),
            (sdk, f"{sdk}.2.34.17.nupkg"),
            ("Techne.Loom.Runtime.win-arm64", f"Techne.Loom.Runtime.Rust.win-arm64.{self.version}.nupkg"),
            ("Techne.Loom.Runtime.linux-x64", f"Techne.Loom.Runtime.linux-x86.{self.version}.nupkg"),
        ]:
            with self.subTest(original=original, replacement=replacement):
                source = packages / f"{original}.{self.version}.nupkg"
                wrong = source.rename(packages / replacement)
                self.offline_step(self.verify, "exact nine .NET packages")
                wrong.rename(source)

    def test_validator_checks_every_install_version_and_rejects_stale_or_swapped_rows(self):
        self.offline_step(self.refresh)
        path = self.root / "packages.beta.md"
        original = path.read_text(encoding="utf-8")
        self.assertLess(original.index("| Rust Runtime |"), original.index("| Loom Runtime |"))
        self.assertNotIn("dotnet add package Techne.Loom.Runtime.", original)
        for package in self.expected:
            with self.subTest(package=package):
                if ".Runtime.Rust." in package:
                    prefix = "loom runtime resolve"
                elif ".Runtime." in package:
                    prefix = "loom runtime resolve --workflow-file <existing>"
                else:
                    prefix = f"dotnet add package {package}"
                command = f"`{package}` | `{prefix} --version "
                self.assertIn(command + self.version, original)
                path.write_text(original.replace(command + self.version, command + "1.0.0-beta"), encoding="utf-8")
                self.offline_step(self.verify, f"incorrect installation command for {package}")
        path.write_text(original, encoding="utf-8")
        rust = "Techne.Loom.Runtime.Rust.linux-x64"
        skill = next(path for path in self.beta if path.parent != Path("."))
        for path, before, after, error in [
            (Path("README.zh-CN.md"), f"{rust} {self.version}", f"{rust} 1.0.0-beta", "release rows"),
            (Path("packages.beta.zh-CN.md"), "全部 17 个包", "全部 9 个包", "17-package"),
            (Path("packages.beta.md"), "all 17 beta packages", "all 9 beta packages", "17-package"),
            (Path("packages.beta.md"), "eight Rust runtimes and the no-RID", "eight managed runtimes and the no-RID", "17-package"),
            (Path("packages.beta.zh-CN.md"), "8 个 .NET 运行时包、8 个 Rust 运行时包和 1 个不区分", "8 个运行时包和 1 个不区分", "17-package"),
            (Path("packages.beta.md"), f"/{rust}.{self.version}.nupkg)", f"/{rust}.1.0.0-beta.nupkg)", "fallback assets"),
            (Path("packages.beta.md"), f"/{rust}.{self.version}.nupkg.sha512", f"/{rust}.{self.version}.nupkg", "fallback assets"),
            (Path("packages.beta.zh-CN.md"), "/nuget-beta-latest/", "/nuget-stable-latest/", "fallback assets"),
            (Path("packages.beta.md"), "| Rust Runtime | `linux-x64`", "| Rust Runtime | `win-x64`", "implementation or RID"),
            (skill, "The 17 beta packages", "The 9 beta packages", "package count"),
            (Path("packages.beta.md"), f"/{rust}.{self.version}.nupkg.sha512", "/wrong.nupkg.sha512", "fallback assets"),
            (skill, f"`{rust}` | `{self.version}`", f"`{rust}` | `1.0.0-beta`", "runtime rows"),
            (skill, f"Abstractions --version {self.version}", "Abstractions --version 1.0.0-beta", "SDK version"),
        ]:
            with self.subTest(path=path, before=before):
                target = self.root / path
                text = target.read_text(encoding="utf-8")
                self.assertIn(before, text)
                target.write_text(text.replace(before, after, 1), encoding="utf-8")
                self.offline_step(self.verify, error)
                target.write_text(text, encoding="utf-8")


if __name__ == "__main__":
    unittest.main()
