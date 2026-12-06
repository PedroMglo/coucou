# Backlog e ordem de arranque (05/12/2026)

Issues criados em `PedroMglo/coucou`. Estado dos 49 requisitos:
`docs/status/requirements.json` (cada um aponta para o seu issue).

## Milestones

| Marco | Objetivo | Issues-chave |
|---|---|---|
| M1 | Base única, CI leve, merge de teste do upstream (fechado; incrementos G10 em #103 #104) | #62 #63 #64 #65 #66 #67 |
| M2 | Estado como dados, docs arquivados | #68 #69 #70 #71 |
| M3 | Crates testáveis sem Tauri | #72 #73 #74 #75 |
| M4 | Spikes, paridade e percurso de referência | #76–#82 · defeitos #83–#86 · épicos #4 (G1) #5 (G2) #7 (G4) |
| M5 | Fábrica, Guardian, uso prolongado | #87–#92 · #3 · épicos #6 #8 #9 #10 #11 #12 |
| M6 | Entrega e aceitação instalada (G10) | #51 #52 #55 #56 · épico #13 (G10) |

## Épicos por grupo

G1 #4 · G2 #5 · G3 #6 · G4 #7 · G5 #8 · G6 #9 · G7 #10 · G8 #11 · G9 #12 · G10 #13.
Cada épico lista os seus requisitos (`#14`–`#61`, `#3` = GUA-04).

## Por onde começar (ordem)

1. **#62** commitar o pendente de `coucou-codex` → **#63** ramo único → **#64** tag/receita.
2. **#65** merge de teste do upstream → **#66** ADR de estratégia.
3. **#67** CI leve (as pesadas estão desativadas).
4. **#68** validador do estado → **#69** arquivo do diário.
5. **#72** `pets-core` → **#73** traits de fronteira.
6. Spikes **#79** (barato) → **#78** → **#77** → **#76** → **#80**.
7. **#81/#82** só depois da base estável.

Regras: uma tarefa por PR; atualizar o JSON de estado no mesmo PR; registar trabalho,
decisões, provas e limites em cada issue afetada. Na M4, fechar uma issue apenas
depois de cumprir e verificar o seu âmbito, conforme autorização do proprietário.
Registar a entrega e a prova; uma decisão ou entrega documental não equivale a
aceitação instalada. Manter a milestone aberta enquanto restarem critérios por
cumprir; não reduzir nem transferir critérios apenas para a esvaziar.
Ver `AGENTS.md`.
