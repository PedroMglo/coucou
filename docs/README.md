# Documentação do fork — índice

Referência viva (curta, atualizada no sítio):
- [ARCHITECTURE.md](ARCHITECTURE.md) — desenho atual do sistema de pets.
- [PROJECT-AUDIT-2026-12-05.md](PROJECT-AUDIT-2026-12-05.md) — estado medido e problemas.
- [REFACTOR-PLAN.md](REFACTOR-PLAN.md) — plano de consolidação por fases.
- [PETS-AUTONOMY-PLAN.md](PETS-AUTONOMY-PLAN.md) — plano de autonomia F0–F8.
- [BUILD-VS-REUSE.md](BUILD-VS-REUSE.md) — frameworks open source a reutilizar.
- [BACKLOG.md](BACKLOG.md) — mapa de issues e ordem de arranque.
- [adr/](adr/) — decisões de arquitetura (um ficheiro por decisão).
- [pets/README.md](pets/README.md) — contratos normativos dos pets.
- [status/requirements.json](status/requirements.json) — estado dos 49 requisitos (dados).
- [status/README.md](status/README.md) — vista gerada dos mesmos 49 requisitos.
- [status/M4.md](status/M4.md) — acompanhamento da M4 gerado de [dados](status/m4.json).
- [status/adapters.json](status/adapters.json) — paridade observada, com âmbito e lacunas explícitos.
- `COMPANIONS.md`, `VOICE.md`, `LINUX-VOICE-ACCOUNTS.md`, `INTEGRATIONS.md`,
  `AGENTS.md` (integração de agentes de terceiros), `SPEC.md` — comportamento.

Histórico (não editar, não usar como referência): [archive/](archive/) — diário de
entregas, notas de 2026-11-17, validação, roadmap, estado de implementação e a
arquitetura anterior.

Regras: um facto, um sítio; estado em dados, não em prosa; nada de entradas
"ponto de situação" novas.

Verificar os 49 IDs contra o inventário original, a atribuição dos grupos, a vista
gerada e os ficheiros ligados pelos contratos com `cd windows && node --test
tests/status.test.mjs`. `node windows/scripts/check-pets-docs.mjs` (na raiz)
mostra o âmbito das ligações verificadas. Referências históricas a `.build/` são
contadas à parte: a menção de um recibo privado não demonstra a sua existência,
validade ou aceitação instalada. O verificador não consulta URLs externas nem
valida âncoras de secção.
