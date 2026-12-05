// Invariants of docs/status/requirements.json (the single source of status data).
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync, mkdirSync, mkdtempSync, writeFileSync, rmSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { renderRequirements } from "../scripts/render-requirements-status.mjs";
import { checkPetsDocLinks } from "../scripts/check-pets-docs.mjs";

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

test("all 49 original IDs, titles and delivery groups survive consolidation", () => {
  const audit = JSON.parse(readFileSync(new URL("../../docs/PETS-REQUIREMENTS-AUDIT-2026-10-25.json", import.meta.url), "utf8"));
  const groups = JSON.parse(readFileSync(new URL("../../docs/PETS-DELIVERY-GROUPS.json", import.meta.url), "utf8"));
  assert.deepEqual(data.requisitos.map((r) => r.id).sort(), audit.requisitos.map((r) => r.id).sort());
  const issueIds = new Set();
  for (const row of data.requisitos) {
    assert.equal(row.titulo, audit.requisitos.find((r) => r.id === row.id).trabalho, row.id);
    assert.deepEqual(groups.grupos.filter((g) => g.requisitos.includes(row.id)).map((g) => g.id), [row.grupo], row.id);
    assert.ok(!issueIds.has(row.issue), `${row.id}: requirement issue reused`);
    assert.ok(!Object.values(data.epicos).includes(row.issue), `${row.id}: epic is not a requirement issue`);
    issueIds.add(row.issue);
  }
});

test("requirements view is generated from the current status data", () => {
  const view = readFileSync(new URL("../../docs/status/README.md", import.meta.url), "utf8");
  assert.equal(view.replaceAll("\r\n", "\n"), renderRequirements(data));
});

test("current pet contracts and architecture have no missing repository file links", () => {
  const report = checkPetsDocLinks(fileURLToPath(new URL("../../", import.meta.url)));
  assert.deepEqual(report.missing, []);
  // Private receipt references are reported separately, never counted as checked
  // file links or accepted/installed evidence just because a path is mentioned.
  assert.ok(report.checkedLinks > 0);
  assert.ok(report.historicalPrivateLinks.every((r) => r.link.includes(".build/")));
});

test("link audit refuses broken paths and distinguishes historical receipts from misplaced links", () => {
  const root = mkdtempSync(join(tmpdir(), "coucou-doc-links-"));
  try {
    for (const dir of ["docs/pets", "docs/adr", "docs/status"]) mkdirSync(join(root, dir), { recursive: true });
    for (const file of ["docs/ARCHITECTURE.md", "docs/PETS-AUTONOMY-PLAN.md", "docs/status/README.md"]) writeFileSync(join(root, file), "");
    writeFileSync(join(root, "docs/README.md"), "[missing](missing.md) [historical](../.build/receipt.json) [misplaced](.build/receipt.json) [external](https://example.test/missing)\n```md\n[example](not-a-link.md)\n```\n");
    const report = checkPetsDocLinks(root);
    assert.deepEqual(report.missing.map((r) => r.link), ["missing.md", ".build/receipt.json"]);
    assert.deepEqual(report.historicalPrivateLinks.map((r) => r.link), ["../.build/receipt.json"]);
    assert.equal(report.checkedLinks, 2);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});
