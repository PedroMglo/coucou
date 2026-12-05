# ADR 0002 — Ramo único do fork: `fork/main`

- Estado: aceite (proprietário, 05/12/2026)
- Decisão: `fork/main` é o único ramo de integração. Nasce de
  `feat/mochi-cli-accounts` (versão .107) depois de commitado o trabalho pendente
  (#62). O que só existe em `fix/linux-desktop-voice` (abrigo, voz, diálogo) é
  integrado nele (#63). `feat/living-companions` e os worktrees em `.build/` ficam
  históricos; remoção só com lista exata autorizada.
- Regra: um worktree por tarefa a partir de `fork/main`; PRs pequenos; nunca dois
  ramos de longa duração a divergir.
- Reversibilidade: alta (os ramos antigos não são apagados).
