# ADR 0005 — Recorrência: manter `pet_calendar::schedule`, não adotar croner/chrono-tz (spike S4, #79)

Estado: aceite · Issue: #79 · Serve AUTO-01/AUTO-02

## Pergunta
Substituir o código próprio de recorrência por `croner` + `chrono-tz`?

## Evidência (código em `fork/main`)
- `pet_calendar/schedule.rs` resolve horários locais em fusos **IANA** com o seu
  resolver selado e classifica cada ocorrência: `Ordinary`, `Earlier`, `Later`,
  `SkippedGap`, `SkippedOverlap`, `DecisionGap`, `DecisionOverlap`.
- A política de sobreposição/lacuna é escolha do utilizador (`overlap: earlier|later|decision`,
  `gap: skip|decision`). Os testes cobrem `Europe/Lisbon` (mudança de hora de
  outubro e março) e `Pacific/Apia` (data inexistente, 2011-12-30), fuso
  desconhecido e revogação durante a resolução.
- Catch-up sem avalanche: `rules::backlog` e `schedule_selection` aplicam
  `missed: skip|coalesce|decision` com `graceSeconds`. `coalesce` seleciona só a
  última ocorrência devida (as restantes contam em `coalesced`); `skip` descarta
  fora da tolerância; `decision` pede ao utilizador.
- O modelo é um calendário **finito** (data inicial, N dias, hora local, dias da
  semana), com pré-visualização determinística e ocorrências materializadas
  uma a uma, que é o que a admissão e as concessões (`valid_until`) exigem.

## Decisão
Não adotar `croner`/`chrono-tz` agora:
1. as caixas dão expressões cron, mas não o contrato de decisão do utilizador em
   lacuna/sobreposição nem a pré-visualização selada: teríamos de embrulhar tudo;
2. a resolução atual já está testada nos casos de DST pedidos;
3. adicionar dois crates altera o `Cargo.lock` e a superfície de auditoria sem
   remover código.

## Reavaliar quando
Surgir o requisito de **expressões cron arbitrárias** (rotinas além de
"diária em dias da semana"). Nesse caso, usar `croner` apenas para *gerar
candidatos* e manter `schedule::resolve` como árbitro de DST/lacuna.

## Consequências
- AUTO-02 parte do modelo atual; não há migração de recorrência.
- Lacuna residual: não há teste de `backlog` isolado com uma avalanche grande
  (centenas de ocorrências em atraso); fica como teste a acrescentar em AUTO-02.
