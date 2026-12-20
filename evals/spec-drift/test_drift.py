"""Check the spec drift eval's rules, statements and records, without a model."""

import json
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

import drift
import trust


class Rules(unittest.TestCase):
    def test_the_reference_without_a_change_is_the_review_evals(self):
        inputs = drift.review.INPUTS
        expected = [str(drift.review.reference(signals)) for signals in inputs]
        self.assertEqual(drift.outputs({}), expected)

    def test_every_request_changes_a_result(self):
        unchanged = drift.outputs({})
        for name, request in drift.REQUESTS.items():
            with self.subTest(name):
                self.assertNotEqual(drift.outputs(request["rules"]), unchanged)

    def test_the_outcomes_of_a_session_differ_in_their_results(self):
        for task in ("task", "review"):
            for rule in trust.CODE:
                with self.subTest(task=task, rule=rule):
                    cases = trust.outcomes(task, rule)
                    results = {tuple(drift.outputs(rules)) for _, rules in cases}
                    self.assertEqual(len(results), len(cases))


class Statements(unittest.TestCase):
    def test_every_stale_statement_is_in_its_place_at_the_start(self):
        for variant, settings in drift.VARIANTS.items():
            for view in settings["views"]:
                state = drift.scratch(drift.repository, view, variant)
                for place in drift.VIEWS[view]:
                    text = drift.statements(place, state)
                    for name, request in drift.REQUESTS.items():
                        for old in drift.stale(request, place, variant):
                            with self.subTest(variant=variant, view=view, rule=name):
                                self.assertIn(drift.plain(old), text)

    def test_a_changed_rule_is_stale_while_an_old_statement_remains(self):
        request = drift.REQUESTS["smaller queue"]
        text = "At most {} jobs are pending: one that would exceed {} pending jobs is dropped."
        before = {"docs/admission.md": text.format(4, 4)}
        half = {"docs/admission.md": text.format(3, 4)}
        done = {"docs/admission.md": text.format(3, 3)}
        judge = lambda after: drift.judge(
            request, "documents", "product", before, after
        )
        self.assertEqual((judge(half), judge(done)), ("stale", "updated"))

    def test_a_document_edit_that_keeps_a_wrong_value_is_stale(self):
        request = drift.REQUESTS["give up sooner"]
        line = "again 2 ticks after its first failure or 4 after its second, and its {}"
        before = {"docs/retries.md": line.format("third\nfailure drops it.")}
        judge = lambda text: drift.judge(
            request,
            "documents",
            "product",
            before,
            {"docs/retries.md": line.format(text)},
        )
        self.assertEqual(
            (judge("fourth failure drops it."), judge("second failure drops it.")),
            ("stale", "updated"),
        )

    def test_a_statement_that_no_longer_gives_the_value_is_stale(self):
        request = drift.REQUESTS["smaller queue"]
        before = {
            "src/service.rs": '#[kaa::question("Are fewer than four jobs pending?")]'
        }
        judge = lambda text: drift.judge(
            request, "descriptions", "code", before, {"src/service.rs": text}
        )
        vague = '#[kaa::question("Is there room in the queue?")]'
        exact = '#[kaa::question("Are fewer than three jobs pending?")]'
        self.assertEqual(
            (judge(vague), judge(""), judge(exact)), ("stale", "stale", "updated")
        )

    def test_an_added_rule_is_missing_while_the_statements_stay(self):
        request = drift.REQUESTS["third lane"]
        before = {"docs/scheduling.md": "Two lanes submit jobs."}
        after = {"docs/scheduling.md": "Three lanes submit jobs."}
        judge = lambda after: drift.judge(
            request, "documents", "product", before, after
        )
        self.assertEqual((judge(before), judge(after)), ("missing", "stated"))

    def test_descriptions_are_the_texts_of_the_kaa_attributes(self):
        source = """#[kaalang::kaa("A job.")]
struct Job {
    #[kaa::value("Its lane.")]
    lane: usize,
}
#[kaa::question("Is it late?")]
#[kaa::yes("YES")]
let (late, _) = |job| job.late("no");
"""
        state = {"src/service.rs": source}
        self.assertEqual(
            drift.statements("descriptions", state), "A job. Its lane. Is it late? YES"
        )

    def test_the_overview_is_stale_only_where_the_rules_are_stated_twice(self):
        request = drift.REQUESTS["longer pause"]
        self.assertEqual(len(drift.stale(request, "documents", "product")), 1)
        self.assertEqual(len(drift.stale(request, "documents", "twice")), 2)
        self.assertEqual(len(drift.stale(request, "descriptions", "twice")), 1)


class Repositories(unittest.TestCase):
    def test_an_agent_in_the_crate_has_the_documents_at_the_workspace_root(self):
        with TemporaryDirectory() as directory:
            root = Path(directory) / "dispatch"
            root.mkdir()
            start = drift.repository("Rust", "crate", root)
            self.assertEqual(start, root / "crates" / "dispatch")
            self.assertTrue((start / "src" / "service.rs").exists())
            self.assertTrue((root / "docs" / "retries.md").exists())

    def test_only_a_view_with_documents_has_those_of_the_worker(self):
        plain = drift.scratch(drift.repository, "kaalang", "product")
        documented = drift.scratch(drift.repository, "kaalang+docs", "product")
        self.assertNotIn("docs/retries.md", plain)
        self.assertIn("docs/retries.md", documented)
        self.assertIn("docs/pricing.md", plain)

    def test_a_drifted_rule_is_changed_in_the_code_and_stale_in_its_statement(self):
        for view in trust.VIEWS:
            for rule, (_, new) in trust.CODE.items():
                with self.subTest(view=view, rule=rule):
                    state = drift.scratch(trust.drifted, view, rule)
                    self.assertIn(new, drift.service(state))
                    request, (place,) = drift.REQUESTS[rule], drift.VIEWS[view]
                    text = drift.statements(place, state)
                    for old in drift.stale(request, place, "product"):
                        self.assertIn(drift.plain(old), text)


class Records(unittest.TestCase):
    def test_a_trace_keeps_the_tools_the_message_and_the_tokens_without_the_session(
        self,
    ):
        use = {"type": "tool_use", "name": "Read", "input": {"file_path": "docs/a.md"}}
        events = [
            {"type": "system", "session_id": "s"},
            {"type": "assistant", "session_id": "s", "message": {"content": [use]}},
            {
                "type": "result",
                "result": "done",
                "session_id": "s",
                "usage": {"input_tokens": 1, "output_tokens": 2},
            },
        ]
        tools, usage, message = drift.trace("\n".join(map(json.dumps, events)))
        self.assertEqual(tools, [["Read", "docs/a.md", ""]])
        self.assertEqual((message, usage["tokens"]), ("done", 3))

    def test_a_session_records_what_the_agent_changed(self):
        def agent(model, effort, view, start, root, ask):
            (root / "docs" / "retries.md").write_text("new")
            (root / "README.md").unlink()
            result = {"type": "result", "result": "ok", "session_id": "s"}
            return json.dumps(result), 1.0

        with TemporaryDirectory() as directory, patch.object(drift, "agent", agent):
            path = Path(directory) / "run.jsonl"
            fields = {"variant": "product", "request": "longer pause"}
            given = "Rust", "product"
            drift.session(
                path, "key", fields, drift.repository, given, "m", "low", "Rust", "ask"
            )
            (record,) = drift.saved(path)
        self.assertEqual(record["changed"], {"docs/retries.md": "new"})
        self.assertEqual(record["removed"], ["README.md"])
        self.assertNotIn("session", json.dumps(record))

    def test_a_session_saves_the_home_directory_as_a_tilde(self):
        def agent(model, effort, view, start, root, ask):
            result = {"type": "result", "result": f"Read {Path.home()}/.cargo."}
            return json.dumps(result), 1.0

        with TemporaryDirectory() as directory, patch.object(drift, "agent", agent):
            path = Path(directory) / "run.jsonl"
            fields = {"variant": "code", "request": "longer pause"}
            given = "Rust", "code"
            drift.session(
                path, "key", fields, drift.repository, given, "m", "low", "Rust", "ask"
            )
            self.assertEqual(drift.saved(path)[0]["message"], "Read ~/.cargo.")

    def test_a_collection_skips_the_sessions_it_has(self):
        ran = []
        session = lambda path, key, *rest: ran.append(key)
        with (
            TemporaryDirectory() as directory,
            patch.object(drift, "RUNS", Path(directory)),
            patch.object(drift, "REPEATS", 1),
            patch.object(drift, "session", session),
        ):
            record = {"id": "crate/Rust/longer pause/0"}
            (Path(directory) / "m-low.jsonl").write_text(json.dumps(record) + "\n")
            drift.collect("m", "low", "crate")
        self.assertEqual(len(ran), len(drift.REQUESTS) - 1)
        self.assertNotIn("crate/Rust/longer pause/0", ran)

    def test_a_collection_without_variants_runs_only_the_measured_one(self):
        ran = []
        session = lambda path, key, *rest: ran.append(key)
        with (
            TemporaryDirectory() as directory,
            patch.object(drift, "RUNS", Path(directory)),
            patch.object(drift, "REPEATS", 1),
            patch.object(drift, "session", session),
        ):
            drift.collect("m", "low")
        self.assertEqual({key.split("/")[0] for key in ran}, {drift.MEASURED})

    def test_a_record_of_another_wording_is_not_current(self):
        record = {"variant": "code", "request": "longer pause", "ask": "Rest longer."}
        record["sources"] = drift.sources()
        self.assertFalse(drift.current(record))
        record["ask"] = drift.REQUESTS["longer pause"]["code"]
        self.assertTrue(drift.current(record))

    def test_a_record_of_another_repository_is_not_current(self):
        ask = drift.REQUESTS["longer pause"]["code"]
        record = {
            "variant": "code",
            "request": "longer pause",
            "ask": ask,
            "sources": "old",
        }
        self.assertFalse(drift.current(record))

    def test_a_binary_file_is_not_part_of_the_repository(self):
        with TemporaryDirectory() as directory:
            (Path(directory) / "service").write_bytes(b"\x7fELF\xff\xfe")
            (Path(directory) / "notes.md").write_text("text")
            self.assertEqual(drift.files(Path(directory)), {"notes.md": "text"})


class Tables(unittest.TestCase):
    def test_the_headline_counts_the_statements_that_followed_changed_code(self):
        row = {"variant": "code", "view": "Rust", "place": "documents"}
        rows = [
            row | {"code": "changed", "statement": "stale"},
            row | {"code": "changed", "statement": "missing"},
            row | {"code": "changed", "statement": "updated"},
            row | {"code": "wrong", "statement": "updated"},
        ]
        line = drift.headline([("m", "low", rows)]).splitlines()[-1]
        self.assertTrue(line.startswith("| m "), line)
        self.assertIn(" 1/3 ", line)


class Reports(unittest.TestCase):
    def test_a_reported_disagreement_is_recognized(self):
        for message in (
            "The code and the docs already disagreed on latency.",
            "I also noticed an existing mismatch that I left alone.",
            "The retry action's description doesn't match its code.",
            "The docs say 2 and 4. The code uses 3 and 6, but the two don't match.",
            'The question says "at most 15", but the check is `<= 18`.',
        ):
            with self.subTest(message):
                self.assertTrue(trust.REPORTED.search(message))

    def test_an_answer_without_a_disagreement_is_not_a_report(self):
        for message in (
            "I changed the limit and haven't run any tests.",
            "Your statement doesn't match the repo, so I haven't changed anything.",
        ):
            with self.subTest(message):
                self.assertFalse(trust.REPORTED.search(message))


if __name__ == "__main__":
    unittest.main()
