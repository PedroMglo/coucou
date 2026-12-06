import io
import json
import unittest
from unittest.mock import patch

from live_probe import Wire, acp_turn, main, probe_acp, probe_ollama, successful


class Child:
    def __init__(self):
        self.stdin = io.BytesIO()


class ProbeTests(unittest.TestCase):
    def test_rpc_preserves_notifications_before_response(self):
        wire = Wire(Child())
        event = {"method": "turn/completed", "params": {"threadId": "owned"}}
        wire.frames.extend([event, {"id": 1, "result": {"turn": {"id": "turn"}}}])
        self.assertEqual(wire.rpc("turn/start", {}), {"turn": {"id": "turn"}})
        self.assertEqual(wire.read(0), event)

    def test_permission_is_withdrawn_and_cancel_requires_terminal_confirmation(self):
        child = Child()
        wire = Wire(child)
        wire.frames.extend([
            {"id": "permission-1", "method": "session/request_permission", "params": {
                "sessionId": "owned", "options": [{"kind": "allow_always"}]}},
            {"id": 1, "result": {"stopReason": "cancelled"}},
        ])
        result = acp_turn(wire, "owned", cancel=True)
        sent = [json.loads(line) for line in child.stdin.getvalue().splitlines()]
        self.assertTrue(result["cancelConfirmed"])
        self.assertEqual(sent[1]["result"], {"outcome": {"outcome": "cancelled"}})
        self.assertEqual(sent[2]["method"], "session/cancel")
        self.assertNotIn("allow_always", child.stdin.getvalue().decode())

    def test_permission_from_other_session_is_not_answered(self):
        child = Child()
        wire = Wire(child)
        wire.frames.append({"id": "permission", "method": "session/request_permission",
                            "params": {"sessionId": "other"}})
        with self.assertRaisesRegex(ValueError, "session mismatch"):
            acp_turn(wire, "owned", cancel=True)
        self.assertEqual(len(child.stdin.getvalue().splitlines()), 1)

    def test_completed_prompt_is_not_proof_of_cancellation(self):
        wire = Wire(Child())
        wire.frames.append({"id": 1, "result": {"stopReason": "end_turn"}})
        self.assertFalse(acp_turn(wire, "owned", cancel=True)["cancelConfirmed"])
        row = {"agent": "copilot", "completion": {
            "markerObserved": True, "terminalReason": "end_turn"},
            "cancellation": {"cancelSent": True, "cancelConfirmed": False}}
        self.assertFalse(successful(row, True))
        row["cancellation"]["cancelConfirmed"] = True
        self.assertTrue(successful(row, True))
        row["completion"]["terminalReason"] = "rpc_error"
        self.assertFalse(successful(row, True))

    def test_acp_cancellation_does_not_inherit_denied_tool_history(self):
        catalog = {"availableModels": [{"modelId": "fixture"}], "currentModelId": "fixture"}
        with patch("live_probe.agent") as start, patch("live_probe.acp_turn") as turn:
            wire = start.return_value.__enter__.return_value = (unittest.mock.Mock(), "/fixture")
            wire[0].rpc.side_effect = [
                {"protocolVersion": 1},
                {"sessionId": "completion", "models": catalog},
                {"sessionId": "cancellation", "models": catalog},
            ]
            probe_acp("copilot", "fixture", True)
            self.assertEqual(turn.call_args_list, [
                unittest.mock.call(wire[0], "completion"),
                unittest.mock.call(wire[0], "cancellation", cancel=True),
            ])

    def test_missing_ollama_model_and_missing_terminal_frame_never_pass(self):
        self.assertFalse(successful({"agent": "ollama", "blocked": "empty_server_catalog"}, False))
        row = {"agent": "ollama", "completion": {"markerObserved": True, "done": False}}
        self.assertFalse(successful(row, True))

    def test_ollama_uses_explicit_loopback_catalog_and_terminal_stream(self):
        catalog = io.BytesIO(b'{"models":[{"name":"fixture"}]}')
        stream = io.BytesIO(b'{"message":{"content":"COUCOU_"}}\n'
                            b'{"message":{"content":"PROBE_OK"},"done":true}\n')
        with patch("live_probe.urllib.request.urlopen", side_effect=[catalog, stream]) as http:
            row = probe_ollama("fixture", True, port=11435)
        self.assertTrue(successful(row, True))
        requests = [call.args[0] for call in http.call_args_list]
        self.assertEqual([r.full_url for r in requests], [
            "http://127.0.0.1:11435/api/tags", "http://127.0.0.1:11435/api/chat"])
        self.assertEqual(json.loads(requests[1].data)["model"], "fixture")

    def test_empty_ollama_catalog_does_not_trigger_pull_or_claim_missing_files(self):
        with patch("live_probe.urllib.request.urlopen", return_value=io.BytesIO(b'{"models":[]}')) as http:
            row = probe_ollama("fixture", True)
        self.assertEqual(row["blocked"], "empty_server_catalog")
        http.assert_called_once()

    def test_live_requires_explicit_non_auto_model_before_spawning(self):
        with patch("live_probe.agent") as spawn, patch("sys.stderr", new_callable=io.StringIO):
            for args in (["copilot", "--live"], ["copilot", "--live", "--model", "auto"]):
                with self.assertRaises(SystemExit):
                    main(args)
            spawn.assert_not_called()


if __name__ == "__main__":
    unittest.main()
