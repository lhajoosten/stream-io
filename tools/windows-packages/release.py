"""Validate a Rolling Release and append missing desktop assets. No release mutations besides POST assets."""

import json
import os
from pathlib import Path
import re
import sys
from urllib.request import HTTPRedirectHandler, Request, build_opener

from packages import REPOSITORY, Preview, digest, git, require, verify


def validate_dispatch(env, publishing):
    require(env["GITHUB_EVENT_NAME"] == "workflow_dispatch"
            and env["GITHUB_REPOSITORY"] == REPOSITORY and env["DEFAULT_BRANCH"] == "main"
            and env["GITHUB_REF"] == "refs/heads/main" and env["GITHUB_REF_PROTECTED"] == "true",
            "Dispatch only from protected default main")
    require(env["PUBLISH"] in ("yes", "no"), "Invalid publication choice")
    if publishing or env["PUBLISH"] == "yes":
        require(env["PUBLISH"] == "yes" and env["OPT_IN"] == "true",
                "Publication requires explicit dispatch and repository opt-in")
    number = r"(?:0|[1-9][0-9]*)"
    tag, sha = env["TAG"], env["SOURCE_SHA"]
    require(re.fullmatch(rf"v{number}\.{number}\.{number}", tag), "Expected vX.Y.Z")
    require(re.fullmatch("[0-9a-f]{40}", sha), "Expected full lowercase commit SHA")
    return tag, sha


def check_landing(tag, sha, main):
    require(git(".", "rev-parse", "HEAD").decode().strip() == main, "Wrong tools checkout")
    history = git(".", "rev-list", "--first-parent", main).decode().splitlines()
    require(sha in history, "Release is outside main history")
    record = json.loads(git(".", "show", f"{sha}:.rolling-release/review.json"))
    parent = git(".", "rev-parse", f"{sha}^").decode().strip()
    require(record["repository"] == REPOSITORY and record["branch"] == "main"
            and record["source"] == parent and "v" + record["version"] == tag,
            "Expected the reviewed Rolling Release landing")


class NoRedirect(HTTPRedirectHandler):
    def redirect_request(self, *args):
        return None


def github(path, body=None):
    host = "api.github.com" if body is None else "uploads.github.com"
    headers = {
        "Accept": "application/vnd.github+json",
        "Authorization": "Bearer " + os.environ["GH_TOKEN"],
        "X-GitHub-Api-Version": "2022-11-28",
    }
    if body is not None:
        headers["Content-Type"] = {
            "zip": "application/zip",
            "exe": "application/octet-stream",
        }.get(path.rsplit(".", 1)[-1], "text/plain")
    request = Request(f"https://{host}/repos/{REPOSITORY}/{path}", data=body, headers=headers)
    with build_opener(NoRedirect()).open(request, timeout=60) as response:
        return json.load(response)


def release_id(api, tag, sha, uploading, *, authors=None):
    release = api(f"releases/tags/{tag}")
    require(release["tag_name"] == release["name"] == tag and release["target_commitish"] == sha
            and release["draft"] is False and release["prerelease"] is False,
            "Expected an existing published Rolling Release for this revision")
    if authors is not None:
        require(release["author"]["login"] in authors, "Unexpected release author")
    if uploading:
        require(release.get("immutable") is False, "Release must allow asset uploads")
    require(type(release["id"]) is int and release["id"] > 0, "Invalid release ID")
    # Rolling Release creates a lightweight tag directly at the landing commit.
    ref = api(f"git/ref/tags/{tag}")
    require(ref["ref"] == f"refs/tags/{tag}" and ref["object"]["type"] == "commit"
            and ref["object"]["sha"] == sha, "Release tag is missing or moved")
    return release["id"]


def check_asset(asset, name, data):
    require(asset["name"] == name and asset["state"] == "uploaded"
            and asset["size"] == len(data) and asset["digest"] == "sha256:" + digest(data),
            f"Missing digest, incomplete or conflicting asset: {name}")


def existing(api, release, assets):
    wanted = {name.casefold(): name for name in assets}
    matches = set()
    for page in range(1, 11):
        items = api(f"releases/{release}/assets?per_page=100&page={page}")
        for item in items:
            name = wanted.get(item["name"].casefold())
            if name:
                require(name not in matches, f"Duplicate release asset: {name}")
                check_asset(item, name, assets[name])
                matches.add(name)
        if len(items) < 100:
            return matches
    raise ValueError("Too many release assets to verify safely")


def publish(api, preview, expected_id, checksum, folder):
    assets = verify(preview, folder, checksum)

    append_assets(api, preview.tag, preview.revision, expected_id, assets)


def append_assets(api, tag, sha, expected_id, assets, *, authors=None):
    """Attach prevalidated files in order. Never delete or overwrite a release asset."""
    def recheck():
        require(release_id(api, tag, sha, True, authors=authors) == expected_id,
                "Release replaced during build")

    recheck()
    present = existing(api, expected_id, assets)  # Reject any conflicts before the first POST.
    for name, data in assets.items():
        if name in present:
            print(f"Already present and identical: {name}")
            continue
        recheck()
        uploaded = api(f"releases/{expected_id}/assets?name={name}", data)
        check_asset(uploaded, name, data)
        print(f"Verified {digest(data)}  {name}")
    require(existing(api, expected_id, assets) == set(assets), "Incomplete upload")
    recheck()


def main():
    require(sys.argv[1:] in (["check"], ["publish"]), "Choose check or publish")
    publishing = sys.argv[1] == "publish"
    tag, sha = validate_dispatch(os.environ, publishing)
    check_landing(tag, sha, os.environ["GITHUB_SHA"])
    if publishing:
        publish(github, Preview.from_source("."), int(os.environ["RELEASE_ID"]),
                os.environ["CHECKSUM_SHA256"], Path("downloads"))
    else:
        release = release_id(github, tag, sha, os.environ["PUBLISH"] == "yes")
        print(f"Validated {tag} at {sha} for release {release}")
        with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
            print(f"release_id={release}", file=output)


if __name__ == "__main__":
    main()
