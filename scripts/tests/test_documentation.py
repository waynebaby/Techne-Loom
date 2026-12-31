"""Keep public entry points, translated guides and release examples in sync."""
from pathlib import Path
import re
import unittest
from urllib.parse import unquote

ROOT = Path(__file__).resolve().parents[2]
DOCS = ROOT / "docs"


class DocumentationTests(unittest.TestCase):
    def test_packaged_guides_and_article_keep_both_channel_indexes(self):
        for lang, suffix in (("en", ""), ("zh-cn", ".zh-CN")):
            for page in ("guides/loom-guide", "guides/ao-guide-flow", "guides/so-guide-flow",
                         "articles/skill-execution-engineering"):
                path = DOCS / lang / (page + ".md")
                text = path.read_text(encoding="utf-8-sig")
                for channel in ("released", "beta"):
                    with self.subTest(page=path, channel=channel):
                        name = f"packages.{channel}{suffix}.md"
                        self.assertIn(f"](../../../{name})", text)
                        self.assertTrue((ROOT / name).is_file())
                        self.assertIn("Techne.Loom.Runtime.Rust.<rid>", text)

    def test_native_resolution_on_both_channels(self):
        for file in [*ROOT.glob("README*.md"), ROOT / "src/rust/loom-guide.md",
                     *DOCS.glob("*/reference/runtime/platform-detection.md")]:
            text = file.read_text(encoding="utf-8-sig")
            with self.subTest(file=file):
                self.assertIn("runtime resolve --skill-root", text)
                self.assertIn("--workflow-file", text)
                self.assertIn("Techne.Loom.Runtime.Rust.<rid>", text)
                self.assertNotIn("checkout resolver", text)
                self.assertNotIn("StartLoomSkill.py", text)

    def test_language_pairs_and_version_blocks(self):
        def pages(language):
            return {str(p.relative_to(DOCS / language)).replace(".zh-CN.md", ".md")
                    for p in (DOCS / language).rglob("*.md")}

        self.assertEqual(pages("en"), pages("zh-cn"))
        for en in (DOCS / "en/guides").glob("*-guide*.md"):
            zh = DOCS / "zh-cn/guides" / en.name
            english, chinese = (p.read_text(encoding="utf-8-sig") for p in (en, zh))
            version = re.findall(r"(?m)^Version: (\S+)$", english)
            self.assertEqual(len(version), 1, en)
            self.assertIn(f"Build: published package {version[0]}", english)
            self.assertIn(f"版本：{version[0]}", chinese)
            self.assertIn(f"构建：已发布的 {version[0]} 包", chinese)

    def test_local_markdown_targets(self):
        # Links in code fences are examples, including placeholder report URLs.
        for page in [*DOCS.rglob("*.md"), *ROOT.glob("*.md")]:
            fenced = False
            for n, line in enumerate(page.read_text(encoding="utf-8-sig").splitlines(), 1):
                if line.lstrip().startswith(("\x60\x60\x60", "~~~")):
                    fenced = not fenced
                if fenced:
                    continue
                for target in re.findall(r"\]\(([^)]+)\)", line):
                    path = unquote(target.split("#")[0])
                    if path and not re.match(r"(?:[a-zA-Z]+:|/)", path):
                        self.assertTrue((page.parent / path).exists(), f"{page}:{n} {path}")

    def test_scripts_can_find_the_raw_output_contract(self):
        pages = [ROOT / "src/rust/loom-guide.md", *ROOT.glob("README*.md"),
                 *ROOT.glob("CHANGELOG*.md"), *ROOT.glob(".agents/skills/*/SKILL.md")]
        for language in ("en", "zh-cn"):
            for file in ("guides/loom-guide", "guides/ask-user-guide", "guides/ao-cli-usage",
                         "guides/so-cli-usage", "guides/rust-native-runtime-guide",
                         "getting-started/install", "articles/skill-execution-engineering"):
                pages.append(DOCS / language / f"{file}.md")
        for page in pages:
            body = page.read_text(encoding="utf-8-sig")
            for token in ("--no-compat-hint", "LOOM_NO_COMPAT_HINT=1"):
                self.assertIn(token, body, page)

    def test_historical_article_keeps_its_evidence_separate(self):
        for language in ("en", "zh-cn"):
            body = (DOCS / language / "articles/skill-unchanged-rules-gated.md").read_text(encoding="utf-8")
            self.assertIn('"runtime_version": "0.3.326"', body)
            self.assertIn("../guides/loom-guide.md", body)


if __name__ == "__main__":
    unittest.main()
