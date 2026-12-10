import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const source = readFileSync(new URL("../../NotchBuddy/Sources/App/HookServer.swift", import.meta.url), "utf8");

function relay(name) {
  const marker = `private let nbHookPython${name} = """`;
  const start = source.indexOf(marker);
  assert.notEqual(start, -1, `${name} relay exists`);
  const contentStart = start + marker.length;
  const end = source.indexOf('\n"""', contentStart);
  assert.notEqual(end, -1, `${name} relay terminates`);
  return source.slice(contentStart, end);
}

for (const name of ["GitHub", "AppStore"]) {
  test(`macOS ${name} Copilot relay uses the permissionRequest behavior contract`, () => {
    const script = relay(name);
    assert.match(script, /if agent == 'copilot':\s+out = \{'behavior': 'allow'\}/);
    assert.match(script, /if agent == 'copilot':\s+out = \{'behavior': 'deny', 'message': 'Denied from Coucou'\}/);
    assert.match(script, /if agent == 'copilot':\s+sys\.stdout\.write\('\{\}\\\\n'\)/);
    assert.doesNotMatch(script, /if agent in \('copilot', 'muse'\):/);
  });
}

test("macOS shell fallback leaves an unanswered Copilot request without a permission decision", () => {
  assert.ok(source.includes(`printf '{}\\\\n'`));
});
