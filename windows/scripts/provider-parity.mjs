// Capability evidence is generated from executed tests, never from a catalog.
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const capabilities = ["sessionIdentity", "tools", "approvals", "streaming", "cancellation", "usage", "providerFailure"];
const evidence = {
  streaming: ["exact_request_streams_fragmented_unicode_usage_and_tail_without_newline", "eof_and_finish_reason_do_not_invent_done_or_token_counts"],
  cancellation: ["cancellation_before_dispatch_never_connects", "cancellation_interrupts_a_stalled_header_or_body_and_future_drop_closes_transport", "dropping_a_pending_provider_future_closes_connection_without_retry"],
  usage: ["exact_request_streams_fragmented_unicode_usage_and_tail_without_newline", "accounting_frame_precedes_error_and_no_text_is_accepted_after_done"],
  providerFailure: ["http_error_preserves_status_and_bounded_body_without_redirect_fallback", "both_terminated_and_unterminated_oversized_lines_are_bounded"],
};

export function parityFromLog(log, exitCode) {
  log = log.replaceAll("\r\n", "\n");
  if (exitCode !== 0 || !/test result: ok\. [1-9]\d* passed; 0 failed;/.test(log) || /test result: FAILED|\.\.\. FAILED/.test(log)) {
    throw new Error("a successful test log with executed cases is required");
  }
  const passed = new Set([...log.matchAll(/^test openai::tests::(\w+) \.\.\. ok$/gm)].map((m) => m[1]));
  return ["Codex", "Gravity", "Copilot", "Ollama", "LM Studio", "API"].map((provider) => ({
    provider,
    capabilities: Object.fromEntries(capabilities.map((capability) => {
      const tests = provider === "LM Studio" ? evidence[capability] ?? [] : [];
      const observed = tests.length > 0 && tests.every((name) => passed.has(name));
      return [capability, { state: observed ? "passed_transport_fixture" : "not_run",
        tests: observed ? tests.map((name) => `pets_adapters::openai::tests::${name}`) : [],
        installedAcceptance: false }];
    })),
  }));
}

export function canonicalSourceHash(text) {
  return createHash("sha256").update(text.replaceAll("\r\n", "\n")).digest("hex");
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const [logfile, exitCode] = process.argv.slice(2);
  if (!logfile || exitCode === undefined) throw new Error("usage: node provider-parity.mjs TEST_LOG EXIT_CODE");
  const root = new URL("../../", import.meta.url);
  const log = readFileSync(logfile, "utf8");
  const source = "windows/crates/pets-adapters/src/openai/tests.rs";
  console.log(JSON.stringify({ schema: 1,
    sourceRevision: execFileSync("git", ["rev-parse", "HEAD"], { cwd: root, encoding: "utf8" }).trim(),
    testSource: source,
    testSourceNormalization: "LF",
    testSourceSha256: canonicalSourceHash(readFileSync(new URL(source, root), "utf8")),
    logSha256: createHash("sha256").update(log).digest("hex"),
    scope: "synthetic HTTP fixtures for the extracted LM Studio/OpenAI-compatible transport; no live provider, host integration or installed acceptance",
    adapters: parityFromLog(log, Number(exitCode)) }, null, 2));
}
