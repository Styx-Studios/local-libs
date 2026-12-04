"""T1 of the P12: proves, before converging them, that craft-libs' platform, i18n and window are one crate.

For every app (at --ref, default origin/main) and every crate, each file is read with CRLF as LF and
compared with the canonical copy (the Local Writer's):
  - platform, i18n: every file equal, same file set, same mode.
  - window: the small copy may lack files the big one has; every file it has must turn into the big
    one by **added lines only** (no line removed or changed); `src/title_bar.rs` must be equal.
    Two narrow exceptions (approved 2026-12-04): the crate's `README.md` is prose and is not compared;
    in `Cargo.toml` a changed line passes only when both sides are the `description` key or a `#`
    comment. Any other changed or removed line (dependency, feature, version, cfg) is an error.
Exit 1 on anything else, printing the offending hunks.
usage: python -I scripts/p12-prova.py <Styx-Studios dir> [--ref origin/main]
"""
import difflib
import pathlib
import subprocess
import sys

root = pathlib.Path(sys.argv[1])
ref = sys.argv[sys.argv.index("--ref") + 1] if "--ref" in sys.argv else "origin/main"
CANON = "local-writer"
CRATES = ["platform", "i18n", "window"]
MUST_BE_EQUAL = {"window": {"src/title_bar.rs"}}
NOT_COMPARED = {"window": {"README.md"}}


def is_text_line(line):
    """A Cargo.toml line that only describes: the `description` key or a comment."""
    s = line.strip()
    return s.startswith("#") or s.startswith("description =") or s.startswith("description=")


def tree(repo, crate):
    base = f"libs/craft-libs/crates/{crate}"
    out = subprocess.run(["git", "-C", str(repo), "-c", "core.quotePath=false", "ls-tree", "-r", ref, "--", base + "/"],
                         capture_output=True, check=True).stdout.decode()
    files = {}
    for line in out.splitlines():
        meta, path = line.split("\t", 1)
        mode, _, sha = meta.split()
        data = subprocess.run(["git", "-C", str(repo), "cat-file", "blob", sha], capture_output=True, check=True).stdout
        files[path[len(base) + 1:]] = (mode, data.replace(b"\r\n", b"\n"))
    return files


def removed_or_changed(small, big, text_ok=False):
    """The hunks of small -> big that remove or change a line (empty = additions only). With
    `text_ok`, a hunk that replaces description/comment lines with description/comment lines passes."""
    a = small.decode(errors="replace").splitlines()
    b = big.decode(errors="replace").splitlines()
    bad = []
    for tag, i1, i2, j1, j2 in difflib.SequenceMatcher(None, a, b, autojunk=False).get_opcodes():
        if tag == "replace" and text_ok and all(is_text_line(x) for x in a[i1:i2] + b[j1:j2]):
            continue
        if tag in ("replace", "delete"):
            bad.append([f"-{x}" for x in a[i1:i2]] + [f"+{x}" for x in b[j1:j2]])
    return bad


apps = sorted(p.name for p in root.iterdir() if (p / ".git").exists())
canon = {c: tree(root / CANON, c) for c in CRATES}
fail = 0
for crate in CRATES:
    print(f"== {crate} (canonical: {CANON}, {len(canon[crate])} files)")
    for app in apps:
        t = tree(root / app, crate)
        if not t:
            print(f"   {app:18} -")
            continue
        problems = []
        for f, (mode, data) in sorted(t.items()):
            if f not in canon[crate]:
                problems.append(f"{f}: not in the canonical copy")
                continue
            cmode, cdata = canon[crate][f]
            if mode != cmode:
                problems.append(f"{f}: mode {mode}, canonical {cmode}")
            if data == cdata or f in NOT_COMPARED.get(crate, ()):
                continue
            if crate != "window" or f in MUST_BE_EQUAL.get(crate, ()):
                problems.append(f"{f}: differs")
                continue
            for hunk in removed_or_changed(data, cdata, text_ok=(f == "Cargo.toml")):
                problems.append(f"{f}: a line removed or changed\n" + "\n".join("        " + x for x in hunk))
        missing = sorted(f for f in canon[crate] if f not in t)
        if missing and crate != "window":
            problems.append(f"missing: {', '.join(missing)}")
        if problems:
            fail = 1
            print(f"   {app:18} DIFFERENT")
            for p in problems:
                print(f"      {p}")
        elif missing or any(t[f][1] != canon[crate][f][1] for f in t):
            lacks = f" (lacks {', '.join(missing)})" if missing else ""
            print(f"   {app:18} big minus added lines{lacks}")
        else:
            print(f"   {app:18} equal")
sys.exit(fail)
