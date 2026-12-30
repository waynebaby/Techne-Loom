"""Check real AO evidence admission on Linux through both installed CLI hosts."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile


def run(app, work, context):
    work.mkdir()
    (work / "objective.md").write_text("Compare two frontiers.", encoding="utf-8")
    (work / "context.json").write_text(json.dumps(context), encoding="utf-8")
    result = subprocess.run(
        [app, "agent", "run", "--objective-file", work / "objective.md",
         "--context-file", work / "context.json", "--session-dir", work / "session"],
        cwd=work, env={**dict(os.environ, TMPDIR=str(work)), "LOOM_NO_COMPAT_HINT": "1"}, capture_output=True,
        encoding="utf-8", timeout=60,
    )
    if result.returncode != 3:
        raise AssertionError((app, result.returncode, result.stdout, result.stderr))
    lines = result.stdout.strip().splitlines()
    if lines[-3] != "<ao_property>" or lines[-1] != "</ao_property>":
        raise AssertionError(lines)
    return json.loads(lines[-2])["payload"]


def scenarios(root):
    evidence = root / "evidence"
    docs = evidence / "docs"
    docs.mkdir(parents=True)
    (docs / "proof.md").write_bytes(b"top\rcenter\rbottom\r")
    (root / "outside.md").write_text("outside", encoding="utf-8")
    (root / "linked-root").symlink_to(evidence, target_is_directory=True)
    (evidence / "link").symlink_to(docs, target_is_directory=True)
    (docs / "alias.md").symlink_to(docs / "proof.md")
    (docs / "external.md").symlink_to(root / "outside.md")
    good = dict(path="docs/proof.md", start_line=1, end_line=1, role="guide")
    base = dict(force_boundary_reason="weave_out_required", confirmed_scope=True,
                evidence_root=str(evidence), evidence_references=[good])
    yield "real", base, True
    yield "root-link", dict(base, evidence_root=str(root / "linked-root")), False
    for name, changes, expected in [
        ("directory-link", dict(path="link/proof.md"), False),
        ("file-link", dict(path="docs/alias.md"), False),
        ("external-link", dict(path="docs/external.md"), False),
        ("whitespace-role", dict(role=" \t"), False),
        ("last-cr-line", dict(start_line=3, end_line=3), True),
        ("past-end", dict(end_line=4), False),
    ]:
        yield name, dict(base, evidence_references=[good, dict(good, **changes)]), expected
    yield "blank-root-fallback", dict(base, evidence_root=" ", workspace_root=str(evidence)), True


def main(apps):
    failures = []
    with tempfile.TemporaryDirectory(prefix="ao-evidence-") as temp:
        root = Path(temp)
        for name, context, expected in scenarios(root):
            for host, app in apps.items():
                payload = run(app, root / f"{name}-{host}", context)
                request = payload.get("weave_out_request")
                if (payload["boundary_reason"] != "weave_out_required"
                        or (expected and (not isinstance(request, dict)
                                         or request["evidence_references"] != context["evidence_references"]))
                        or (not expected and request is not None)):
                    failures.append((host, name, expected, request))
        for host, app in apps.items():
            payload = run(app, root / f"denial-{host}", {"confirmed_scope": " False "})
            if payload["boundary_reason"] != "clarification_required":
                failures.append((host, "negative-scope", payload["boundary_reason"]))
    if failures:
        raise AssertionError(failures)
    print("AO verified real files, links, line ranges, mixed evidence, root fallback and scope on both hosts.")


if __name__ == "__main__":
    main({"dotnet": Path(sys.argv[1]).resolve(), "rust": Path(sys.argv[2]).resolve()})
