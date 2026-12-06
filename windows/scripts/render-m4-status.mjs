import { readFileSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

export function renderM4(data) {
  const escape = (text) => text.replaceAll("|", "\\|").replaceAll("\n", " ");
  const labels = { pending: "Pendente", in_progress: "Em curso", blocked_native: "Bloqueada: ambiente nativo", ready_for_review: "Concluída para revisão", closed: "Fechada: âmbito verificado" };
  return ["# M4 — acompanhamento", "", "Gerado de `m4.json`; não editar esta tabela à mão.", "",
    "O proprietário autorizou fechar issues cujo âmbito esteja cumprido e verificado. O fecho documental ou decisório não constitui aceitação instalada; a milestone permanece aberta até cumprir os critérios restantes.", "",
    "| Issue | Estado | Próximo critério |", "|---|---|---|",
    ...data.issues.map((row) => `| [#${row.issue}](https://github.com/PedroMglo/coucou/issues/${row.issue}) ${escape(row.title)} | ${labels[row.state]} | ${escape(row.nextStep)} |`), ""].join("\n");
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const data = JSON.parse(readFileSync(new URL("../../docs/status/m4.json", import.meta.url), "utf8"));
  writeFileSync(new URL("../../docs/status/M4.md", import.meta.url), renderM4(data));
}
