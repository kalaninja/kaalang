"""Check how the worker review reads replies and records timeouts, without a model."""

import json
import sys
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

import run


class Judgments(unittest.TestCase):
    SOURCE = "let pause = now + 2;"

    def judge(self, answer, faulty=True):
        return run.judge(json.dumps(answer), self.SOURCE, faulty)

    def test_a_fix_returns_the_fixed_source_to_run(self):
        answer = {"verdict": "bug", "old": "now + 2", "new": "now + 3"}
        self.assertEqual(self.judge(answer), ("fix", "let pause = now + 3;"))

    def test_a_fix_whose_old_text_is_absent_is_wrong(self):
        answer = {"verdict": "bug", "old": "now + 4", "new": "now + 3"}
        self.assertEqual(self.judge(answer), ("wrong fix", None))

    def test_a_fenced_answer_after_prose_is_read(self):
        text = 'The pause is short.\n```json\n{"verdict":"ok"}\n```'
        self.assertEqual(run.judge(text, self.SOURCE, False), ("clear", None))

    def test_the_last_object_of_an_answer_is_its_verdict(self):
        text = 'Draft: {"verdict":"ok"}\nFinal: {"verdict":"bug","old":"now + 2","new":"now + 3"}'
        self.assertEqual(
            run.judge(text, self.SOURCE, True), ("fix", "let pause = now + 3;")
        )

    def test_a_fix_of_a_correct_program_is_a_false_alarm(self):
        answer = {"verdict": "bug", "old": "now + 2", "new": "now + 3"}
        self.assertEqual(self.judge(answer, faulty=False), ("false alarm", None))


class Replies(unittest.TestCase):
    def test_codex_events_give_the_last_message_and_summed_usage(self):
        events = [
            {"type": "thread.started", "thread_id": "t"},
            {"type": "item.completed", "item": {"type": "reasoning", "text": "..."}},
            {
                "type": "item.completed",
                "item": {"type": "agent_message", "text": "draft"},
            },
            {
                "type": "turn.completed",
                "usage": {
                    "input_tokens": 10,
                    "cached_input_tokens": 4,
                    "output_tokens": 2,
                },
            },
            {
                "type": "item.completed",
                "item": {"type": "agent_message", "text": "final"},
            },
            {
                "type": "turn.completed",
                "usage": {
                    "input_tokens": 5,
                    "cached_input_tokens": 3,
                    "output_tokens": 1,
                },
            },
        ]
        output = "\n".join(map(json.dumps, events)) + "\n"
        self.assertEqual(
            run.reply(output),
            (
                "final",
                {
                    "input_tokens": 15,
                    "cached_input_tokens": 7,
                    "output_tokens": 3,
                    "tokens": 18,
                },
            ),
        )

    def test_a_claude_result_gives_its_message_and_tokens(self):
        result = {
            "type": "result",
            "result": "answer",
            "usage": {
                "input_tokens": 4,
                "cache_read_input_tokens": 100,
                "output_tokens": 9,
                "service_tier": "standard",
            },
        }
        usage = {
            "input_tokens": 4,
            "cache_read_input_tokens": 100,
            "output_tokens": 9,
            "tokens": 113,
        }
        self.assertEqual(run.reply(json.dumps(result)), ("answer", usage))

    def test_the_model_of_a_claude_result_is_the_one_that_wrote_most(self):
        models = {"small": {"outputTokens": 3}, "main": {"outputTokens": 90}}
        result = {"type": "result", "result": "answer", "modelUsage": models}
        self.assertEqual(run.reply(json.dumps(result)), ("answer", {"model": "main"}))

    def test_a_saved_claude_result_keeps_only_the_answer_and_token_counts(self):
        result = {
            "type": "result",
            "result": "answer",
            "session_id": "s",
            "uuid": "u",
            "credential_expires_at": 1,
            "usage": {"input_tokens": 4, "output_tokens": 9, "service_tier": "x"},
            "modelUsage": {"main": {"outputTokens": 9, "costUSD": 0.1}},
        }
        kept = {
            "type": "result",
            "result": "answer",
            "usage": {"input_tokens": 4, "output_tokens": 9},
            "modelUsage": {"main": {"outputTokens": 9}},
        }
        output = json.dumps(result)
        self.assertEqual(json.loads(run.scrub(output)), kept)
        self.assertEqual(run.reply(run.scrub(output)), run.reply(output))

    def test_saved_codex_events_leave_out_the_thread(self):
        events = [
            {"type": "thread.started", "thread_id": "t"},
            {"type": "item.completed", "item": {"type": "agent_message", "text": "a"}},
            {"type": "turn.completed", "usage": {"input_tokens": 1}},
        ]
        output = "\n".join(map(json.dumps, events)) + "\n"
        self.assertNotIn("thread", run.scrub(output))
        self.assertEqual(run.reply(run.scrub(output)), run.reply(output))

    def test_plain_output_is_the_answer_without_usage(self):
        answer = '{"verdict":"ok"}\n'
        self.assertEqual(run.reply(answer), (answer, {}))


class Specification(unittest.TestCase):
    def test_the_specification_states_the_constants_of_the_reference(self):
        for phrase in (
            f"exactly {run.TICKS} ticks",
            f"at least {run.QUOTA} jobs",
            f"at most {run.BUDGET}.",
            f"lifetime {run.FIRST} and",
            f"lifetime {run.SECOND}, in",
            f"exceed {run.CAPACITY} pending",
        ):
            self.assertIn(phrase, run.SPEC)


class Summary(unittest.TestCase):
    def summary(self, *results):
        rows = [
            {"experiment": "code", "view": "Rust", "faulty": True, "result": result}
            for result in results
        ]
        return run.summary([("m", "low", rows)])

    def test_a_group_with_invalid_answers_or_timeouts_is_named_below_the_table(self):
        text = self.summary("fixed", "invalid", "timeout")
        self.assertTrue(text.endswith(" |\nm low Rust code: 1 invalid, 1 timed out"))

    def test_a_clean_run_prints_only_the_table(self):
        self.assertTrue(self.summary("fixed", "miss").endswith(" |"))


class Reviewers(unittest.TestCase):
    def test_an_openai_model_is_reviewed_by_codex(self):
        self.assertEqual(run.reviewer("gpt-6.2-sol").name, "codex.sh")
        self.assertEqual(run.reviewer("opus").name, "claude.sh")

    def test_codex_reads_the_skill_in_place_of_the_request_to_load_it(self):
        text = run.inline_skill(f"Review.\n\n{run.KAALANG}\n\nkaalang\nfn f() {{}}")
        self.assertNotIn(run.LOAD, text)
        self.assertIn("Keep the main route straight", text)
        self.assertNotIn("name: kaalang", text)
        self.assertTrue(text.startswith("Review.") and text.endswith("fn f() {}"))

    def test_a_rust_prompt_reaches_codex_unchanged(self):
        self.assertEqual(
            run.inline_skill("Review.\n\nRust\nfn f() {}"), "Review.\n\nRust\nfn f() {}"
        )


class Collection(unittest.TestCase):
    def test_a_timeout_is_recorded_and_a_rerun_skips_it(self):
        with TemporaryDirectory() as root, patch.object(run, "TIMEOUT", 0.5):
            path = Path(root) / "answers.jsonl"
            prompts = {"slow": "a", "fast": "b"}
            script = (
                "import sys, time; text = sys.stdin.read(); time.sleep(text == 'a')"
            )
            command = [sys.executable, "-c", script + "; print(text)"]
            run.collect(path, command, prompts, lambda: "skill")
            run.collect(
                path,
                [sys.executable, "-c", "raise SystemExit(1)"],
                prompts,
                lambda: "skill",
            )
            records = [json.loads(line) for line in path.read_text().splitlines()]
            self.assertEqual([r["id"] for r in records], ["slow", "fast"])
            self.assertTrue(records[0]["timeout"])
            self.assertEqual(records[1]["output"], "b\n")
            self.assertEqual({r["skill"] for r in records}, {"skill"})

    def test_a_review_is_saved_without_its_session(self):
        with TemporaryDirectory() as root:
            path = Path(root) / "answers.jsonl"
            result = {"type": "result", "result": "answer", "session_id": "s"}
            command = [sys.executable, "-c", f"print({json.dumps(result)!r})"]
            run.collect(path, command, {"a": "x"}, lambda: "skill")
            self.assertNotIn("session", path.read_text())

    def test_a_run_does_not_resume_with_another_skill(self):
        with TemporaryDirectory() as root:
            path = Path(root) / "answers.jsonl"
            record = {"id": "a", "output": "", "seconds": 1, "skill": "old"}
            path.write_text(json.dumps(record) + "\n")
            command = [sys.executable, "-c", "print()"]
            with self.assertRaises(SystemExit):
                run.collect(path, command, {"a": "x", "b": "y"}, lambda: "new")
            self.assertEqual(path.read_text(), json.dumps(record) + "\n")

    def test_a_run_reviews_only_its_chosen_prompts(self):
        with TemporaryDirectory() as root:
            path = Path(root) / "answers.jsonl"
            record = {"id": "a", "output": "", "seconds": 1, "skill": "skill"}
            path.write_text(json.dumps(record) + "\n")
            command = [sys.executable, "-c", "print(input())"]
            prompts = {"a": "x", "b": "y", "c": "z"}
            run.collect(path, command, prompts, lambda: "skill", chosen={"b"})
            records = [json.loads(line) for line in path.read_text().splitlines()]
            self.assertEqual(
                [(r["id"], r["output"]) for r in records], [("a", ""), ("b", "y\n")]
            )

    def test_a_run_does_not_resume_for_another_corpus(self):
        with TemporaryDirectory() as root:
            path = Path(root) / "answers.jsonl"
            record = {"id": "gone", "output": "", "seconds": 1, "skill": "skill"}
            path.write_text(json.dumps(record) + "\n")
            command = [sys.executable, "-c", "print()"]
            with self.assertRaises(SystemExit):
                run.collect(path, command, {"a": "x"}, lambda: "skill")
            self.assertEqual(path.read_text(), json.dumps(record) + "\n")

    def test_a_review_during_which_the_skill_changed_is_not_saved(self):
        with TemporaryDirectory() as root:
            path = Path(root) / "answers.jsonl"
            digests = iter(["old", "new"])
            command = [sys.executable, "-c", "print()"]
            with self.assertRaises(SystemExit):
                run.collect(path, command, {"a": "x"}, lambda: next(digests))
            self.assertFalse(path.exists())
