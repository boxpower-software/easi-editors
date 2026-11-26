#!/usr/bin/env python3
"""Builds EASI's editors from ArtCraft's open-source apps at pinned upstream tags.

    tools/editors.py checkout <app>   upstream tag + our patches, for writing a new patch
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
    patches = sorted((ROOT / "apps" / app.key / "patches").glob("*.patch"))
    for patch in patches:
        git(dest, "apply", "--whitespace=nowarn", str(patch))
        print(f"[{app.key}] applied {patch.name}")
    git(dest, "add", "-A")
    git(dest, "commit", "-q", "--allow-empty", "-m", f"easi patches ({len(patches)})")
    return dest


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
    number = len(list(folder.glob("*.patch"))) + 1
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
                lines.append(line.replace("storytold/", ""))  # catalog comments are compiled in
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


def rebrand_tree(app: App, tree: Path) -> int:
    r = Rebrander(app)
    changed = 0
    roots = [tree / "crates", tree / "apps" / f"{app.key}-web"]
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
    print(f"[{app.key}] rebranded {r.count} strings in {changed} files")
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


def prepare(app: App) -> Path:
    tree = checkout(app, WORK / app.key / "src")
    brand_shell(app, tree)
    rebrand_tree(app, tree)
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
    p.add_argument("command", choices=["checkout", "new-patch", "prepare", "scan", "build", "install"])
    p.add_argument("app", choices=APPS + ["all"])
    p.add_argument("arg", nargs="?", help="patch name (new-patch) or EASI checkout (install)")
    p.add_argument("--skip-tests", action="store_true")
    a = p.parse_args()
    failed = 0
    for key in APPS if a.app == "all" else [a.app]:
        app = load(key)
        if a.command == "checkout":
            checkout(app, WORK / key / "edit")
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
