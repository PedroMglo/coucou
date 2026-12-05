# Plano de refatoração e organização — rumo a pets autónomos

Complementa (não substitui) `PETS-AUTONOMY-PLAN.md` (F0–F7, na worktree
`coucou-codex`). Este plano ataca **como trabalhamos**: base, estado, estrutura de
código, docs e fábrica, para que F1–F7 deixem de custar tempo repetido. Diagnóstico
em `PROJECT-AUDIT-2026-12-05.md`; avaliação de reutilização em `BUILD-VS-REUSE.md`.

Princípios: uma única fonte de verdade por assunto; estado como **dados**, não
prosa; refatorar só atrás de testes; nada de reescritas em bloco; um merge por
unidade pequena.

## Fase 0 — Base única (esta semana) — *pré-requisito de tudo*

Exige decisão do proprietário (levantar a suspensão de commits do fork).

1. Com a sessão de origem, commitar as 80 alterações pendentes de
   `coucou-codex` em commits focados e assinados.
2. Eleger **um** ramo de integração do fork: `fork/main` (a partir de
   `feat/mochi-cli-accounts`). `fix/linux-desktop-voice` e `feat/living-companions`
   passam a ramos descartáveis; registar em `docs/adr/0002`.
3. Um checkout de trabalho por tarefa (`git worktree`), nunca dois ramos de longa
   duração a divergir. Apagar worktrees em `coucou-codex/.build/` após registo.
4. Preencher `source.commit` na receita do sysworkspace para a .107.
5. Etiquetar (`git tag`) cada versão instalada; a receita referencia a tag.

**Aceitação:** a .107 reconstrói-se a partir de uma tag publicada.

## Fase 1 — Alinhar com o upstream (decisão e 1.º merge)

O fork está 944 commits atrás. Três opções, a decidir em ADR:

| Opção | Custo | Risco |
|---|---|---|
| A. Merge periódico `upstream/main` → `fork/main` (semanal) | alto no 1.º, baixo depois | conflitos em `lib.rs`, `settings.rs` |
| B. Fork "hard": manter só o que for útil, backports pontuais | baixo | perder funcionalidades/segurança |
| C. Extrair os pets como **extensão** com pontos de integração mínimos e enviar upstream o que for genérico | médio | depende do mantenedor |

**Recomendação:** A com preparação de C. O passo 1 é um merge de teste numa
worktree para medir conflitos; o resultado decide. Reduzir a superfície de
conflito (Fase 3) antes do segundo merge.

Regra daí em diante: nenhuma funcionalidade nova em ficheiros do upstream sem
necessidade; código próprio em módulos próprios (`pets/`), com ganchos finos.

## Fase 2 — Estado como dados, docs como referência

1. `docs/status/requirements.yml` (ou `.json`): um registo por requisito (49 IDs):
   `id, grupo, estado (enum: nao_iniciado|em_curso|implementado|validado_privado|instalado|aceite), prova (link), ambito, atualizado`.
   Gerado/validado por script; CI falha se o esquema não valer.
2. Gerar `docs/status/README.md` a partir do YAML (tabela). **Proibido** escrever
   "ponto de situação" à mão noutros ficheiros.
3. Arquivar o diário: mover `PETS-INSTALLED-DELIVERY-*`, `PETS-PROJECT-*-2026-11-17`,
   `PETS-ARCHITECTURE-HISTORY`, entradas datadas de `PETS-VALIDATION/ROADMAP/
   IMPLEMENTATION-STATUS` para `docs/archive/`. Os docs vivos ficam curtos:
   - `ARCHITECTURE.md` (≤ 400 linhas: o desenho atual, sem histórico);
   - contratos normativos (`PET-*-CONTRACT.md`) mantidos;
   - evidências: um recibo por entrega em `docs/evidence/<versao>.md`.
4. Regra de ouro: **um facto, um sítio**. Duplicações viram links.
5. `docs/README.md` é o índice; ADRs em `docs/adr/`.

**Aceitação:** estado dos 49 requisitos num único ficheiro validado; docs vivos
< 10 000 linhas no total; nada novo em `archive/`.

## Fase 3 — Estrutura do código (sem mudar comportamento)

Objetivo: testar o kernel sem Tauri/GTK/áudio; reduzir tempo de compilação e
conflitos de merge.

```
windows/
  crates/
    pets-core/      # pet_runtime: store, admission, authority, driver (sem Tauri)
    pets-factory/   # esquema, moldes, validação de pets.factory.json
    pets-adapters/  # codex, gravity, copilot, ollama, openai-compat
    pets-guardian/  # saúde, inventário, adaptador sysworkspace
    coucou-voice/   # speech/voice (sherpa-onnx, cpal)
  src-tauri/        # só cola Tauri: comandos, janelas, eventos
```

Passos (cada um é um PR que passa os mesmos testes):
1. Criar workspace Cargo; mover `pet_runtime/` para `pets-core` **sem alterar
   código** (só caminhos `use`). Dependências do Tauri proibidas na crate.
2. Substituir os prefixos `pet_*.rs` raiz por módulos/crates conforme a lista.
3. Partir ficheiros > 1 500 linhas (`chat.rs`, `spotify.rs`, `lib.rs`) por
   responsabilidade; `lib.rs` só regista comandos.
4. Introduzir *traits* de fronteira (`Clock`, `ProcessRunner`, `Store`) para testar
   sem relógio/processos reais.
5. Meta de tempo: `cargo test -p pets-core` < 60 s sem contentor GTK.

**Aceitação:** `pets-core` compila e testa em CI sem libs gráficas.

**Estado (M3, medido):** o passo 1 não é mecânico. O kernel é um único SCC
(ADR-0004), por isso `pets-core` guarda os ports. O passo 3 foi reenquadrado:
tirar o código do fork dos ficheiros do upstream em vez de os partir
(`chat.rs` 3 137 → 1 441, `lib.rs` 1 751 → 1 656, `spotify.rs` fica como está).
`coucou-voice` existe com as peças sem dispositivo. `pets-adapters` e
`pets-guardian` esperam pelos ports de provider e de sonda (M4/M5), ver ADR-0006.

## Fase 4 — Reutilização (ver `BUILD-VS-REUSE.md`)

Executar os spikes S1–S5, um de cada vez, cada um com ADR. Não iniciar
migração sem o spike ter passado os critérios. Ordem de valor: S4 (recorrência,
barato) → S3 (SQLite) → S2 (Cedar) → S1 (ACP) → S5 (MCP).

## Fase 5 — Fábrica de pets como produto interno

1. **Um esquema** (`pets.schema.json`) para `pets.factory.json`; `pets.default.json`
   é gerado e verificado em CI (diferença = falha).
2. Comando `cargo xtask pet new <id> --mold llm|application|service` que cria
   entrada de catálogo, perfil vazio (sem grants), teste de contrato e linha em
   `docs/status/pets.md`.
3. Regra por pet (ficha de 1 página): identidade estável, molde, fontes,
   capacidades **pedidas**, grants **concedidos**, estado de validação. IDs nunca
   se renomeiam; novas identidades levam `introducedIn`.
4. Contrato de teste comum para qualquer pet novo: arranque a frio, reinício,
   revogação de grant, falha do provider visível, 0 % CPU a dormir.
5. Mover as regras normativas dispersas (`PET-RULES`, `PET-FACTORY`) para
   `docs/pets/` com um único índice.

## Fase 6 — Fluxo de trabalho (acaba o trabalho repetido)

- **Issues como backlog**: criar épicos F0–F7 e um issue por requisito (49) com
  labels `grupo:G1…G10`, `pet:<id>`; PRs fecham issues; o YAML aponta para eles.
- **Actions pesadas desativadas (05/12)**: Build, Linux, Release, Windows e Android release (20–40 min cada) estão `disabled_manually`; reativar só para candidatas a release. Validação diária é local.
- **CI do fork** (`.github/workflows/fork-ci.yml`): `npm ci && tsc && npm test`,
  validação dos esquemas JSON/YAML, `cargo test -p pets-core`, `cargo fmt --check`,
  `cargo clippy -D warnings` nas crates novas. Build RPM/contentor em *nightly*.
- **Definition of Done** única (em `AGENTS.md`): teste que falha sem a alteração,
  doc de contrato atualizada, estado no YAML, sem entrada narrativa nova.
- **Retenção de builds**: política T0–T4 já existe (`STORAGE.md`); acrescentar
  inventário `receipts → requisito/versão instalada` e uma lista de eliminação
  *proposta* (nunca automática) por ciclo de 14 dias.
- **Marcos reais**, não de histórico: M1 base+CI, M2 estado como dados,
  M3 crates, M4 percurso de referência (F2), M5 uso prolongado 7 dias (F4),
  M6 aceitação instalada dos requisitos G10.

## Ordem e esforço (estimativa grosseira)

| Marco | Conteúdo | Esforço |
|---|---|---|
| M1 | Fase 0 + 1.º merge de teste + CI mínima | 2–4 dias |
| M2 | Fase 2 | 2–3 dias |
| M3 | Fase 3 (passos 1–3) | 1–2 semanas, em fatias |
| M4 | S3/S4 + F1/F2 (percurso de referência) | 2–3 semanas |
| M5 | Fase 5 + S1/S2 + F4/F6 | contínuo |
| M6 | Aceitação instalada G10 (OBS/REL), após M4/M5 | por entrega |

## O que NÃO fazer

- Não reescrever o kernel "limpo": mover e testar primeiro.
- Não adotar Temporal/LangGraph/serviços residentes (violam local-first, 0 % CPU).
- Não criar mais documentos de estado narrativos.
- Não apagar `.build/` por antiguidade; só com lista exata autorizada.
- Não alterar o aspeto do que já existe (regra de `CLAUDE.md`).
