# ADR 0001 — Auditoria de 05/12/2026 e plano de consolidação

- Estado: proposto
- Data: 2026-12-05
- Contexto: `docs/PROJECT-AUDIT-2026-12-05.md`.
- Decisão proposta: seguir `docs/REFACTOR-PLAN.md` (base única → estado como
  dados → crates → reutilização), antes de acrescentar mecanismos novos.
- Alternativas: continuar F1–F7 sobre a estrutura atual (rejeitada: custo de
  merge e de documentação cresce); reescrita limpa (rejeitada: perde 28 k linhas
  de kernel testado).
- Reversibilidade: alta; as fases 0–2 não alteram comportamento.
- Pendente do proprietário: levantar suspensão de commits (Fase 0) e escolher a
  estratégia de upstream (Fase 1).
