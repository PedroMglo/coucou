import { readFileSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

export function renderRequirements(data) {
  const cell = (value) => String(value).replaceAll("|", "\\|").replaceAll("\n", " ");
  return [
    "# Estado dos requisitos",
    "",
    "Gerado de [requirements.json](requirements.json); não editar a tabela à mão.",
    "Regenerar com `node windows/scripts/render-requirements-status.mjs` na raiz.",
    "",
    "Os estados são dados de acompanhamento. Testes sintéticos, decisões de arquitetura e contagens de testes não constituem aceitação instalada.",
    "O fecho de uma issue exige prova do seu âmbito e não promove o estado do requisito a instalado ou aceite. As entregas e lacunas da [M4](M4.md) são acompanhadas separadamente.",
    "",
    "O inventário original e os critérios preservados estão na [auditoria histórica](../PETS-REQUIREMENTS-AUDIT-2026-10-25.json). O desenho atual está na [arquitetura](../ARCHITECTURE.md) e nos [contratos](../pets/README.md).",
    "",
    "| ID | Grupo | Issue | Estado | Próximo critério |",
    "|---|---|---|---|---|",
    ...data.requisitos.map((row) => `| ${cell(row.id)} | ${cell(row.grupo)} | [#${row.issue}](https://github.com/PedroMglo/coucou/issues/${row.issue}) | ${cell(row.estado)} | ${cell(row.proximo_criterio)} |`),
    "",
  ].join("\n");
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const data = JSON.parse(readFileSync(new URL("../../docs/status/requirements.json", import.meta.url), "utf8"));
  writeFileSync(new URL("../../docs/status/README.md", import.meta.url), renderRequirements(data));
}
