import { existsSync, readFileSync, readdirSync } from "node:fs";
import { dirname, join, relative, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";

// Inline Markdown file links only. Heading anchors, remote URLs and the
// contents/validity of historical private receipts are deliberately not proved.
export function checkPetsDocLinks(root) {
  const files = ["docs/README.md", "docs/ARCHITECTURE.md", "docs/PETS-AUTONOMY-PLAN.md", "docs/status/README.md"];
  for (const directory of ["docs/pets", "docs/adr"]) {
    files.push(...readdirSync(join(root, directory)).filter((name) => name.endsWith(".md")).sort().map((name) => `${directory}/${name}`));
  }
  const report = { files, checkedLinks: 0, historicalPrivateLinks: [], missing: [] };
  for (const file of files) {
    const source = readFileSync(join(root, file), "utf8").replace(/```[\s\S]*?```/g, "");
    for (const match of source.matchAll(/\]\(([^\s)]+)(?:\s+"[^"\n]*")?\)/g)) {
      const link = match[1].split("#")[0];
      if (!link || /^[a-zA-Z][\w+.-]*:/.test(link)) continue;
      const target = resolve(dirname(join(root, file)), decodeURIComponent(link));
      const location = relative(root, target).split(sep).join("/");
      if (location.startsWith(".build/")) {
        report.historicalPrivateLinks.push({ file, link });
        continue;
      }
      report.checkedLinks++;
      if (!existsSync(target)) report.missing.push({ file, link });
    }
  }
  return report;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const report = checkPetsDocLinks(fileURLToPath(new URL("../../", import.meta.url)));
  console.log(JSON.stringify({ ...report, historicalPrivateLinks: report.historicalPrivateLinks.length }, null, 2));
  if (report.missing.length) process.exitCode = 1;
}
