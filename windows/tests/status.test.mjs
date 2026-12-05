// Invariants of docs/status/requirements.json (the single source of status data).
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const file = fileURLToPath(new URL("../../docs/status/requirements.json", import.meta.url));
const data = JSON.parse(readFileSync(file, "utf8"));
const ID = /^[A-Z]{3,5}-\d{2}$/;

test("status file declares its schema and states", () => {
  assert.equal(data.schema, 1);
  assert.ok(data.estados.length >= 5);
});

test("every requirement has a unique stable ID and a known state", () => {
  const seen = new Set();
  for (const r of data.requisitos) {
    assert.match(r.id, ID);
    assert.ok(!seen.has(r.id), `duplicate ${r.id}`);
    seen.add(r.id);
    assert.ok(data.estados.includes(r.estado), `${r.id}: unknown state ${r.estado}`);
    assert.ok(r.titulo && r.grupo in data.epicos, `${r.id}: missing title or group`);
  }
  assert.equal(seen.size, 49);
});

test("a requirement is accepted only with a proof link", () => {
  for (const r of data.requisitos) {
    if (r.estado === "aceite" || r.estado === "instalado") {
      assert.ok(r.prova, `${r.id}: ${r.estado} needs "prova"`);
    }
  }
});

test("every requirement points to an issue", () => {
  for (const r of data.requisitos) assert.ok(Number.isInteger(r.issue), `${r.id}: no issue`);
});
