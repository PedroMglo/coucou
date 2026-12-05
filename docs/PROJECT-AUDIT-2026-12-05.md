# Auditoria do fork Coucou — 05/12/2026

Âmbito: checkout `~/Projects/coucou` (`fix/linux-desktop-voice`, mochi.6), worktrees
irmãs, issues, documentação e testes. Tudo o que está aqui foi medido ou lido a
5/12/2026; o que **não** foi executado está marcado como tal.

## 1. Resumo

O fork já não é "o Coucou com umas alterações": é um **sistema de pets
governado** (kernel de objetivos, admissão/autoridade, mesh, fábrica, Guardian)
construído sobre a app Tauri do Coucou. O mecanismo existe em grande parte; o que
falta é **consolidação**: uma base única, estado verificável, entregas fechadas.
Os três maiores riscos não são técnicos:

1. **Fragmentação de código** — o trabalho real vive em 4 worktrees; o checkout
   principal é histórico.
2. **Deriva do upstream** — o fork parte de `841a81ce` (0.5.x); `upstream/main`
   está **944 commits à frente** (Coucou 0.10.0, Windows/Linux 0.7.0).
3. **Documentação como diário** — 36 859 linhas em `docs/` da worktree principal
   de pets, com estado narrativo, números de build e entradas datadas por cima
   umas das outras; já contradiz o seu próprio JSON (`PETS-AUTONOMY-PLAN.md` §2).

## 2. Estado medido

| Item | Valor | Fonte |
|---|---|---|
| Checkout atual | `fix/linux-desktop-voice`, 2 commits à frente de origin, árvore limpa | `git status` |
| Worktrees | `coucou` (fix/linux-desktop-voice), `coucou-codex` (feat/mochi-cli-accounts, **80 ficheiros por commitar**), `coucou-companions` (feat/living-companions @ `841a81ce`), 2 em `coucou-codex/.build/` | `git worktree list` |
| Fork vs oficial 0.5.x (`841a81ce`) | checkout atual: 122 ficheiros, +10 770 linhas; `coucou-codex`: 1 335 ficheiros, **+215 883 linhas**, 21 commits | `git diff --shortstat` |
| Upstream | `ff88a078` (4/12), 944 commits à frente da base do fork | `git rev-list` |
| Rust (`coucou-codex`) | 133 612 linhas; `pet_runtime/` 27 851 linhas; ~3 730 `#[test]` | `wc`, `grep` |
| TypeScript (`coucou-codex`) | 34 616 linhas | `wc` |
| Testes JS (checkout atual) | **466/466 passam**; `tsc --noEmit` limpo | corrido hoje |
| Testes Rust | **não corridos hoje**: exigem o contentor Fedora/SDK nativo e o protocolo de `STORAGE.md` (~300 s/build) | — |
| `.build/` em `coucou-codex` | **4,7 TB**, 1 280 entradas; `windows/target` 70 GB | `du` |
| Requisitos de pets | 43 originais + 6 Guardian = 49; o plano de 5/12 afirma **nenhum fechado** | `PETS-AUTONOMY-PLAN.md` §2 |
| Issues GitHub (fork) | #1 fechada (CPU Wayland); #3 aberta (Guardian ⇄ sysworkspace, GUA-04/05/06) | `gh issue list` |
| Versão instalada | 0.5.1-mochi.107 (RPM via receita sysworkspace; `source.commit` por preencher) | `PETS-AUTONOMY-PLAN.md` |

## 3. Arquitetura (como está)

```
Superfícies (Tauri webviews: habitat/bar, cartões, chat, voz, Definições)
   ▲ comandos Tauri (lib.rs)   ▲ eventos
Backend Rust (um processo)
  Perceção  hooks/pipe, presença, calendário, fontes, saúde, inventário, MPRIS
  Decisão   regras agendadas, objetivos, planos tipados
  Admissão  admission, authority, capabilities, system_access, orçamentos
  Execução  Driver/dispatcher → adaptadores (Codex app-server, Gravity/agy,
            Copilot CLI, Ollama, LM Studio, OpenAI-compat, runtimeOnly)
  Verificação  critérios, recibos, reconciliação de incerteza
  Memória   pet_memory, assistant_memory
  Cooperação  messages, plan_publication (mesh)
  Recuperação store versionado, leases, backup/restauro
Fora: sysworkspace (único executor), PIF (ingestão), CLIs autenticados, Ollama
```

O desenho em camadas é **sólido** e coerente com a literatura de agentes
(perceber → propor → admitir → executar → verificar; efeitos incertos reconciliados,
nunca repetidos). Os invariantes (autonomia ≠ auto-autorização; conteúdo externo é
dado; Guardian sem modelo; sysworkspace único executor) estão bem definidos e
devem ser preservados.

## 4. O que está feito / planeado

**Feito (código existente, validação sintética/privada):** presença e habitat de
pets na barra (Linux/DMS), voz local pt-PT, adaptadores Codex/Gravity/Copilot/
Ollama/LM Studio, kernel `pet_runtime` (store, admissão, autoridade, leases,
critérios, publicação de planos), regras agendadas, memória, fábrica de pets
(catálogo 26 identidades, `pets.factory.json`/`pets.default.json`), Guardian de
saúde/inventário (só leitura), backups com restauro.

**Planeado (`PETS-AUTONOMY-PLAN.md`, F0–F7):** base reproduzível (F0), paridade de
providers (F1), kernel autónomo fechado com crash-tests (F2), contexto/memória/
fontes PIF (F3), rotinas proativas com IANA/DST e uso prolongado de 7 dias (F4),
cooperação entre pets (F5), Guardian ⇄ sysworkspace (F6, issue #3), voz (F7).

**Em falta de forma transversal:** aceitação instalada de qualquer requisito;
percurso de referência de autonomia (objetivo → janela fechada → reinício →
retoma); uso prolongado; paridade real do Copilot (sem quota).

## 5. Problemas encontrados

### P1 — Base não reproduzível e árvores paralelas (crítico)
`coucou-codex` tem 80 ficheiros por commitar de outra sessão e "suspensão de
commits do fork" declarada; o checkout principal é anterior (mochi.6 vs .107). Não
há um commit publicado a partir do qual a .107 se reconstrua.

### P2 — Deriva do upstream (crítico a médio prazo)
944 commits em falta, incluindo Yandex Music, página da crew, mudanças de janela
do agente e releases 0.10/0.7. Cada semana aumenta o custo de merge. Existem
`PETS-UPSTREAM-PARITY-*.md` (3 293 linhas) a comparar à mão com o 0.5.0.

### P3 — Documentação não escalável (alto)
- Ficheiros de 2 000–6 000 linhas (`PETS-VALIDATION.md` 6 087, `PETS-ARCHITECTURE.md`
  4 209, `PETS-IMPLEMENTATION-STATUS.md` 3 122) que são diários cronológicos.
- ~20 `PETS-INSTALLED-DELIVERY-*.md` + 5 `PETS-PROJECT-*-2026-11-17.md` +
  `PETS-ARCHITECTURE-HISTORY` (3 953) — registos, não referência.
- Estado em texto livre (`"integrado1017;29dirigidosA4/…/full3281"`) no JSON dos
  requisitos: não é consultável nem agregável.
- Os próprios docs afirmam que "a contagem de testes não mede conclusão".

### P4 — Monólito Rust com granularidade de ficheiro excessiva (alto)
~330 ficheiros em `src-tauri/src` raiz com prefixos (`pet_*`, `settings_*`,
`shortcuts_*`, `authority_*` ×60+ em `pet_runtime/`) em vez de crates/módulos com
fronteiras. Compilação ~300 s; `chat.rs` 3 135 linhas, `spotify.rs` 2 169.
Uma única crate impede testar o kernel sem Tauri/GTK/sherpa-onnx/cpal.

### P5 — Reinvenção de infraestrutura genérica (alto)
O kernel implementa à mão durable execution, leases, filas, agendamento,
reconciliação, políticas de autorização e adaptadores de providers. Ver
`docs/BUILD-VS-REUSE.md`.

### P6 — Higiene de build/armazenamento (médio)
4,7 TB em `.build/`, 70 GB em `windows/target`, ~100 builds privadas, receita sem
commit. `STORAGE.md` define o protocolo, mas não há retenção automática nem
inventário por artefacto ligado a requisitos.

### P7 — Teste Rust fora do ciclo rápido (médio)
JS corre em 0,5 s; Rust exige contentor e SDK. Não há CI do fork para
`feat/mochi-cli-accounts`; os workflows em `.github/workflows` são do upstream.

### P8 — Fábrica de pets sem fronteira de domínio clara (médio)
`pet_factory.rs` (222 linhas) é pequena; a lógica de moldes vive espalhada por
`PET-FACTORY.md` (211 linhas de regras + entradas datadas), `PET-RULES.md` (813),
`PET-CAPABILITIES-CONTRACT.md` (1 308), `pets.factory.json`, `pets.default.json`
(gerado). Falta um esquema único validado em CI e um comando para "criar pet".

### P9 — Estado do issue tracker
Só 2 issues; o plano vive em Markdown. Sem milestones, sem épicos F0–F7, sem
vínculo requisito→issue→PR.

## 6. Conclusão e prioridades

1. Estabilizar a base (P1) e decidir a estratégia de upstream (P2).
2. Tornar o estado dos requisitos **dados** (P3) e arquivar o diário.
3. Partir o monólito em crates testáveis sem Tauri (P4).
4. Substituir infraestrutura genérica quando a avaliação o justificar (P5).
5. Só depois, fechar F1→F2 com o percurso de referência.

O detalhe, ordem e critérios estão em `docs/REFACTOR-PLAN.md`.
