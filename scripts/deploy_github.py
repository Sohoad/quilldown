"""Create the GitHub repository, push main, and publish the v0.1.0 release.

Uses the credential Git already stores for github.com; the token is never
printed or written to disk.
"""
import json
import os
import subprocess
import sys
import time
import urllib.error
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OWNER = "Sohoad"
REPO = "quilldown"
def _cargo_version():
    import re

    text = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    m = re.search(r'^version\s*=\s*"([^"]+)"', text, re.M)
    return m.group(1)


VERSION = _cargo_version()
TAG = f"v{VERSION}"
ASSETS = [
    ROOT / "dist" / f"Quilldown-v{VERSION}-windows-x64-portable.zip",
    ROOT / "dist" / f"Quilldown-v{VERSION}-windows-x64.exe",
]
NOTES = ROOT / "docs" / f"RELEASE_NOTES_v{VERSION}.md"


def credential():
    p = subprocess.run(
        ["git", "credential", "fill"],
        input="protocol=https\nhost=github.com\n\n",
        capture_output=True,
        text=True,
        check=True,
    )
    data = dict(line.split("=", 1) for line in p.stdout.splitlines() if "=" in line)
    return data["password"]


TOKEN = credential()


def api(method, url, payload=None, raw=None, content_type="application/json"):
    data = None
    headers = {
        "Authorization": f"Bearer {TOKEN}",
        "User-Agent": "quilldown-release",
        "Accept": "application/vnd.github+json",
        "X-GitHub-Api-Version": "2022-11-28",
    }
    if payload is not None:
        data = json.dumps(payload).encode("utf-8")
        headers["Content-Type"] = "application/json"
    if raw is not None:
        data = raw
        headers["Content-Type"] = content_type
    req = urllib.request.Request(url, data=data, headers=headers, method=method)
    try:
        with urllib.request.urlopen(req, timeout=180) as r:
            body = r.read()
            return r.status, json.loads(body) if body else None
    except urllib.error.HTTPError as e:
        body = e.read().decode("utf-8", "replace")
        return e.code, body


def ensure_repo():
    status, body = api("GET", f"https://api.github.com/repos/{OWNER}/{REPO}")
    if status == 200:
        print("repo already exists")
        return
    status, body = api(
        "POST",
        "https://api.github.com/user/repos",
        {
            "name": REPO,
            "description": "Quilldown · 轻巧落笔，安静成文。Rust + GPUI 打造的便携式 Markdown 编辑器。",
            "homepage": f"https://github.com/{OWNER}/{REPO}",
            "private": False,
            "has_issues": True,
            "has_projects": False,
            "has_wiki": False,
        },
    )
    print("create repo:", status)
    if status not in (200, 201):
        print(body)
        sys.exit(1)


def git(*args):
    print("git", " ".join(args))
    subprocess.run(["git", *args], cwd=ROOT, check=True)


def push_code():
    if not (ROOT / ".git").exists():
        git("init", "-b", "main")
    git("add", "-A")
    # allow an empty commit only if nothing changed
    diff = subprocess.run(["git", "diff", "--cached", "--quiet"], cwd=ROOT)
    if diff.returncode != 0:
        git("commit", "-m", f"release: Quilldown {TAG} — portable Markdown studio")
    remotes = subprocess.run(["git", "remote"], cwd=ROOT, capture_output=True, text=True).stdout.split()
    if "origin" not in remotes:
        git("remote", "add", "origin", f"https://github.com/{OWNER}/{REPO}.git")
    git("push", "-u", "origin", "main")


def ensure_release():
    status, body = api("GET", f"https://api.github.com/repos/{OWNER}/{REPO}/releases/tags/{TAG}")
    if status == 200:
        print("release already exists")
        return body
    notes = NOTES.read_text(encoding="utf-8")
    status, body = api(
        "POST",
        f"https://api.github.com/repos/{OWNER}/{REPO}/releases",
        {
            "tag_name": TAG,
            "target_commitish": "main",
            "name": f"Quilldown {TAG}",
            "body": notes,
            "draft": False,
            "prerelease": False,
        },
    )
    print("create release:", status)
    if status not in (200, 201):
        print(body)
        sys.exit(1)
    return body


def upload_assets(release):
    existing = {a["name"]: a["id"] for a in release.get("assets", [])}
    upload_url = release["upload_url"].split("{")[0]
    for path in ASSETS:
        if not path.exists():
            print("missing asset:", path)
            sys.exit(1)
        if path.name in existing:
            status, _ = api(
                "DELETE", f"https://api.github.com/repos/{OWNER}/{REPO}/releases/assets/{existing[path.name]}"
            )
            print("removed old asset", path.name, status)
        ctype = "application/zip" if path.suffix == ".zip" else "application/octet-stream"
        status, body = api(
            "POST",
            f"{upload_url}?name={path.name}",
            raw=path.read_bytes(),
            content_type=ctype,
        )
        print("upload", path.name, status)
        if status not in (200, 201):
            print(body)
            sys.exit(1)


if __name__ == "__main__":
    ensure_repo()
    push_code()
    release = ensure_release()
    upload_assets(release)
    print("done:", release.get("html_url"))
