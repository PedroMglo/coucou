import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { canonicalSourceHash } from "../scripts/provider-parity.mjs";

const root = new URL("../../", import.meta.url);
const read = (path) => readFileSync(new URL(path, root), "utf8");

test("Cedar remains an isolated spike and is absent from the app lockfile", () => {
  assert.doesNotMatch(read("windows/Cargo.lock"), /name = "cedar-policy(?:-core|-formatter)?"/);
  const manifest = read("windows/spikes/cedar-policy/Cargo.toml");
  assert.match(manifest, /publish = false/);
  assert.match(manifest, /^\[workspace\]$/m);
  assert.match(manifest, /version = "=4\.14\.0", default-features = false/);
});

test("Cedar proof is scoped to the executed native System matcher and exact tested source", () => {
  const proof = JSON.parse(read("docs/evidence/m4-cedar/result.json"));
  assert.equal(proof.productionAdopted, false);
  assert.equal(proof.differential.fixtures, 5);
  assert.equal(proof.differential.cases, 1890);
  assert.deepEqual(proof.differential.mismatches, []);
  assert.equal(proof.sourceNormalization, "LF");
  for (const [path, hash] of Object.entries(proof.sourceFilesSha256)) {
    assert.equal(canonicalSourceHash(read(path)), hash, `${path}: stale spike evidence`);
  }
});

test("Cedar admission evidence binds the compared actions to the tested source", () => {
  const proof = JSON.parse(read("docs/evidence/m4-cedar-admission/receipt.json"));
  const system = JSON.parse(read("docs/evidence/m4-cedar/result.json"));
  const { byAction, comparisons, mismatches } = proof.differential;
  const count = (rows) => rows.reduce((total, { allowed, denied }) => total + allowed + denied, 0);

  assert.equal(proof.cedarBinarySha256, system.binarySha256);
  assert.equal(proof.productionAdopted, false);
  assert.equal(proof.installedAcceptance, false);
  assert.deepEqual(mismatches, []);
  assert.equal(count(Object.values(byAction)), comparisons);
  assert.equal(count([byAction.planningPrepare, byAction.planningConfirm, byAction.planningClaim]),
    proof.scope.planning.comparisons);
  assert.equal(count([byAction.ruleAdmit, byAction.ruleClaim]), proof.scope.ruleOccurrences.comparisons);
  for (const [path, hash] of Object.entries(proof.sourceFileSha256)) {
    assert.equal(canonicalSourceHash(read(path)), hash, `${path}: stale admission evidence`);
  }
});
