// Reproducible lexical boundary measurement, not a transitive/SCC analysis.
import { readFileSync, readdirSync } from "node:fs";
import { resolve, relative } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../../", import.meta.url));
function rustFiles(directory) {
  return readdirSync(directory, { withFileTypes: true }).flatMap((entry) => {
    const path = resolve(directory, entry.name);
    return entry.isDirectory() ? rustFiles(path) : path.endsWith(".rs") ? [path] : [];
  });
}
function measure(paths) {
  const modules = new Set();
  let lines = 0;
  for (const path of paths) {
    const source = readFileSync(path, "utf8");
    lines += source.trimEnd().split("\n").length;
    for (const match of source.matchAll(/\bcrate::([a-zA-Z_][a-zA-Z_0-9]*)/g)) modules.add(match[1]);
  }
  return { files: paths.length, lines, directCrateModules: [...modules].sort() };
}
const candidates = ["local_chat.rs", "openai_compat.rs"].map((name) => {
  const path = resolve(root, "windows/src-tauri/src", name);
  return { path: relative(root, path), ...measure([path]) };
});
const extracted = ["pets-core", "pets-adapters"].map((name) => {
  const path = resolve(root, "windows/crates", name);
  return { path: relative(root, path), ...measure(rustFiles(resolve(path, "src"))) };
});
console.log(JSON.stringify({ schema: 1, method: "lexical-direct-crate-references-including-tests", candidates, extracted }, null, 2));
