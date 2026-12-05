# Plano de arquitetura e execução — sistema autónomo de pets

Data: 05/12/2026. Base analisada: worktree `coucou-codex`, ramo
`feat/mochi-cli-accounts` (`eec7a571` + 80 ficheiros por commitar de outra
sessão), versão instalada 0.5.1-mochi.107, receita
`~/sysworkspace/domains/desktop/recipes/coucou-fork.json`.

Este documento **não cria requisitos nem uma taxonomia nova**. Ordena o trabalho
restante usando os grupos G1–G10 de [PETS-DELIVERY-GROUPS.md](PETS-DELIVERY-GROUPS.md),
os 43+6 IDs de [PETS-REQUIREMENTS-AUDIT-2026-10-25.md](PETS-REQUIREMENTS-AUDIT-2026-10-25.md)
e o ciclo de [PETS-DEVELOPMENT-METHOD.md](pets/PETS-DEVELOPMENT-METHOD.md). Em caso de
conflito, prevalecem esses documentos e os contratos normativos.

---

## 1. Objetivo: o que é "autónomo" neste projeto

Definição vigente ([PETS-GOAL.md:647-669](pets/PETS-GOAL.md)): pets persistentes e
cooperantes que trabalham **de forma proativa e autorizada** no dia a dia, com
objetivos/tarefas/filas duráveis, trabalho agendado ou por evento, execução
governada e verificada, recuperação de falhas, memória e fontes, decisões
nativas, voz e notificações — continuando com janelas fechadas, reinícios e
falhas, sem obrigar modelos residentes.

Autonomia **não** é auto-autorização. Invariantes que este plano nunca relaxa:

1. Identidade, contexto e autoridade próprios por pet; delegar não transfere
   privilégios ([PET-MESH-CONTRACT.md](pets/PET-MESH-CONTRACT.md)).
2. Suporte desconhecido ≠ suportado; sem troca silenciosa de conta, provider
   ou modelo ([PETS-ARCHITECTURE.md:951-979](archive/PETS-ARCHITECTURE.md)).
3. Admissão/reserva persistidas **antes** de efeitos; efeito incerto é
   reconciliado, nunca repetido automaticamente
   ([PET-DETERMINISTIC-RUNTIME.md:129-139](pets/PET-DETERMINISTIC-RUNTIME.md)).
4. Conteúdo de ferramentas, páginas, calendários, notas e memória é dado não
   fiável, nunca política nem permissão.
5. Ações destrutivas/externas e permissões de agentes exigem clique explícito.
6. Ollama pode coordenar, mas não é intermediário obrigatório nem ponto único
   de falha.
7. O Guardian analisa, mede e propõe; o **sysworkspace é o único executor** de
   alterações persistentes no anfitrião e funciona sem o Coucou.
8. O Coucou está em desenvolvimento: nunca se sobrepõe ao comportamento nativo
   do desktop (atalhos DMS/Hyprland, foco, áudio). 0 % CPU com tudo a dormir.

---

## 2. Diagnóstico do estado atual

| Camada | Existe (código) | Falta para autonomia integral |
|---|---|---|
| Kernel de objetivos | `pet_runtime/` (~28 k linhas, 333 ficheiros): Store versionado (`pet-runtime-v1`), Admission, Authority, Driver/dispatcher, leases, critérios, planos tipados, publicação autenticada | `goals.run` ponta-a-ponta para todos os adaptadores, prioridades/justiça, recuperação integral após crash com efeito incerto, aceitação instalada (RUN/EXE) |
| Agenda e regras | `rules/scheduled.rs` ligado ao tick de manutenção (200 ms), coalesce, sucessão/revisão de regras | IANA/DST, recorrência geral, recuperação offline sem avalanche, banner no desktop operacional, uso prolongado (AUTO-01..05) |
| Adaptadores | Codex app-server, Gravity (`agy`), Copilot CLI, Ollama, LM Studio, OpenAI-compat | Paridade observada por adaptador (sessão, ferramentas, aprovações, consumo); Copilot sem prova real por quota (PET-01..05) |
| Cooperação | `messages.rs`, publicação de planos entre pares | Fan-out, ciclos, backpressure, cancelamento propagado, contabilidade cumulativa (TEAM-01/02) |
| Contexto/memória | `pet_memory`, `assistant_memory`, calendários multi-fonte, proveniência | CTX-05 em falta; RSS/IMAP/documentos por desenvolver; seleção de memória para contexto (CTX/MEM) |
| Sistema/Guardian | Saúde, inventário `HostComponents`, Som limitado, `native_system_plan` | Findings de segurança, baseline temporal, adaptador sysworkspace, remediação governada, proatividade (GUA-02/04/05 só desenhados) |
| Voz | Sessão contínua, Whisper/Parakeet local, Raquel (edge-tts) | Autoridade equivalente ao chat, prova com Bluetooth real (VOICE-01/02) |
| Entrega | RPM .107 instalado, backup verificado | `source.commit: null` na receita, commits do fork suspensos, 80 ficheiros por integrar, estado espalhado por ~34 k linhas de docs |

**Conclusão:** os primitivos de autonomia já existem e são rigorosos. O
estrangulamento já não é falta de mecanismos, é **consolidação**: base não
reproduzível, ~100 builds privadas, estados documentais divergentes (o MD diz
G3 em curso, o JSON diz G9) e nenhum dos 49 requisitos fechado. O plano
prioriza fechar percursos completos sobre acrescentar mecanismos — em linha
com o passo 3 do método ("consolidar antes de aumentar a variedade").

---

## 3. Arquitetura-alvo (reutiliza o que existe)

### 3.1 Camadas

```text
┌──────────────────────────── Superfícies (clientes) ────────────────────────────┐
│ Habitat/bar DMS · cartões originais · chat · voz · notificações · Definições   │
└───────────────▲───────────────────────────────────────────────▲────────────────┘
                │ comandos Tauri tipados (lib.rs)                │ eventos
┌───────────────┴──────────── Backend Coucou (processo Tauri) ──┴────────────────┐
│ Perceção     hooks/pipe · presença · pet_calendar · pet_sources · pet_health   │
│              pet_host_inventory · MPRIS · fontes PIF (leitura)                 │
│ Decisão      rules/scheduled · objetivos do utilizador · planning (proposta)   │
│ Admissão     admission · authority · pet_capabilities · pet_system_access ·    │
│              orçamentos/reservas                                               │
│ Execução     dispatcher (Driver) → adaptadores (Codex, Gravity, Copilot,       │
│              Ollama, LM Studio, runtimeOnly determinístico, native_system_plan)│
│ Verificação  criteria · recibos · reconciliação de incerteza                   │
│ Memória      pet_memory · assistant_memory · artefactos com proveniência       │
│ Cooperação   messages · plan_publication · authority_peer_publication          │
│ Recuperação  store · lease_controller · lease_maintenance · backup/restauro    │
└───────────────▲───────────────────────────────────────────────▲────────────────┘
                │ CLI/contrato JSON (leitura + plano)            │ pipelines aprovadas
┌───────────────┴───────────── Fora do Coucou ──────────────────┴────────────────┐
│ sysworkspace (único executor do anfitrião)      PIF (extração/ingestão/índice) │
│ CLIs autenticados (codex, agy, copilot)          Ollama local 127.0.0.1:11434  │
└─────────────────────────────────────────────────────────────────────────────────┘
```

Sem daemon novo, sem broker externo, sem segundo scheduler/ledger, sem modelo
residente por pet ([PETS-ARCHITECTURE.md:858-929](archive/PETS-ARCHITECTURE.md)).

### 3.2 Ciclo autónomo único

Todos os pets e todos os disparadores (pedido, voz, regra, evento, mensagem de
outro pet, finding do Guardian) entram no **mesmo** ciclo:

```text
Perceber → Propor → Admitir → Reservar → Executar → Verificar → Memorizar/Notificar
    ▲                                                                   │
    └────────────── Recuperar (reinício, lease expirada, incerteza) ◄──┘
```

- **Propor** pode ser literal (zero inferência, `runtimeOnly`) ou proposta de
  modelo limitada ao catálogo de planos tipados (`plans.rs`); a proposta nunca
  autoriza efeitos.
- **Admitir** é a interseção implementação × suporte observado × configuração ×
  grants × política × orçamento.
- **Verificar** usa critérios ligados (`criteria.rs`); texto livre fica
  "por verificar", nunca "concluído".

### 3.3 Progressão de autonomia por pet (com o vocabulário existente)

A autonomia de cada pet avança concedendo grants a classes de ator que já
existem — não se cria um novo esquema de níveis:

| Passo | Ator com grant | Significado | Exemplo |
|---|---|---|---|
| 1 | `nativeUser` | O utilizador desencadeia; o pet executa | "Codex, revê este repo" |
| 2 | `taskRuntime` + `runtimeOnly` | Rotina determinística, zero inferência | Guardian recolhe inventário semanal |
| 3 | `taskRuntime` + `providerModel` | Rotina com modelo, plano limitado ao catálogo, orçamento por ocorrência | Preparação diária com calendário |
| 4 | Delegação via mesh | Outro pet pede; o destinatário admite com os seus próprios grants | Guardian pede ao Ollama uma explicação de um finding |

Cada passo é revogável por pet × operação × recurso, e o restauro nunca
reativa grants executáveis.

### 3.4 Papéis dos pets

| Pet (ID estável) | Papel | Inferência |
|---|---|---|
| `ai_ollama` | Conversa local, ditado, coordenador **opcional**, explicações para pets sem IA | Local, carregado a pedido |
| `agent_codex` | Engenharia de software, objetivos delegados longos | Conta ChatGPT via `codex app-server` |
| `agent_antigravity` (Gravity) | Engenharia/pesquisa; modelos Claude/Gemini oferecidos pelo Gravity | Conta `agy` |
| `agent_copilot` | Sessões Copilot CLI; aprovações reais | Conta GitHub (sem quota em testes) |
| `agent_system_guardian` | Saúde, segurança, manutenção; **determinístico** | Nenhuma própria; pode pedir ao Ollama via mesh se ligado |
| Pets de serviço (Spotify, calendário…) | Controlos do domínio que representam | Nenhuma; não ganham chat |

O pet GitHub continua fora de âmbito (dados preservados).

### 3.5 Guardian ⇄ sysworkspace

```text
Guardian (Coucou)                                   sysworkspace
  observar (runtimeOnly, classes progressivas) ──►  leitura: manifestos/estado desejado
  baseline + findings determinísticos
  proposta (diff de manifesto / transação)
  [opcional] Ollama explica o finding via mesh
  cartão de decisão ──► clique do utilizador ──────► scripts/workstation.py (contrato real)
                                                     transação + commit assinado
  verificar resultado (nova observação) ◄────────── recibo
```

O Guardian nunca escreve no anfitrião, nunca aprova o próprio plano e não
contorna recusas através de outro pet. Qualquer interface nova no sysworkspace
(p. ex. saída JSON de estado) é alteração **do sysworkspace**, versionada lá,
utilizável sem o Coucou.

### 3.6 Fontes e ingestão via PIF

Por preferência permanente do proprietário, extração/ingestão/indexação de
conteúdos (RSS, IMAP, documentos, notas) é feita na **PIF** com pipelines e
conexões aprovadas. O Coucou consome o resultado como fonte só de leitura, com
proveniência e frescura. Conectores em falta → issue em `PedroMglo/PIF`; o
Coucou não cria extratores paralelos.

---

## 4. Plano passo a passo

Regras de execução (do método): uma entrega em implementação de cada vez;
unidades de horas a dois dias; ficha antes de editar; verificação proporcional
ao risco; integrar cedo; capacidades incompletas ficam desativadas pelos
mecanismos existentes.

### F0 — Base reproduzível e estado único (G10, ARC-03) — **pré-requisito**

Problema: sem base reproduzível, nenhuma entrega posterior pode ser aceite.

1. **Decisão do utilizador:** levantar (ou não) a suspensão de commits do fork.
2. Integrar as 80 alterações pendentes em commits focados no ramo
   `feat/mochi-cli-accounts`, depois de confirmar com a sessão de origem.
3. Alinhar o checkout principal `~/Projects/coucou` (ainda em
   `fix/linux-desktop-voice`, mochi.6) ou marcá-lo explicitamente como
   histórico.
4. Preencher `source.commit` e assinatura na receita do sysworkspace para a
   versão instalada (commit no sysworkspace).
5. Uma única vista de estado gerada a partir de
   `PETS-REQUIREMENTS-AUDIT-2026-10-25.json` (49 IDs × estado × prova × âmbito),
   substituindo o "ponto de situação" narrativo; corrigir `grupoAtual` do JSON.

Aceitação: build da .107 (ou sucessora) reprodutível a partir de um commit
publicado; receita com commit; uma tabela de estado consistente.

### F1 — Paridade de providers observada (G1: ARC-01..03, PET-01..05)

1. Matriz observada por adaptador: sessão/identidade, ferramentas, aprovações,
   streaming, cancelamento, consumo, falha do provider.
2. Fechar os gaps registados em [PETS-ARCHITECTURE.md:1052-1066](archive/PETS-ARCHITECTURE.md):
   Codex (identidade de sessão, aprovações, consumo), Gravity (controlo,
   continuidade), Ollama (tarefas, memória, regras), LM Studio/APIs.
3. Copilot: aceitação com protocolo sintético; prova real só com autorização
   de quota.

Aceitação: para cada pet LLM, o mesmo objetivo de teste corre pelo Driver com
aprovação nativa, cancelamento e falha do provider visível — sem fallback.

### F2 — Kernel autónomo fechado (G2: RUN-01..05, EXE-01..04)

Percurso de referência (do método): objetivo delegado → janela fechada →
reinício da app e do PC → retoma com consumo/reservas preservados →
Pause/Cancel → efeito confirmado nunca repetido → efeito incerto reconciliado.

1. `goals.run` ponta-a-ponta para todos os adaptadores da F1.
2. Prioridades e justiça entre pets na fila do Driver; limites de concorrência
   ligados a `pet_resources` (GPU 8 GB, RAM).
3. Testes de crash (kill -9 em cada fase) com fixtures sintéticas.

Aceitação: percurso de referência passa na RPM candidata instalada.

### F3 — Contexto, memória e fontes (G4/G5: CTX-01..05, MEM-01/02, DATA-01)

1. Seleção explícita de memória para contexto (guardar ≠ incluir), por dono.
2. CTX-05 (em falta) segundo o contrato da auditoria.
3. Fontes PIF: pedir/usar pipelines para RSS/IMAP/documentos; adaptador de
   leitura no Coucou com proveniência, frescura e falha parcial.
4. DATA-02 (PostgreSQL) só com benefício demonstrado.

Aceitação: objetivo usa memória + fonte PIF, mostra proveniência/frescura,
e uma fonte indisponível resulta em cobertura parcial declarada.

### F4 — Rotinas proativas (G6: AUTO-01..05)

1. Recorrência com fuso IANA e DST; coalesce/catch-up após máquina desligada
   sem avalanche de alertas ou trabalho.
2. Notificações no desktop operacional (banner DMS) dentro da janela
   autorizada.
3. AUTO-04: observação automática de objetivos/resultados do projeto e
   proposta de decisões como dados.
4. **Uso prolongado:** 7 dias reais com 2–3 rotinas (preparação diária,
   resumo de projeto, inventário Guardian), medindo ocorrências, consumo e
   recursos.

Aceitação: relatório do período sem ocorrências duplicadas/perdidas e com
transição de DST simulada.

### F5 — Cooperação entre pets (G3: TEAM-01/02)

1. Fan-out e fan-in com contabilidade cumulativa de orçamento.
2. Deteção de ciclos, backpressure e propagação de cancelamento.
3. Recuperação de publicação parcial e verificação dos resultados recebidos.
4. Ollama como coordenador opcional: o sistema funciona com ele desligado.

Aceitação: Codex delega pesquisa ao Gravity e resumo ao Ollama; cancelar o
objetivo pai cancela os filhos; ACK perdido não duplica trabalho.

### F6 — Sistema e System Guardian (G7: SYS-01..03; G9: GUA-01..06)

Pode começar em paralelo com F4/F5 nas partes só de observação, porque usa
`runtimeOnly`; a remediação depende de F2.

1. GUA-01/03: alargar classes de inventário (pacotes, serviços, units,
   espaço/T0–T4, atualizações) com limites por classe; baseline temporal.
2. GUA-02: findings de segurança determinísticos (advisories DNF, serviços
   expostos, permissões), verificáveis sem LLM.
3. GUA-04: adaptador sysworkspace — ler primeiro o contrato real de
   `scripts/workstation.py`/manifestos; se faltar uma saída estruturada,
   propô-la e implementá-la **no sysworkspace**.
4. GUA-05: remediação governada = proposta → cartão → clique → sysworkspace
   executa e commita → Guardian verifica.
5. GUA-06: proatividade por regra `runtimeOnly` (sem modelo); explicação
   opcional via mesh ao Ollama.
6. SYS: identidade física dos alvos (Som, Rede, Bluetooth) com grants
   independentes; Rede/Bluetooth nunca implícitos.

Aceitação: finding real (p. ex. atualização de segurança pendente) chega ao
pet, gera proposta, é aplicado pelo sysworkspace após clique e reverificado;
com o Coucou parado, o sysworkspace continua totalmente operacional.

### F7 — Voz e integrações (G8: VOICE-01/02, INT-01)

1. Voz entra no mesmo ciclo e admissão que o chat (autoridade equivalente).
2. Prova com microfone/auscultadores Bluetooth reais e pt-PT.
3. Integrações (Spotify/MPRIS, calendário) como pets de serviço sem chat.
4. Nunca capturar atalhos nativos (SUPER+A continua no DMS).

### F8 — Observabilidade, fiabilidade e entrega integral (G10: OBS-01/02, REL-01/02)

Contínua em todas as fases e fechada no fim:

1. Painel de estado por pet/objetivo a partir dos recibos existentes (sem
   telemetria externa).
2. Ensaios de backup/restauro/rollback por versão de formato.
3. Candidata integral → instalação autorizada → 14 dias de uso → aceitação
   humana por cenário (secção 5).

### Dependências

```text
F0 → F1 → F2 ─┬─► F3 → F4 ─┐
              ├─► F5 ──────┼─► F7 → F8 (aceitação integral)
F0 → F6(obs) ─┴─► F6(remediação, após F2)
```

---

## 5. Definição de "sistema autónomo concluído"

Todos os 49 critérios aplicáveis implementados, integrados, verificados e
entregues ([PETS-GOAL.md:669](pets/PETS-GOAL.md)), demonstrados por estes cenários
na versão instalada:

| # | Cenário | Grupos |
|---|---|---|
| C1 | Objetivo delegado ao Codex sobrevive a reinício do PC e conclui sem repetir efeitos | G2 |
| C2 | Preparação diária corre 14 dias com calendário multi-fonte e notificações na janela | G5, G6 |
| C3 | Codex → Gravity → Ollama com cancelamento propagado e orçamento cumulativo | G3 |
| C4 | Guardian deteta, propõe, sysworkspace aplica após clique, Guardian reverifica | G7, G9 |
| C5 | Conversa por voz Bluetooth seleciona pet e executa com a mesma admissão do chat | G8 |
| C6 | Falha de provider/rede mostra estado honesto, sem fallback nem troca de modelo | G1 |
| C7 | Restauro de backup preserva histórico e não reativa grants | G4, G10 |
| C8 | Com o Coucou parado, desktop nativo e sysworkspace funcionam sem degradação | G10 |

---

## 6. Riscos e mitigação

| Risco | Mitigação |
|---|---|
| Expansão contínua de mecanismos sem fechar requisitos | Uma entrega de cada vez; aceitar por cenário, não por número de testes |
| Base não reproduzível | F0 antes de qualquer outra entrega |
| Documentação divergente | Vista de estado única gerada do JSON; documentos datados marcados como históricos |
| Recursos do portátil (RTX 4060 8 GB, 32 GB) | Modelos a pedido, arbitragem em `pet_resources`, 0 % CPU em repouso |
| Quota/custo de providers | Protocolos sintéticos; reais só com autorização e orçamento |
| Guardian com poder excessivo | Executor único sysworkspace; propostas exigem clique |
| Coucou interferir com o desktop | Regra 8; teste C8 |

---

## 7. Decisões pendentes do proprietário

1. Levantar a suspensão de commits/push do fork (bloqueia F0).
2. Teto de autonomia do Guardian: só propor, ou aplicar automaticamente uma
   classe de baixo risco pré-aprovada (por defeito: só propor).
3. Papel do Ollama: coordenador preferencial ou apenas especialista.
4. Duração dos ensaios de uso prolongado (proposta: 7 dias em F4, 14 em F8).
5. Regresso do pet GitHub ao âmbito.

## 8. Próximo passo concreto

Ficha da F0 (formato do método):

```text
Entrega e IDs relacionados: F0 — G10, ARC-03
Comportamento observável e limite do âmbito: build reprodutível a partir de commit publicado; estado único dos 49 IDs
Base identificada e componentes afetadas: eec7a571 + 80 ficheiros locais; receita coucou-fork.json; docs de estado
Critérios de aceitação verificáveis: rebuild com hash conhecido; receita com source.commit; tabela gerada sem divergências
Verificações necessárias e provas reutilizáveis: suite de regressão afetada; provas da .107 reutilizáveis se fontes iguais
Condição de integração/entrega e dependência seguinte: decisão 7.1 do proprietário → F1
```
