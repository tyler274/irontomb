"""Synthetic Pages checks for nested reload, cache upgrades and backup transfer."""

from __future__ import annotations

import json
import re
import subprocess
import unittest
from pathlib import Path
from urllib.parse import urljoin, urlparse

ROOT = Path(__file__).resolve().parents[3]
WEB = ROOT / "web"
DIST = WEB / "dist"
PREFIX = "/irontomb/"
FORBIDDEN = ("token", "api_key", "secret", "password", "authorization")


def forbidden(value):
    if isinstance(value, dict):
        return any(key.lower() in FORBIDDEN or forbidden(child) for key, child in value.items())
    if isinstance(value, list):
        return any(forbidden(item) for item in value)
    return False


def connector(value):
    if isinstance(value, dict):
        keys = set(value)
        if {"entities", "ids"} <= keys or {"pages", "sha256"} <= keys:
            return True
        if {"kind", "page", "owner"} <= keys:
            return True
        return any(connector(child) for child in value.values())
    if isinstance(value, list):
        return any(connector(item) for item in value)
    return False


def reject_artifact(text):
    parsed = json.loads(text)
    if forbidden(parsed):
        raise ValueError("Credential-bearing artifact rejected.")
    if connector(parsed):
        raise ValueError("Connector snapshot rejected.")
    return parsed


def asset_urls(html, base):
    found = re.findall(r"""(?:href|src)=["']([^"']+\.(?:css|js|wasm))["']""", html)
    return [urljoin(base, item) for item in found]


class PagesCache:
    def __init__(self, scope=PREFIX):
        self.scope = f"https://example.test{scope}"
        self.stores = {}
        self.installed = None

    def name_for(self, html):
        assets = sorted(set(asset_urls(html, self.scope)))
        return f"irontomb:{self.scope}:{'|'.join(assets)}"

    def install(self, html, files):
        name = self.name_for(html)
        cache = {self.scope: html}
        for url in asset_urls(html, self.scope):
            path = urlparse(url).path
            filename = path.rsplit("/", 1)[-1]
            if filename not in files:
                raise AssertionError(f"missing cached asset {filename}")
            cache[url] = files[filename]
        self.stores[name] = cache
        self.installed = name
        return name

    def installed_name(self):
        name = self.installed
        if not name or not name.startswith(f"irontomb:{self.scope}:"):
            return None
        cache = self.stores.get(name)
        if cache is None or self.scope not in cache:
            return None
        return name

    def activate(self):
        keep = self.installed_name()
        for key, cache in list(self.stores.items()):
            if not key.startswith("irontomb:"):
                continue
            if keep and key == keep:
                continue
            html = cache.get(self.scope)
            if html is None:
                del self.stores[key]
                continue
            if keep or key != self.name_for(html) or not key.startswith(f"irontomb:{self.scope}:"):
                del self.stores[key]

    def current(self):
        name = self.installed_name()
        if name:
            return self.stores[name]
        for key, cache in self.stores.items():
            if key.startswith(f"irontomb:{self.scope}:") and self.scope in cache:
                return cache
        raise FileNotFoundError(self.scope)

    def fetch(self, url, mode, online, network):
        if not url.startswith(self.scope):
            return None
        key = self.scope if mode == "navigate" else url
        cache = self.current()
        if online:
            body = network(url, mode)
            cache[key] = body
            return body
        if key in cache:
            return cache[key]
        if url in cache:
            return cache[url]
        raise FileNotFoundError(url)


class PagesBoardTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        index = DIST / "index.html"
        if not index.is_file():
            raise AssertionError("web/dist is missing; run the named Trunk build first")
        cls.html = index.read_text()
        cls.files = {path.name: path.read_bytes() for path in DIST.iterdir() if path.is_file()}
        cls.sw = (WEB / "sw.js").read_text()
        cls.storage = (WEB / "storage.js").read_text()

    def test_nested_links_and_assets_stay_under_prefix(self):
        self.assertIn('<base href="/irontomb/">', self.html)
        assets = asset_urls(self.html, f"https://example.test{PREFIX}")
        self.assertTrue(assets)
        for url in assets:
            parsed = urlparse(url)
            self.assertTrue(parsed.path.startswith(PREFIX), url)
            self.assertFalse(parsed.path.startswith(f"{PREFIX}issues/"), url)
        nested_page = f"https://example.test{PREFIX}issues/IT-40"
        without_base = urljoin(nested_page, "./storage.js")
        self.assertEqual(urlparse(without_base).path, f"{PREFIX}issues/storage.js")
        with_base = urljoin(f"https://example.test{PREFIX}", "./storage.js")
        self.assertEqual(urlparse(with_base).path, f"{PREFIX}storage.js")
        issue_link = urljoin(f"https://example.test{PREFIX}", "issues/IT-40")
        self.assertEqual(urlparse(issue_link).path, f"{PREFIX}issues/IT-40")
        wasm = [name for name in self.files if re.fullmatch(r"irontomb-web-[a-f0-9]+_bg\.wasm", name)]
        script = [name for name in self.files if re.fullmatch(r"irontomb-web-[a-f0-9]+\.js", name)]
        style = [name for name in self.files if re.fullmatch(r"style-[a-f0-9]+\.css", name)]
        self.assertEqual(len(wasm), 1)
        self.assertEqual(len(script), 1)
        self.assertEqual(len(style), 1)
        for name in (*wasm, *script, *style, "storage.js", "sw.js"):
            self.assertIn(name, self.files)
            self.assertIn(f"{PREFIX}{name}", self.html.replace("./", PREFIX) or self.html)
        for name in (*wasm, *script, *style):
            self.assertIn(f"{PREFIX}{name}", self.html)

    def test_fresh_nested_visit_reloads_offline(self):
        cache = PagesCache()
        cache.install(self.html, self.files)
        nested = f"https://example.test{PREFIX}issues/IT-40"

        def online(url, mode):
            if mode == "navigate":
                return self.html
            name = urlparse(url).path.rsplit("/", 1)[-1]
            return self.files[name]

        first = cache.fetch(nested, "navigate", True, online)
        self.assertEqual(first, self.html)
        offline = cache.fetch(nested, "navigate", False, online)
        self.assertEqual(offline, self.html)
        wasm = next(name for name in self.files if name.endswith("_bg.wasm"))
        asset = cache.fetch(f"https://example.test{PREFIX}{wasm}", "cors", False, online)
        self.assertEqual(asset, self.files[wasm])
        outside = cache.fetch("https://example.test/other/app.js", "cors", False, online)
        self.assertIsNone(outside)

    def test_asset_upgrade_evicts_stale_mixed_bundle(self):
        cache = PagesCache()
        first = cache.install(self.html, self.files)
        cache.stores["irontomb:https://stale.test/irontomb/:old"] = {cache.scope: "stale"}
        css = next(name for name in self.files if name.endswith(".css"))
        upgraded_html = self.html.replace(css, "style-ffffffffffffffff.css")
        upgraded_files = dict(self.files)
        upgraded_files["style-ffffffffffffffff.css"] = b"next"
        second = cache.install(upgraded_html, upgraded_files)
        self.assertNotEqual(first, second)
        cache.activate()
        self.assertNotIn(first, cache.stores)
        self.assertNotIn("irontomb:https://stale.test/irontomb/:old", cache.stores)
        self.assertEqual(list(cache.stores), [second])
        nested = f"https://example.test{PREFIX}issues/IT-40"

        def offline(url, mode):
            raise AssertionError(url)

        self.assertEqual(cache.fetch(nested, "navigate", False, offline), upgraded_html)
        with self.assertRaises(FileNotFoundError):
            cache.fetch(f"https://example.test{PREFIX}{css}", "cors", False, offline)
        self.assertIn("self.registration.scope", self.sw)
        self.assertIn("req.mode === 'navigate'", self.sw)
        self.assertIn("caches.delete", self.sw)
        workflow = (ROOT / ".github/workflows/pages.yml").read_text()
        self.assertIn("web/dist/404.html", workflow)
        self.assertIn("publish", workflow)
        self.assertIn("default: false", workflow)

    def test_asset_upgrade_keeps_lower_sorting_fingerprint(self):
        cache = PagesCache()
        first = cache.install(self.html, self.files)
        css = next(name for name in self.files if name.endswith(".css"))
        next_css = "style-0000000000000000.css"
        self.assertLess(next_css, css)
        upgraded_html = self.html.replace(css, next_css)
        upgraded_files = dict(self.files)
        upgraded_files[next_css] = b"earlier"
        second = cache.install(upgraded_html, upgraded_files)
        self.assertNotEqual(first, second)
        self.assertLess(second, first)
        cache.activate()
        self.assertNotIn(first, cache.stores)
        self.assertEqual(list(cache.stores), [second])
        nested = f"https://example.test{PREFIX}issues/IT-40"

        def offline(url, mode):
            raise AssertionError(url)

        shell = cache.fetch(nested, "navigate", False, offline)
        self.assertEqual(shell, upgraded_html)
        self.assertIn(next_css, shell)
        self.assertNotIn(css, shell)
        self.assertEqual(
            cache.fetch(f"https://example.test{PREFIX}{next_css}", "cors", False, offline),
            b"earlier",
        )
        with self.assertRaises(FileNotFoundError):
            cache.fetch(f"https://example.test{PREFIX}{css}", "cors", False, offline)

    def test_offline_reopen_export_and_desktop_restore(self):
        legacy = {
            "version": 1,
            "issues": [
                {
                    "id": 40,
                    "title": "Nested visit",
                    "description": "",
                    "status": "todo",
                    "comments": ["offline"],
                }
            ],
        }
        reject_artifact(json.dumps(legacy))
        result = subprocess.run(
            [
                "cargo",
                "test",
                "--manifest-path",
                str(WEB / "Cargo.toml"),
                "--offline",
                "--locked",
                "--",
                "--nocapture",
            ],
            cwd=ROOT,
            check=False,
            capture_output=True,
            text=True,
        )
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn("restores_legacy_board_and_desktop_archive", result.stdout)
        self.assertIn("offline_reload_keeps_created_items", result.stdout)
        self.assertNotIn("FAILED", result.stdout)

    def test_rejects_credential_and_connector_artifacts(self):
        with self.assertRaisesRegex(ValueError, "Credential"):
            reject_artifact(json.dumps({"version": 1, "issues": [], "token": "synthetic"}))
        with self.assertRaisesRegex(ValueError, "Connector"):
            reject_artifact(json.dumps({"entities": [], "ids": []}))
        with self.assertRaisesRegex(ValueError, "Connector"):
            reject_artifact(json.dumps({"pages": [], "sha256": "00"}))
        clean = reject_artifact(json.dumps({"version": 1, "issues": []}))
        self.assertEqual(clean["issues"], [])
        self.assertIn("Credential-bearing artifact rejected.", self.storage)
        self.assertIn("Connector snapshot rejected.", self.storage)
        source = (WEB / "src" / "main.rs").read_text()
        self.assertIn("Credential-bearing artifact rejected.", source)
        self.assertIn("Connector snapshot rejected.", source)


if __name__ == "__main__":
    unittest.main()
