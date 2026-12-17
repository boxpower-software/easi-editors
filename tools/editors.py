#!/usr/bin/env python3
"""Builds EASI's editors from ArtCraft's open-source apps at pinned upstream tags.

    tools/editors.py checkout <app>   upstream tag + our patches, for writing a new patch
    tools/editors.py status [<app>]   pinned tag, newest stable upstream tag, whether each patch applies
    tools/editors.py bump <app> [--to <tag>]   pins a newer upstream tag (build 0), then rebase
    tools/editors.py rebase <app> [--from <tag>] [--continue]   moves the patches onto app.toml's tag
    tools/editors.py release <app>    build 1; prints the tag to push and EASI's fetch-editors pin
    tools/editors.py new-patch <app> <name>   saves the checkout's changes as the next patch
    tools/editors.py prepare <app>    checkout + rebrand + build settings (work/<app>/src)
    tools/editors.py scan <app>       brand check of a prepared tree's source, before building
    tools/editors.py build <app>      prepare, test, trunk build, brand gate, zip (out/)
    tools/editors.py install <app> <easi-dir>   copies the last build into EASI's public/editors
    (<app> may be `all`)

Per app, apps/<app>/app.toml pins the upstream tag and names what must keep the upstream name
(data written into files). Our changes in behaviour are apps/<app>/patches/*.patch, applied in
order to the clean upstream tag; text is rebranded afterwards by rule, never by patch, so a
patch keeps applying when upstream adds or rewords a message.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tomllib
import zipfile
from dataclasses import dataclass, field
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
WORK = Path(os.environ.get("EASI_EDITORS_WORK", ROOT / "work"))
# Our own crates, shared by every app: copied into each tree at crates/<name> (a workspace member
# there) before the patches, which add them as dependencies. Not upstream code, so never rebranded.
SHARED = ROOT / "shared"
OUT = ROOT / "out"
APPS = ["cadcraft", "wordcraft", "gridcraft", "pdfcraft", "deckcraft"]

# Every app's upstream name, renamed in all of them: the apps mention one another.
NAMES = {
    "CADCraft": "EASI CAD",
    "WordCraft": "EASI Word",
    "GridCraft": "EASI Sheets",
    "PdfCraft": "EASI PDF",
    "DeckCraft": "EASI Slides",
    # Former names some apps still read or mention.
    "SlideCraft": "EASI Slides",
    "PrintCraft": "EASI PDF",
}

# Where ArtCraft's links go instead: EASI's public manual, on the editors' own origin.
MANUAL = "/docs/user-manual/apps-editors"
LICENCES = "/docs/user-manual/apps-editors-licences"

# What must never ship, outside the allowed data names (the brand gate).
BANNED = re.compile(
    r"ArtCraft|storytold|getartcraft|[Dd]iscord|DISCORD|discord\.gg|Crafting Apps|"
    r"(?<![A-Za-z])[A-Z][A-Za-z]*Craft(?![A-Za-z])|/home/|/Users/|\.cache/easi"
)
# Allowed everywhere: names of things, not of the brand.
GLOBAL_ALLOW = [
    r"(?<![./])\b(?:ui\.|help\.)?discord\b(?!\.gg)",  # lowercase ids of removed items, never shown
    # craft-theme's bundled theme names (craft-libs): compiled in, but the apps use only its
    # light/dark Mode and never list the themes. Not app names, so the name rule keeps them.
    r'"name": "(?:ArtCraft|VectorCraft Modern(?: Medium)?)"',
]


@dataclass
class App:
    key: str
    repo: str
    tag: str
    name: str
    slug: str
    build: int
    keep: list[str] = field(default_factory=list)
    allow: list[str] = field(default_factory=list)
    replace: list[list[str]] = field(default_factory=list)
    tests: list[str] = field(default_factory=list)
    test_skips: list[str] = field(default_factory=list)
    models: str | None = None

    @property
    def version(self) -> str:
        return self.tag.removeprefix("v")

    @property
    def release(self) -> str:
        return f"{self.version}-easi.{self.build}"

    @property
    def upstream_name(self) -> str:
        return next(k for k in NAMES if k.lower() == self.key)


def load(key: str) -> App:
    data = tomllib.loads((ROOT / "apps" / key / "app.toml").read_text())
    up, easi, brand, tests = (
        data["upstream"],
        data["easi"],
        data.get("brand", {}),
        data.get("tests", {}),
    )
    return App(
        key=key,
        repo=up["repo"],
        tag=up["tag"],
        name=easi["name"],
        slug=easi["slug"],
        build=easi["build"],
        keep=brand.get("keep", []),
        allow=brand.get("allow", []),
        replace=brand.get("replace", []),
        tests=tests.get("commands", []),
        test_skips=tests.get("skip", []),
        models=data.get("models", {}).get("command"),
    )


def run(cmd, cwd=None, env=None, check=True, capture=False):
    print(f"$ {' '.join(map(str, cmd)) if isinstance(cmd, list) else cmd}", flush=True)
    return subprocess.run(
        cmd,
        cwd=cwd,
        env=env,
        check=check,
        shell=isinstance(cmd, str),
        text=True,
        capture_output=capture,
    )


def git(tree: Path, *args, capture=False):
    return run(
        ["git", "-c", "user.name=easi-editors", "-c", "user.email=easi-editors@localhost", *args],
        cwd=tree,
        capture=capture,
    )


# ---------------------------------------------------------------- checkout and patches


def checkout(app: App, dest: Path) -> Path:
    """A fresh clone of the pinned tag with our patches applied and committed, so the
    tree's own `git diff` is exactly what a new patch would hold."""
    if dest.exists():
        shutil.rmtree(dest)
    dest.parent.mkdir(parents=True, exist_ok=True)
    url = f"https://github.com/{app.repo}.git"
    for attempt in range(4):  # GitHub drops long clones now and then
        if run(["git", "clone", "-q", "--depth", "1", "--branch", app.tag, url, str(dest)], check=False).returncode == 0:
            break
        shutil.rmtree(dest, ignore_errors=True)
    else:
        sys.exit(f"error: could not clone {url} at {app.tag}")
    add_shared_crates(app, dest)
    patches = sorted((ROOT / "apps" / app.key / "patches").glob("*.patch"))
    for patch in patches:
        git(dest, "apply", "--whitespace=nowarn", str(patch))
        print(f"[{app.key}] applied {patch.name}")
    git(dest, "add", "-A")
    git(dest, "commit", "-q", "--allow-empty", "-m", f"easi patches ({len(patches)})")
    return dest


def add_shared_crates(app: App, tree: Path) -> None:
    """Copies shared/<crate> into the tree at crates/<crate>. Committed with the patches, so a
    checkout's own diff (a new patch) never holds them."""
    for crate in sorted(p for p in SHARED.iterdir() if (p / "Cargo.toml").is_file()) if SHARED.is_dir() else []:
        target = tree / "crates" / crate.name
        if target.exists():
            sys.exit(f"error: {app.key} already has crates/{crate.name}")
        shutil.copytree(crate, target, ignore=shutil.ignore_patterns("target"))
        print(f"[{app.key}] added shared crate {crate.name}")


def rebase(app: App, old_tag: str | None, resume: bool) -> None:
    """Moves our patches from the tag they were written on (`--from`, else the tag in the last
    commit's app.toml, else in main's) onto app.toml's tag: each in order, merged three ways,
    one commit each. It stops at a conflict: fix the files in work/<app>/rebase, then run
    `rebase <app> --continue`. When every patch is in, each is rewritten from its commit,
    keeping its name."""
    tree = WORK / app.key / "rebase"
    folder = ROOT / "apps" / app.key / "patches"
    patches = sorted(folder.glob("*.patch"))
    if not resume:
        # On a sync PR's branch the bump is already committed, so main's pin is the old one.
        for ref in [] if old_tag else ["HEAD", "origin/main"]:
            pinned = git(ROOT, "show", f"{ref}:apps/{app.key}/app.toml", capture=True).stdout
            old_tag = tomllib.loads(pinned)["upstream"]["tag"]
            if old_tag != app.tag:
                break
        if old_tag == app.tag:
            sys.exit(f"error: the patches were written on {old_tag} already; pass --from <tag>")
        if tree.exists():
            shutil.rmtree(tree)
        tree.parent.mkdir(parents=True, exist_ok=True)
        # The old tag's blobs are what a three-way merge reads; fetched only as needed.
        run(["git", "clone", "-q", "--filter=blob:none", "--no-checkout", f"https://github.com/{app.repo}.git", str(tree)])
        git(tree, "fetch", "-q", "origin", f"refs/tags/{old_tag}:refs/tags/{old_tag}", f"refs/tags/{app.tag}:refs/tags/{app.tag}")
        # Each patch is committed where it was written (easi-old), then cherry-picked onto the new
        # tag, so git merges it three ways (and fetches the blobs that takes).
        git(tree, "checkout", "-q", "-b", "easi-old", old_tag)
        for patch in patches:
            git(tree, "apply", "--whitespace=nowarn", str(patch))
            git(tree, "add", "-A")
            git(tree, "commit", "-q", "--allow-empty", "-m", patch.name)
        git(tree, "checkout", "-q", "-b", "easi-rebase", app.tag)
        print(f"[{app.key}] moving {len(patches)} patches from {old_tag} to {app.tag}")
    else:
        # The patch the last run stopped at, fixed by hand.
        git(tree, "add", "-A")
        # A commit, not `cherry-pick --continue`, so a patch the fix emptied (upstream did it, or
        # it moved to craft-libs-patches) still takes its place; it's deleted when rewritten.
        if (tree / ".git" / "CHERRY_PICK_HEAD").exists():
            git(tree, "commit", "-q", "--allow-empty", "--no-edit", "-C", "CHERRY_PICK_HEAD")
        if git(tree, "status", "--porcelain", capture=True).stdout.strip():
            sys.exit(f"[{app.key}] {tree} still has uncommitted changes")
    picks = git(tree, "rev-list", "--reverse", f"{app.tag}..easi-old", capture=True).stdout.split()
    done = int(git(tree, "rev-list", "--count", f"{app.tag}..HEAD", capture=True).stdout)
    for patch, pick in zip(patches[done:], picks[done:]):
        picked = run(["git", "-c", "user.name=easi-editors", "-c", "user.email=easi-editors@localhost",
                      "cherry-pick", "--allow-empty", pick], cwd=tree, check=False)
        if picked.returncode != 0:
            sys.exit(
                f"[{app.key}] {patch.name} needs a hand: fix the conflicts in {tree} "
                f"(git status lists them), then `tools/editors.py rebase {app.key} --continue`"
            )
        print(f"[{app.key}] {patch.name}: applied")
    commits = git(tree, "rev-list", "--reverse", f"{app.tag}..HEAD", capture=True).stdout.split()
    for patch, commit in zip(patches, commits):
        diff = git(tree, "diff", f"{commit}~1", commit, capture=True).stdout
        if diff.strip():
            patch.write_text(diff)
        else:
            patch.unlink()
            print(f"[{app.key}] {patch.name} is now empty: deleted (take its line out of PATCHES.md)")
    print(f"[{app.key}] every patch now applies to {app.tag}; rewritten in {folder.relative_to(ROOT)}")


STABLE_TAG = re.compile(r"v(\d+)\.(\d+)\.(\d+)")


def latest_stable(app: App) -> str:
    """The newest upstream release tag, `vX.Y.Z` only: nightlies and other pre-releases
    (`v0.21.0-nightly.…`) are never pinned."""
    refs = run(["git", "ls-remote", "--tags", "--refs", f"https://github.com/{app.repo}.git"], capture=True).stdout
    tags = [line.rsplit("refs/tags/", 1)[-1] for line in refs.splitlines()]
    stable = [t for t in tags if STABLE_TAG.fullmatch(t)]
    if not stable:
        sys.exit(f"error: {app.repo} has no vX.Y.Z tags")
    return max(stable, key=lambda t: tuple(map(int, STABLE_TAG.fullmatch(t).groups())))


def set_pin(app: App, tag: str | None = None, build: int | None = None) -> App:
    """Rewrites app.toml's `[upstream] tag` and `[easi] build` in place, keeping its comments."""
    path = ROOT / "apps" / app.key / "app.toml"
    text = path.read_text()
    if tag is not None:
        text, n = re.subn(r'^(tag\s*=\s*)"[^"]*"', rf'\g<1>"{tag}"', text, count=1, flags=re.M)
        assert n == 1, f"no tag line in {path}"
    if build is not None:
        text, n = re.subn(r"^(build\s*=\s*)\d+", rf"\g<1>{build}", text, count=1, flags=re.M)
        assert n == 1, f"no build line in {path}"
    path.write_text(text)
    return load(app.key)


def status(app: App) -> int:
    """Read-only: the pinned tag, upstream's newest stable tag, and whether each of our patches
    applies there, in order, on a clean clone in work/<app>/status. A patch that fails is left
    out and the rest still tried, so a failure can also be the knock-on of an earlier one.
    Returns how many fail."""
    latest = latest_stable(app)
    print(f"[{app.key}] pinned {app.tag} (build {app.build}), upstream {latest}"
          + ("" if latest != app.tag else ": up to date"))
    tree = WORK / app.key / "status"
    if tree.exists():
        shutil.rmtree(tree)
    tree.parent.mkdir(parents=True, exist_ok=True)
    url = f"https://github.com/{app.repo}.git"
    for _ in range(4):  # GitHub drops long clones now and then
        if run(["git", "-c", "advice.detachedHead=false", "clone", "-q", "--depth", "1", "--branch", latest, url, str(tree)], check=False).returncode == 0:
            break
        shutil.rmtree(tree, ignore_errors=True)
    else:
        sys.exit(f"error: could not clone {url} at {latest}")
    failed = 0
    for patch in sorted((ROOT / "apps" / app.key / "patches").glob("*.patch")):
        ok = run(["git", "apply", "--whitespace=nowarn", str(patch)], cwd=tree, check=False, capture=True)
        failed += ok.returncode != 0
        print(f"  {'applies' if ok.returncode == 0 else 'FAILS  '}  {patch.name}")
    print(f"[{app.key}] {failed} patch(es) need rebase at {latest}" if failed else f"[{app.key}] every patch applies at {latest}")
    return failed


def bump(app: App, to: str | None) -> None:
    """Pins a newer upstream tag (`--to`, else the newest stable one) as a trial, build 0, then
    moves the patches onto it (`rebase`, which can stop at a conflict for `--continue`)."""
    target = to or latest_stable(app)
    if target == app.tag:
        sys.exit(f"[{app.key}] already pinned at {target}")
    old = app.tag
    app = set_pin(app, tag=target, build=0)
    print(f"[{app.key}] app.toml: tag {old} -> {target}, build 0")
    rebase(app, old, resume=False)


EDITORS_REPO = "boxpower-software/easi-editors"


def release(app: App) -> None:
    """Pins build 1, our first real release of this upstream version, and prints the tag to push
    and the pin for EASI's scripts/fetch-editors.mjs. Its sha256 is the published release's own
    (CI builds the zip); run this again once the release is up to get it."""
    app = set_pin(app, build=1)
    tag = f"{app.key}-v{app.release}"
    zip_name = f"{app.slug}-web-{app.release}.zip"
    print(f"[{app.key}] app.toml: build 1. Commit, push the branch, then push this tag on its own:")
    print(f"    git tag {tag} && git push origin {tag}")
    sums_url = f"https://github.com/{EDITORS_REPO}/releases/download/{tag}/SHA256SUMS.txt"
    sums = run(["curl", "-fsSL", sums_url], check=False, capture=True)
    digest = next((line.split()[0] for line in sums.stdout.splitlines() if line.endswith(zip_name)), None)
    print("fetch-editors.mjs pin:")
    print("  {")
    print(f'    app: "{app.key}",')
    print(f'    slug: "{app.slug}",')
    print(f'    name: "{app.name}",')
    print(f'    version: "{app.version}",')
    print(f"    build: {app.build},")
    print(f'    sha256: "{digest or "<not published yet: rerun release once " + tag + " is up>"}",')
    print("  },")


def new_patch(app: App, name: str) -> None:
    tree = WORK / app.key / "edit"
    diff = git(tree, "diff", "HEAD", capture=True).stdout
    added = git(tree, "ls-files", "--others", "--exclude-standard", capture=True).stdout.split()
    if added:
        git(tree, "add", "-N", *added)
        diff = git(tree, "diff", "HEAD", capture=True).stdout
    if not diff.strip():
        sys.exit("error: the checkout has no changes")
    folder = ROOT / "apps" / app.key / "patches"
    # After the highest number, not the count: a patch deleted on an update leaves a gap.
    number = max((int(p.name[:4]) for p in folder.glob("[0-9][0-9][0-9][0-9]-*.patch")), default=0) + 1
    target = folder / f"{number:04d}-{name}.patch"
    target.write_text(diff)
    print(f"wrote {target.relative_to(ROOT)}")


# ---------------------------------------------------------------- rebrand

_RAW = re.compile(r'(?:b|c)?r(#*)"')
_CHAR = re.compile(r"'(?:\\(?:x[0-9a-fA-F]{2}|u\{[0-9a-fA-F]{1,6}\}|.)|[^\\'\n])'")


def rust_literals(text: str):
    """(start, end) of every string literal's contents in Rust source, skipping comments,
    char literals and lifetimes."""
    i, n = 0, len(text)
    while i < n:
        c = text[i]
        if text.startswith("//", i):
            j = text.find("\n", i)
            i = n if j < 0 else j
        elif text.startswith("/*", i):
            depth, i = 1, i + 2
            while i < n and depth:
                if text.startswith("/*", i):
                    depth, i = depth + 1, i + 2
                elif text.startswith("*/", i):
                    depth, i = depth - 1, i + 2
                else:
                    i += 1
        elif c in "rbc" and (i == 0 or not (text[i - 1].isalnum() or text[i - 1] == "_")) and (m := _RAW.match(text, i)):
            hashes = m.group(1)
            start = m.end()
            end = text.find('"' + hashes, start)
            if end < 0:
                return
            yield start, end
            i = end + 1 + len(hashes)
        elif c == '"':
            j = i + 1
            while j < n and text[j] != '"':
                j += 2 if text[j] == "\\" else 1
            yield i + 1, j
            i = j + 1
        elif c == "'":
            m = _CHAR.match(text, i)
            i = m.end() if m else i + 1
        else:
            i += 1


def link_rules(app: App) -> list[tuple[re.Pattern, str]]:
    """ArtCraft's community and project links -> EASI's manual, and labels that name them."""
    a = re.escape(app.key)
    up, to = app.upstream_name, app.name
    rules = [
        (r"https://discord\.gg/artcraft\b", MANUAL),
        (rf"https://getartcraft\.com/apps/{a}\b", MANUAL),
        (r"https://getartcraft\.com/apps\b(?!/)", MANUAL),
        (r"https://getartcraft\.com/?(?=[\"'\s)]|$)", MANUAL),
        (rf"https://github\.com/storytold/{a}/(?:releases|issues)[^\s\"')]*", MANUAL),
        (rf"https://github\.com/storytold/{a}(?=[\"'\s)]|$)", LICENCES),
        (r"Join the ArtCraft community on Discord", "Open the EASI manual"),
        (r"Join the ArtCraft community", "EASI help"),
        (r"Get help, share feedback and follow development on Discord\.", "Guides and answers in the EASI manual."),
        (r"Join the ArtCraft Discord", "Open the EASI manual"),
        (r"Join us on Discord: discord\.gg/artcraft", "Open the EASI manual"),
        (r"Join (?:us|our community) on Discord", "Open the EASI manual"),
        (r"Join our Discord", "Open the EASI manual"),
        (r"Discord community", "EASI manual"),
        # ArtCraft's credit and copyright lines on screen: the shipped LICENSE, NOTICE and
        # ATTRIBUTION files keep them, and EASI's licences page credits the projects.
        (r"One of the Crafting Apps by the ArtCraft team and community\.", "Part of EASI, by BoxPower."),
        (r"Part of the Crafting Apps from the ArtCraft team\.", "Part of EASI, by BoxPower."),
        (r"Part of ArtCraft\.", "Part of EASI, by BoxPower."),
        (r"Часть ArtCraft\.", "Часть EASI от BoxPower."),
        (r"(?:MIT OR Apache-2\.0\s*[·.]\s*)?(?:Copyright \(c\)|©) \d{4} ArtCraft Team and the \w+ contributors\.?",
         "Open-source software."),
        (r"ArtCraft website", "EASI manual"),
        (rf"getartcraft\.com/apps/{a}", "EASI manual"),
        (rf"Source code: github\.com/storytold/{a}", "Open-source licences"),
        (r"Source on GitHub", "Open-source licences"),
        (rf"\b{re.escape(up)} web page\b", "EASI manual"),
        (rf"\b{re.escape(up)} on GitHub\b", "Open-source licences"),
    ]
    del to
    return [(re.compile(p), r) for p, r in rules]


def name_rule(old: str) -> re.Pattern:
    # A name may follow an escape inside a literal ("About\nGridCraft"), where `n` is a
    # word character; elsewhere it must stand alone (PdfCraftApp is code, not text).
    return re.compile(rf"(?:(?<=\\[ntr])|(?<![A-Za-z0-9_])){re.escape(old)}(?![A-Za-z0-9_])")


class Rebrander:
    def __init__(self, app: App):
        self.keep = [re.compile(k) for k in app.keep]
        self.replace = [(old, new) for old, new in app.replace]
        self.links = link_rules(app)
        self.names = [(name_rule(old), new) for old, new in NAMES.items()]
        self.count = 0

    def text(self, s: str) -> str:
        if not any(k in s for k in ("Craft", "craft", "Discord", "discord", "storytold", "GitHub")) and not any(
            old in s for old, _ in self.replace
        ):
            return s
        before = s
        for old, new in self.replace:
            s = s.replace(old, new)
        held: list[str] = []

        def hold(m):
            held.append(m.group(0))
            return f"\x00{len(held) - 1}\x00"

        for k in self.keep:
            s = k.sub(hold, s)
        for pattern, new in self.links:
            s = pattern.sub(new, s)
        for pattern, new in self.names:
            s = pattern.sub(new, s)
        s = re.sub(r"\b([Aa]) (?=EASI\b)", r"\1n ", s)
        s = re.sub(r"\x00(\d+)\x00", lambda m: held[int(m.group(1))], s)
        if s != before:
            self.count += 1
        return s

    def rust(self, source: str) -> str:
        out, last = [], 0
        for start, end in rust_literals(source):
            out.append(source[last:start])
            out.append(self.text(source[start:end]))
            last = end
        out.append(source[last:])
        return "".join(out)


STALE = re.compile(r"ArtCraft|[Dd]iscord|Crafting|storytold|getartcraft|(?<![A-Za-z])[A-Z][A-Za-z]*Craft")
_RS_PAIR = re.compile(r'"((?:[^"\\\n]|\\.)*)"(\s*(?:=>|,)\s*)"((?:[^"\\\n]|\\.)*)"')


def fix_catalog(path: Path, text: str) -> str:
    """Catalog entries are `key -> translation`, keyed by the English text."""
    if path.suffix == ".tsv":
        lines = []
        for line in text.split("\n"):
            cells = line.split("\t")
            if line.startswith("#"):
                # Catalog comments are compiled in: no upstream org or brand names in them.
                lines.append(re.sub(r"ArtCraft\s*", "", line.replace("storytold/", "")))
                continue
            if len(cells) >= 2 and STALE.search(cells[-1]) and not STALE.search(cells[-2]):
                cells[-1] = cells[-2]
            lines.append("\t".join(cells))
        return "\n".join(lines)
    if path.suffix == ".rs" and "i18n" in path.parts:
        def pair(m):
            key, sep, value = m.groups()
            return f'"{key}"{sep}"{key}"' if STALE.search(value) and not STALE.search(key) else m.group(0)
        return _RS_PAIR.sub(pair, text)
    return text


DATA_SUFFIXES = {".tsv", ".ftl", ".txt", ".html", ".js", ".css", ".json", ".csv", ".md"}


def rebrand_tree(app: App, tree: Path, roots: list[Path] | None = None, label: str = "") -> int:
    r = Rebrander(app)
    changed = 0
    roots = roots or [tree / "crates", tree / "apps" / f"{app.key}-web"]
    for root in roots:
        for path in sorted(root.rglob("*")):
            if not path.is_file() or "target" in path.parts:
                continue
            if path.suffix == ".md" and path.parent == root:
                continue
            if path.suffix != ".rs" and path.suffix not in DATA_SUFFIXES:
                continue
            try:
                source = path.read_text()
            except UnicodeDecodeError:
                continue
            result = r.rust(source) if path.suffix == ".rs" else r.text(source)
            result = fix_catalog(path, result)
            if result != source:
                path.write_text(result)
                changed += 1
    print(f"[{app.key}] {label + ': ' if label else ''}rebranded {r.count} strings in {changed} files")
    return changed


def brand_shell(app: App, tree: Path) -> None:
    """BoxPower's favicon as the browser tab's icon, and the raw pixels patches draw in
    place of upstream artwork; the desktop updater's display name (not in the web build,
    but compiled by the tests)."""
    assets = ROOT / "assets"
    shutil.copy(assets / "boxpower-favicon-48.rgba", tree / "crates" / "ui-egui" / "src")
    web = tree / "apps" / f"{app.key}-web"
    shutil.copy(assets / "boxpower-favicon.ico", web)
    index = web / "index.html"
    html = re.sub(r'[ \t]*<link data-trunk rel="icon"[^>]*>\n?', "", index.read_text())
    html = html.replace("</head>", '  <link data-trunk rel="icon" href="boxpower-favicon.ico"/>\n</head>')
    index.write_text(html)
    lib = tree / "crates" / "ui-egui" / "src" / "lib.rs"
    head = "pub const UPDATE_APP: craft_update::app::App = craft_update::app::App {\n"
    if head in (text := lib.read_text()):
        lib.write_text(text.replace(head, f'{head}    name: "{app.name}",\n'))


def remap_paths(tree: Path) -> None:
    """Build-machine paths out of the wasm: panic locations carry every dependency's
    absolute path. Added to the checkout's cargo config, so a target table's own
    rustflags (pdfcraft's +simd128) are kept rather than replaced by RUSTFLAGS."""
    home = Path.home()
    cargo_home = Path(os.environ.get("CARGO_HOME", home / ".cargo"))
    rustup_home = Path(os.environ.get("RUSTUP_HOME", home / ".rustup"))
    flags = [
        f"--remap-path-prefix={cargo_home}=/cargo",
        f"--remap-path-prefix={rustup_home}=/rustup",
        f"--remap-path-prefix={tree}=/src",
        f"--remap-path-prefix={WORK}=/work",
    ]
    config = tree / ".cargo" / "config.toml"
    config.parent.mkdir(exist_ok=True)
    text = config.read_text() if config.exists() else ""
    section = "[target.wasm32-unknown-unknown]"
    quoted = ", ".join(json.dumps(f) for f in flags)
    if section in text:
        m = re.search(re.escape(section) + r"\s*\nrustflags\s*=\s*\[(.*?)\]", text, re.S)
        if not m:
            sys.exit(f"error: {config} has {section} without a one-array rustflags")
        text = text[: m.start(1)] + m.group(1).rstrip() + ", " + quoted + text[m.end(1) :]
    else:
        text += f"\n# easi-editors: no build-machine paths in the wasm\n{section}\nrustflags = [{quoted}]\n"
    config.write_text(text)


CRAFT_LIBS = "https://github.com/storytold/craft-libs"


def vendor_craft_libs(app: App, tree: Path) -> None:
    """Upstream moves shared code (file formats, DWG, themes) into craft-libs, a git dependency
    the app's own rebrand never reached. This checks it out at the rev the app's Cargo.lock
    pins (work/<app>/craft-libs), applies apps/<app>/craft-libs-patches/*.patch, rebrands
    the crates the app uses, and points cargo at them with a [patch] in the checkout's
    .cargo/config.toml. An app with no craft-libs dependency is left as it is."""
    lock = tomllib.loads((tree / "Cargo.lock").read_text())
    prefix = f"git+{CRAFT_LIBS}?rev="
    used = {p["name"]: p["source"].split("#", 1)[1] for p in lock.get("package", []) if p.get("source", "").startswith(prefix)}
    if not used:
        return
    # One [patch] serves one rev: the one most packages use. A package at another rev (pdfcraft's
    # desktop-only craft-nightly) keeps upstream's copy, and the brand gate still checks the build.
    counts: dict[str, int] = {}
    for r in used.values():
        counts[r] = counts.get(r, 0) + 1
    rev = max(counts, key=counts.get)
    others = sorted(name for name, r in used.items() if r != rev)
    if others:
        print(f"[{app.key}] craft-libs: {', '.join(others)} pinned at another rev; left on upstream's copy")
    used = {name: r for name, r in used.items() if r == rev}
    libs = WORK / app.key / "craft-libs"
    if libs.exists():
        shutil.rmtree(libs)
    libs.mkdir(parents=True)
    git(libs, "init", "-q")
    for _ in range(4):  # GitHub drops long fetches now and then
        if run(["git", "fetch", "-q", "--depth", "1", CRAFT_LIBS, rev], cwd=libs, check=False).returncode == 0:
            break
    else:
        sys.exit(f"error: could not fetch craft-libs at {rev}")
    git(libs, "-c", "advice.detachedHead=false", "checkout", "-q", "FETCH_HEAD")
    for patch in sorted((ROOT / "apps" / app.key / "craft-libs-patches").glob("*.patch")):
        git(libs, "apply", "--whitespace=nowarn", str(patch))
        print(f"[{app.key}] craft-libs: applied {patch.name}")
    # Package name -> its folder, for the packages the app's lock file names.
    folders: dict[str, Path] = {}
    for manifest in libs.rglob("Cargo.toml"):
        if "target" in manifest.parts:
            continue
        name = tomllib.loads(manifest.read_text()).get("package", {}).get("name")
        if name in used:
            folders[name] = manifest.parent
    missing = sorted(set(used) - set(folders))
    if missing:
        sys.exit(f"error: craft-libs at {rev[:9]} has no package {', '.join(missing)}")
    rebrand_tree(app, libs, roots=sorted(set(folders.values())), label="craft-libs")
    entries = "\n".join(f"{name} = {{ path = {json.dumps(str(folders[name]))} }}" for name in sorted(folders))
    config = tree / ".cargo" / "config.toml"
    config.parent.mkdir(exist_ok=True)
    text = config.read_text() if config.exists() else ""
    text += f'\n# easi-editors: craft-libs {rev[:9]}, rebranded\n[patch."{CRAFT_LIBS}"]\n{entries}\n'
    config.write_text(text)
    print(f"[{app.key}] craft-libs {rev[:9]}: {len(folders)} packages rebranded and patched in")


def prepare(app: App) -> Path:
    tree = checkout(app, WORK / app.key / "src")
    brand_shell(app, tree)
    rebrand_tree(app, tree)
    vendor_craft_libs(app, tree)
    remap_paths(tree)
    git(tree, "add", "-A")
    git(tree, "commit", "-q", "-m", "easi rebrand")
    return tree


# ---------------------------------------------------------------- brand checks


def _strings(data: bytes):
    for m in re.finditer(rb"[\x20-\x7e\t\xc2-\xf4\x80-\xbf]{5,}", data):
        yield m.group(0).decode("utf-8", "replace")


def offending(app: App, text: str) -> list[str]:
    # In the wasm, strings sit back to back ("CADCraft PDFVector PDF…"), so a pattern's
    # closing word boundary is dropped here; the rebrand applies them as written.
    allow = [re.compile(re.sub(r"\\b$", "", a)) for a in GLOBAL_ALLOW + app.keep + app.allow]
    cleaned = text
    for a in allow:
        cleaned = a.sub(lambda m: "\x01" * len(m.group(0)), cleaned)
    hits = []
    for m in BANNED.finditer(cleaned):
        a, b = max(0, m.start() - 60), min(len(text), m.end() + 60)
        hits.append(text[a:b].replace("\n", "⏎").replace("\t", "⇥"))
    return hits


def gate(app: App, site: Path) -> None:
    """Fails when the built site still names ArtCraft, an upstream app or a build path,
    other than the data names the app's `keep`/`allow` list."""
    found: dict[str, int] = {}
    for path in sorted(site.rglob("*")):
        if path.suffix not in (".wasm", ".js", ".html", ".css"):
            continue
        for s in _strings(path.read_bytes()):
            for hit in offending(app, s):
                key = f"{path.name.split('-')[0]}: {hit}"
                found[key] = found.get(key, 0) + 1
    if found:
        print(f"[{app.key}] brand gate: {len(found)} strings still name upstream:")
        for hit, count in sorted(found.items()):
            print(f"  {count:4d}× {hit}")
        sys.exit(f"error: {app.key} failed the brand gate")
    print(f"[{app.key}] brand gate passed")


def web_crates(tree: Path, app: App) -> list[Path]:
    """Source folders of every crate the web app compiles (normal dependencies, wasm)."""
    meta = json.loads(
        run(
            ["cargo", "metadata", "--format-version", "1", "--filter-platform", "wasm32-unknown-unknown"],
            cwd=tree,
            capture=True,
        ).stdout
    )
    by_id = {p["id"]: p for p in meta["packages"]}
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    root = next(p["id"] for p in meta["packages"] if p["name"] == f"{app.key}-web")
    seen, todo = set(), [root]
    while todo:
        pid = todo.pop()
        if pid in seen:
            continue
        seen.add(pid)
        for dep in nodes[pid]["deps"]:
            if any(k["kind"] in (None, "normal") for k in dep["dep_kinds"]):
                todo.append(dep["pkg"])
    dirs = []
    for pid in seen:
        manifest = Path(by_id[pid]["manifest_path"]).parent
        src = by_id[pid].get("source") or ""
        if src.startswith("registry+"):
            continue  # crates.io dependencies: not ours, not ArtCraft's
        dirs.append(manifest)
    return sorted(dirs)


def scan(app: App) -> int:
    """The gate over source: string literals and data files of the crates the web build
    compiles, tests left out. Quicker than a build; the built gate has the last word."""
    tree = WORK / app.key / "src"
    total = 0
    for crate in web_crates(tree, app):
        for path in sorted(crate.rglob("*")):
            if not path.is_file() or "tests" in path.relative_to(crate).parts or "target" in path.parts:
                continue
            if path.name in ("tests.rs",) or path.name.endswith("_tests.rs"):
                continue
            if path.suffix == ".rs":
                source = path.read_text(errors="replace")
                # Leave out `#[cfg(test)] mod … { … }` at the end of a file, the usual layout.
                cut = re.search(r"\n#\[cfg\(test\)\]\s*\nmod \w+ \{", source)
                if cut:
                    source = source[: cut.start()]
                texts = [(source[s:e], source.count("\n", 0, s) + 1) for s, e in rust_literals(source)]
            elif path.suffix in DATA_SUFFIXES - {".md"}:
                texts = [(line, i + 1) for i, line in enumerate(path.read_text(errors="replace").splitlines())]
            else:
                continue
            for text, line in texts:
                for hit in offending(app, text):
                    total += 1
                    try:
                        where = path.relative_to(tree)
                    except ValueError:
                        where = Path("…") / path.relative_to(Path.home())
                    print(f"{where}:{line}: {hit}")
    print(f"[{app.key}] source scan: {total} strings still name upstream")
    return total


# ---------------------------------------------------------------- build and package


def test(app: App, tree: Path, env: dict) -> None:
    skips = [arg for name in app.test_skips for arg in ("--skip", name)]
    for command in app.tests:
        cmd = command.split()
        if "--" not in cmd and skips:
            cmd += ["--"]
        run(cmd + skips, cwd=tree, env=env)


def build(app: App, skip_tests: bool) -> Path:
    tree = prepare(app)
    env = dict(os.environ, CARGO_TARGET_DIR=str(WORK / app.key / "target"))
    # About shows the build's commit where the app reads one (Word, Slides): the upstream
    # commit it was built from; without it Word says "development build".
    upstream_sha = git(tree, "rev-parse", "HEAD~2", capture=True).stdout.strip()
    env[f"{app.key.upper()}_BUILD_SHA"] = upstream_sha
    if not skip_tests:
        test(app, tree, env)
    run(["trunk", "build", "--release"], cwd=tree / "apps" / f"{app.key}-web", env=env)
    site = tree / "dist" / "web"
    if not (site / "index.html").exists():
        sys.exit(f"error: no {site}/index.html")
    if 'rel="icon" href="./boxpower-favicon' not in (site / "index.html").read_text():
        sys.exit(f"error: {app.key} built without the BoxPower tab icon")
    if app.models:
        run(app.models.format(site=site), cwd=tree, env=env)
    gate(app, site)
    (site / ".trunk-lock").unlink(missing_ok=True)
    for doc in ("LICENSE-MIT", "LICENSE-APACHE", "NOTICE", "ATTRIBUTION.md"):
        if (tree / doc).exists():
            shutil.copy(tree / doc, site / doc)
    commit = run(["git", "rev-parse", "--short", "HEAD"], cwd=ROOT, capture=True, check=False).stdout.strip()
    (site / "EASI-BUILD.txt").write_text(
        f"{app.name} {app.release}\n"
        f"Built from {app.repo} {app.tag} by boxpower-software/easi-editors {commit or '(uncommitted)'}.\n"
        f"Licences: LICENSE-MIT, LICENSE-APACHE, NOTICE and ATTRIBUTION.md in this folder.\n"
    )
    return package(app, site)


def package(app: App, site: Path) -> Path:
    OUT.mkdir(exist_ok=True)
    zip_path = OUT / f"{app.slug}-web-{app.release}.zip"
    with zipfile.ZipFile(zip_path, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
        for path in sorted(site.rglob("*")):
            if path.is_file():
                info = zipfile.ZipInfo(str(path.relative_to(site)), date_time=(2020, 1, 1, 0, 0, 0))
                info.compress_type = zipfile.ZIP_DEFLATED
                info.external_attr = 0o644 << 16
                z.writestr(info, path.read_bytes())
    digest = hashlib.sha256(zip_path.read_bytes()).hexdigest()
    (OUT / f"{zip_path.name}.sha256").write_text(f"{digest}  {zip_path.name}\n")
    print(f"[{app.key}] {zip_path.relative_to(ROOT)}  sha256 {digest}")
    return zip_path


def install(app: App, easi: Path) -> None:
    zip_path = OUT / f"{app.slug}-web-{app.release}.zip"
    if not zip_path.exists():
        sys.exit(f"error: no {zip_path}; run build first")
    target = easi / "public" / "editors" / app.key
    if target.exists():
        shutil.rmtree(target)
    target.mkdir(parents=True)
    with zipfile.ZipFile(zip_path) as z:
        z.extractall(target)
    (target / ".version").write_text(f"{app.release} {app.name}\n")
    print(f"[{app.key}] installed {zip_path.name} in {target}")


def main() -> None:
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument(
        "command",
        choices=["status", "bump", "checkout", "rebase", "release", "new-patch", "prepare", "scan", "build", "install"],
    )
    p.add_argument("app", nargs="?", default="all", choices=APPS + ["all"])
    p.add_argument("arg", nargs="?", help="patch name (new-patch) or EASI checkout (install)")
    p.add_argument("--skip-tests", action="store_true")
    p.add_argument("--from", dest="old_tag", help="rebase: the tag the patches were written on")
    p.add_argument("--continue", dest="resume", action="store_true", help="rebase: after fixing a conflict")
    p.add_argument("--to", help="bump: the upstream tag to pin (default: the newest stable one)")
    a = p.parse_args()
    if a.command in ("bump", "rebase", "release") and a.app == "all":
        sys.exit(f"usage: {a.command} takes one app")
    failed = 0
    for key in APPS if a.app == "all" else [a.app]:
        app = load(key)
        if a.command == "status":
            failed += status(app) > 0
        elif a.command == "bump":
            bump(app, a.to)
        elif a.command == "release":
            release(app)
        elif a.command == "checkout":
            checkout(app, WORK / key / "edit")
        elif a.command == "rebase":
            rebase(app, a.old_tag, a.resume)
        elif a.command == "new-patch":
            new_patch(app, a.arg or sys.exit("usage: new-patch <app> <name>"))
        elif a.command == "prepare":
            prepare(app)
        elif a.command == "scan":
            failed += scan(app) > 0
        elif a.command == "build":
            build(app, a.skip_tests)
        elif a.command == "install":
            install(app, Path(a.arg or sys.exit("usage: install <app> <easi-dir>")).resolve())
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
