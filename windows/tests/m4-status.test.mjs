import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { renderM4 } from "../scripts/render-m4-status.mjs";
import { canonicalSourceHash } from "../scripts/provider-parity.mjs";

const root = new URL("../../", import.meta.url);
const read = (path) => readFileSync(new URL(path, root), "utf8");
const m4 = JSON.parse(read("docs/status/m4.json"));

test("M4 snapshot keeps every issue open for review and makes blockers explicit", () => {
  assert.equal(m4.schema, 1);
  assert.equal(m4.closurePolicy, "keep_open_for_owner_review");
  assert.equal(m4.issues.length, m4.snapshotOpenIssues);
  assert.equal(new Set(m4.issues.map((r) => r.issue)).size, m4.issues.length);
  for (const row of m4.issues) {
    assert.ok(m4.states.includes(row.state));
    assert.ok(row.decision && row.nextStep);
    assert.ok(!row.dependsOn.includes(row.issue));
    for (const dependency of row.dependsOn) assert.ok(m4.issues.some((r) => r.issue === dependency) || dependency === 110);
  }
  assert.equal(read("docs/status/M4.md").replaceAll("\r\n", "\n"), renderM4(m4));
});

test("transport fixtures and backend decisions cannot promote requirements to installed acceptance", () => {
  const requirements = JSON.parse(read("docs/status/requirements.json")).requisitos;
  assert.equal(requirements.length, 49);
  for (const row of requirements.filter((r) => r.evidencias_m4)) {
    assert.ok(!["aceite", "instalado"].includes(row.estado));
    assert.ok(row.evidencias_m4.every((e) => e.tipo === "sintetica"));
  }
  assert.equal(requirements.find((r) => r.id === "DATA-02").estado, "decidido_sem_necessidade");
});

test("generated parity evidence belongs to the tested source and never claims live acceptance", () => {
  const matrix = JSON.parse(read("docs/status/adapters.json"));
  assert.equal(matrix.testSourceNormalization, "LF");
  assert.equal(matrix.testSourceSha256, canonicalSourceHash(read(matrix.testSource)));
  assert.equal(matrix.adapters.length, 6);
  for (const row of matrix.adapters) for (const cell of Object.values(row.capabilities)) {
    assert.equal(cell.installedAcceptance, false);
    assert.ok(["not_run", "passed_transport_fixture"].includes(cell.state));
    if (cell.state === "passed_transport_fixture") assert.ok(cell.tests.length > 0);
  }
});
