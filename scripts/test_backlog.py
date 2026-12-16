"""Offline publisher tests: no GitHub credentials or network required."""

import io
import unittest
from contextlib import redirect_stderr, redirect_stdout
from unittest.mock import Mock, patch

import backlog


class FakeGitHub:
    def __init__(self):
        self.milestones = []
        self.issues = []
        self.writes = []
        self.reads = []
        self.login = "tyler274"
        self.repo = "tyler274/irontomb"

    def __call__(self, endpoint, payload=None):
        base = "repos/tyler274/irontomb"
        if endpoint == "user":
            return {"login": self.login}
        if endpoint == base:
            return {"full_name": self.repo}
        resource, _, query = endpoint.partition("?")
        rows = {base + "/milestones": self.milestones, base + "/issues": self.issues}[resource]
        if payload is None:
            self.reads.append(endpoint)
            page = int(query.removeprefix("state=all&per_page=100&page="))
            return rows[100 * (page - 1):100 * page]
        self.writes.append(endpoint)
        result = dict(payload, number=len(rows) + 101, state="open")
        if rows is self.issues:
            result["milestone"] = {"number": payload["milestone"]}
        rows.append(result)
        return result


class PublisherTests(unittest.TestCase):
    def setUp(self):
        self.api = FakeGitHub()
        self.data = backlog.load()
        self.out = io.StringIO()
        self.err = io.StringIO()
        for context in (redirect_stdout(self.out), redirect_stderr(self.err)):
            context.__enter__()
            self.addCleanup(context.__exit__, None, None, None)

    def run_mode(self, mode):
        return backlog.reconcile(*self.data, mode, self.api)

    def test_manifest_and_offline_mode(self):
        milestones, issues = self.data
        self.assertEqual(set(milestones), {f"M{i}" for i in range(9)})
        self.assertEqual(set(issues), {f"I{i:02}" for i in range(1, 46)})
        self.assertEqual(issues["I18"]["depends"], ["I01"])
        self.assertEqual(backlog.reconcile(*self.data, "dry-run", Mock(side_effect=AssertionError)), 0)

    def test_publish_resume_and_preserve_humans(self):
        self.assertEqual(self.run_mode("publish"), 0)
        self.assertEqual(len(self.api.writes), 54)
        self.assertEqual(len(self.api.reads), 2)
        first = self.api.issues[0]
        first.update(title="Human title", state="closed")
        first["body"] += "Human addition"
        self.api.milestones[0].update(title="New name", state="closed")
        self.assertIn("I01 #101", self.api.issues[1]["body"])
        self.api.issues.pop()
        self.assertEqual(self.run_mode("publish"), 0)
        self.assertEqual(len(self.api.writes), 55)
        self.assertEqual(self.run_mode("publish"), 0)
        self.assertEqual(len(self.api.writes), 55)
        self.assertTrue(first["body"].endswith("Human addition"))
        self.assertEqual(first["title"], "Human title")

    def test_existing_problem_is_reported_not_overwritten(self):
        self.run_mode("publish")
        self.api.issues[1]["body"] = "Curated by a maintainer"
        self.assertEqual(self.run_mode("publish"), 1)
        self.assertEqual(len(self.api.writes), 54)
        self.assertIn("review blocker links", self.err.getvalue())
        self.assertEqual(self.api.issues[1]["body"], "Curated by a maintainer")

    def test_paginated_duplicates_block_all_writes(self):
        self.api.issues = [{"title": "[I01] PR", "pull_request": {}}] * 99
        self.api.issues.extend([{"title": "[I01] Original"}, {"title": "[I01] Duplicate"}])
        with self.assertRaisesRegex(ValueError, "duplicate"):
            self.run_mode("publish")
        self.assertFalse(self.api.writes)
        self.assertEqual(len(self.api.reads), 3)

    def test_owner_and_repository_guards(self):
        for self.api.login, self.api.repo in [("other", backlog.REPO), ("tyler274", "other/irontomb")]:
            with self.assertRaises(ValueError):
                self.run_mode("publish")
        self.assertFalse(self.api.writes)

    def test_check_and_ready_are_read_only(self):
        self.assertEqual(self.run_mode("check"), 1)
        self.assertFalse(self.api.writes)
        self.run_mode("publish")
        self.api.issues[0]["state"] = "closed"
        self.api.issues[1]["assignees"] = [{"login": "owner"}]
        self.out.truncate(0)
        self.out.seek(0)
        self.assertEqual(self.run_mode("ready"), 0)
        self.assertIn("I18 #", self.out.getvalue())
        self.assertNotIn("I02 #", self.out.getvalue())
        self.assertNotIn("I23 #", self.out.getvalue())
        self.assertEqual(len(self.api.writes), 54)

    def test_invalid_contracts(self):
        for field, value in [("depends", ["I45"]), ("depends", ["I99"]), ("checks", []), ("fixture", "")]:
            milestones, issues = backlog.load()
            issues["I01"][field] = value
            with patch.object(backlog.tomllib, "load", return_value={
                "version": 1, "issues": issues, "milestones": milestones
            }), self.assertRaises(ValueError):
                backlog.load()


if __name__ == "__main__":
    unittest.main()
