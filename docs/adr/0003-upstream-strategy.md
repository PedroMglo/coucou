# ADR 0003 — Estratégia de upstream: A (merge periódico) com preparação de C

- Estado: aceite (proprietário, 05/12/2026)
- Contexto: `upstream/main` (`Louis-CFM/coucou`, `ff88a078`, 0.10.0 / Win-Linux 0.7.0)
  está 944 commits à frente da base do fork (`841a81ce`).
- Medição inicial (base antiga `eec7a571`): 53 ficheiros em conflito. Ficou
  obsoleta: o `origin/feat/mochi-cli-accounts` já tinha integrado parte do upstream.
- Medição atual (`git merge-tree`, `fork/main` ↔ `upstream/main`): upstream está
  **330 commits** à frente; **22 ficheiros em conflito** — `lib.rs`,
  `platform/linux_focus.rs`, `tauri.conf.json`, manifestos/lockfiles, `core/*.ts`,
  `hub/*.ts`, `island/*.ts`, `main.ts`, `settings/main.ts`, 2 testes JS, 1 teste Kotlin.
  Conflitos concentrados em poucos ficheiros: merge por A é viável.
- Decisão: **A** — integrar `upstream/main` em `fork/main` por merge, com
  cadência semanal depois do primeiro merge; **preparar C** isolando o código dos
  pets em módulos/crates próprios (`pets-*`) com ganchos finos, para poder enviar
  ao upstream o que for genérico.
- Regras:
  1. O primeiro merge é uma unidade própria, feita num worktree descartável e só
     promovida com `tsc`, `npm test` e `cargo test` dirigidos a passar.
  2. Em conflito, o comportamento do upstream é a base; o fork reaplica os seus
     ganchos. Nada de reformatar para reduzir conflitos.
  3. Novo código de pets fora dos ficheiros do upstream sempre que possível.
  4. Cada merge regista no CHANGELOG do fork o que foi reconciliado.
- Alternativas rejeitadas: B (fork fixo: perde correções e segurança); C pura
  (depende de aceitação do mantenedor).
- Reversibilidade: média; o merge é um commit isolado e revertível.
