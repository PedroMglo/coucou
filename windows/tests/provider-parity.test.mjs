import test from "node:test";
import assert from "node:assert/strict";
import { canonicalSourceHash, parityFromLog } from "../scripts/provider-parity.mjs";

test("parity cannot be inferred from source presence, skipped cases or a failed process", () => {
  for (const [log, code] of [["", 0], ["test result: ok. 0 passed; 0 failed;", 0],
    ["test result: ok. 1 passed; 0 failed;", 1], ["test result: FAILED. 1 passed; 1 failed;", 0]]) {
    assert.throws(() => parityFromLog(log, code));
  }
  const matrix = parityFromLog("test result: ok. 1 passed; 0 failed;", 0);
  assert.equal(matrix.length, 6);
  for (const row of matrix) for (const cell of Object.values(row.capabilities)) assert.equal(cell.state, "not_run");
});

test("CRLF checkouts and logs preserve canonical test evidence", () => {
  const lf = 'fn fixture() {\n    assert!(true);\n}\n';
  assert.equal(canonicalSourceHash(lf.replaceAll("\n", "\r\n")), canonicalSourceHash(lf));
  assert.notEqual(canonicalSourceHash(lf.replace("true", "false")), canonicalSourceHash(lf));
  const log = "test openai::tests::exact_request_streams_fragmented_unicode_usage_and_tail_without_newline ... ok\ntest openai::tests::eof_and_finish_reason_do_not_invent_done_or_token_counts ... ok\ntest result: ok. 2 passed; 0 failed;\n";
  assert.deepEqual(parityFromLog(log.replaceAll("\n", "\r\n"), 0), parityFromLog(log, 0));
});

test("a test proves only its declared transport scope and complete case set", () => {
  const log = [
    "test openai::tests::exact_request_streams_fragmented_unicode_usage_and_tail_without_newline ... ok",
    "test openai::tests::eof_and_finish_reason_do_not_invent_done_or_token_counts ... ok",
    "test openai::tests::cancellation_before_dispatch_never_connects ... ignored",
    "test result: ok. 2 passed; 0 failed;",
  ].join("\n");
  const matrix = parityFromLog(log, 0);
  const lm = matrix.find((row) => row.provider === "LM Studio");
  assert.equal(lm.capabilities.streaming.state, "passed_transport_fixture");
  for (const capability of ["sessionIdentity", "tools", "approvals", "cancellation", "usage", "providerFailure"]) {
    assert.equal(lm.capabilities[capability].state, "not_run");
  }
  for (const row of matrix) for (const cell of Object.values(row.capabilities)) assert.equal(cell.installedAcceptance, false);
  for (const row of matrix.filter((r) => r.provider !== "LM Studio")) {
    for (const cell of Object.values(row.capabilities)) assert.equal(cell.state, "not_run");
  }
});
