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
- Merge de teste (worktree descartável, já removido; `git merge --no-commit
  upstream/main` sobre `fork/main`): **43 hunks em 22 ficheiros**, classificados:

  | Classe | Ficheiros (hunks) | Ação |
  |---|---|---|
  | Reconciliar à mão (código) | `platform/linux_focus.rs` (8), `island/island.ts` (7), `lib.rs` (4), `settings/main.ts` (2), `hub/hero.ts` (2), `hub/shell.ts` (2), `core/state.ts`, `core/bridge.ts`, `island/shortcuts.ts`, `main.ts`, `hub/pages.ts` (1 cada) | upstream como base, reaplicar ganchos do fork |
  | Regenerar | `Cargo.lock` (2), `package-lock.json` (2) | resolver manifestos e voltar a gerar o lock |
  | Unir chaves | `i18n/extra.json`, `whats-new/whats-new.json`, `.gitignore` | união; versão e notas do fork mantidas |
  | Manter fork | campos de versão em `package.json`, `Cargo.toml`, `tauri.conf.json` | `0.5.1-mochi.N`; aceitar só dependências do upstream |
  | Testes | `hub.test.mjs` (2), `pills.test.mjs`, `PillsTest.kt` | alinhar às duas partes e correr |

  Estimativa: ~1 dia de trabalho focado (maior risco: `linux_focus.rs` e
  `island.ts`, onde o fork tem +150 e +476 linhas), mais uma ronda `tsc`,
  `npm test` e `cargo test --lib` (~6 min) para validar.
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
