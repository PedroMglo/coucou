# Construir ou reutilizar — avaliação de frameworks (05/12/2026)

Regra: **o que nasce do zero tem de ser o que ninguém resolve por nós** (governação
por pet, Guardian⇄sysworkspace, UX dos pets). Infraestrutura genérica deve vir de
projetos mantidos, desde que respeite as restrições do projeto: local-first,
offline, sem telemetria, 0 % CPU em repouso, sem daemon obrigatório novo
(`PETS-AUTONOMY-PLAN.md` §3.1), sem segredos fora do Keychain.

> As recomendações sem ADR são **hipóteses de trabalho**; versões, licenças e
> estado de manutenção têm de ser confirmados num *spike* de 1–2 dias antes de
> qualquer adoção (ver critérios no fim). As ADRs distinguem a direção escolhida
> de uma dependência ou migração efetivamente aceite.

## Mapa

| Necessidade (no código atual) | Reimplementado hoje | Candidatos open source | Recomendação |
|---|---|---|---|
| Protocolo cliente↔agente de código (sessões, aprovações, streaming) | Copilot já usa ACP; Gravity usa stream-json privado; Codex usa app-server | **ACP — Agent Client Protocol**, SDK Rust oficial ou extração do cliente existente | **Direção ACP para Copilot/agy; adoção condicionada** ([ADR-0009](adr/0009-acp-reuse-boundary.md)). SDK 5.6.1 Apache-2.0 avaliado documentalmente, não instalado. Preservar fences e identidade; provar substituição no produto. Codex app-server e Ollama HTTP mantêm-se. |
| Ferramentas/capacidades expostas a agentes e modelos | `pet_capabilities/`, `pet_system_access`, plugins MCP internos (`pet_mcp_form`) | **MCP** (Model Context Protocol), SDK Rust `rmcp` | **Adotar** como formato de ferramentas. O que é próprio fica na camada de *grants* por cima. |
| Comunicação pet↔pet (mesh) | `messages.rs`, `plan_publication`, `PET-MESH-CONTRACT.md` (808 linhas) | **A2A** (Agent2Agent, Linux Foundation) | **Acompanhar, não adotar** ainda: o mesh é local, no mesmo processo; usar A2A só se pets saírem do processo/máquina. Alinhar nomes de conceitos (task, artifact) para migração futura. |
| Durable execution (retoma após crash, reconciliação, efeitos exatamente-uma-vez) | `pet_runtime/` Store versionado, leases, reconciliação (~28 k linhas) | **Temporal**, **Restate**, **DBOS**; biblioteca embutida: **apalis**, **sqlx + SQLite** | Temporal/Restate exigem servidor — **conflita** com "sem daemon". Opção realista: **SQLite (WAL) como único store** + a máquina de estados atual, ou DBOS/Restate só se o spike mostrar modo embutido. Não reescrever; **reduzir** o Store a esquema SQL + testes de crash. |
| Orquestração de grafos de agentes com checkpoints e *human-in-the-loop* | Driver/dispatcher, planos tipados, critérios | **LangGraph** (Python), **OpenAI Agents SDK**, **rig** / **Goose** (Rust) | **Não adotar como núcleo** (runtimes Python/serviço contradizem o desenho). **Estudar Goose** (Rust, MCP, receitas) como referência de ciclo e *recipes*; reutilizar conceitos, não dependência. |
| Política de autorização (grants por pet × operação × recurso, revogável) | `authority_*` (60+ ficheiros), `admission*` | **Cedar** (AWS, Rust, embutível), **OPA/Rego** (Wasm), **Casbin** | **Adopção adiada** ([ADR-0008](adr/0008-system-policy-cedar-spike.md)): o spike isolado compara cinco concessões de Sistema com o matcher real. Mantêm-se a validação estrutural e a autoridade nativa; não há ainda substituição demonstrada da admissão integral. |
| Agendamento (regras, recorrência, IANA/DST, catch-up) | `rules/scheduled.rs` + tick 200 ms | `croner`/`cron` + `chrono-tz`; **systemd user timers** (`Persistent=true`) | **Reutilizar crates** para recorrência/fuso (F4 pede IANA/DST: não reimplementar). Para trabalho com Coucou fechado, usar **systemd timers** (já em Fedora) via sysworkspace. |
| Fila local persistente | Driver + Store | **SQLite** + `apalis` ou `sqlx` | Como em durable execution: SQLite. |
| Inferência local / providers | `local_chat*`, `lmstudio`, `openai_compat` | **Ollama**, **LiteLLM** (proxy OpenAI-compat), crate **genai**/**rig** | Manter OpenAI-compat único; **não** manter um adaptador por provider HTTP. LiteLLM só como processo opcional do utilizador. |
| Voz (ASR/TTS/VAD) | `speech/`, `voice/`, sherpa-onnx, Piper/Edge, Whisper | **sherpa-onnx** (já), **faster-whisper**, **silero-vad** | Já se reutiliza. Manter; evitar camadas próprias de VAD. |
| Memória/RAG | `pet_memory/`, `assistant_memory*` | **sqlite-vec**, **LanceDB**, **Qdrant** (local), **mem0** | Manter memória simples e auditável; se for preciso semântica, **sqlite-vec** (zero serviço). DATA-02 (PostgreSQL) só com benefício demonstrado — já assim no plano. |
| Observabilidade | `pet_observability/` | **tracing** + **OpenTelemetry** (exportação local) | Padronizar em `tracing`; exportação sempre opt-in (regra "sem telemetria"). |
| Habitat/ janelas Wayland | `desktop.rs`, `platform/linux.rs`, gtk-layer-shell | **gtk-layer-shell**, **Quickshell**/**DMS** plugin | Já usa gtk-layer-shell. Manter a geometria via plugin DMS (contrato `coucou-bar-space.json`). |
| Ingestão/extração | (proibido: só leitura) | **PIF** (proprietário) | Mantém-se por regra permanente: pedir via issue em `PedroMglo/PIF`. |
| Gestão do anfitrião | — | **sysworkspace** | Mantém-se como único executor. |

## O que fica genuinamente próprio (justifica trabalho de raiz)

1. Modelo de **autoridade por pet** (identidade, grants revogáveis, delegação sem
   transferência de privilégios) — a semântica; a linguagem/avaliação pode vir de Cedar.
2. **Guardian determinístico** ⇄ sysworkspace (allowlist tipada, token, `--expected`).
3. **Fábrica de pets** (moldes de domínio, catálogo estável de IDs).
4. UX: habitat na barra, cartões originais, fala, política "nunca se sobrepõe ao desktop".
5. Contratos de **reconciliação de efeito incerto** — a política é nossa; o
   armazenamento transacional é commodity (SQLite).

## Critérios para aceitar uma dependência (spike obrigatório)

1. Licença compatível (MIT/Apache-2.0; ver `LICENSE`, `LICENSE-ASSETS.md`).
2. Funciona **offline**, local, sem telemetria por omissão.
3. Sem serviço residente novo; 0 % CPU com pets a dormir (medir).
4. Cabe na crate sem puxar runtime incompatível (Python, JVM, servidor).
5. Justificada em comentário no `Cargo.toml`, como já se faz (`docs/ANDROID_LINK.md`).
6. Teste de substituição: um módulo antigo apagado e os testes existentes passam.
7. Registo em `docs/adr/` (decisão, alternativas, reversibilidade).

## Spikes propostos (ordem)

| # | Spike | Resultado esperado | Decide |
|---|---|---|---|
| S1 | Cliente **ACP** partilhável para Copilot/agy ([ADR-0009](adr/0009-acp-reuse-boundary.md)) | Aprovação + cancelamento pelo Coucou, comparação SDK/extração e remoção medida apenas do protocolo privado; sem tocar no Driver | SDK oficial ou extração do cliente Copilot existente? |
| S2 | **Cedar** avaliando 5 grants reais da admissão | Mesma decisão que `admission.rs` nos testes existentes | Migrar autoridade? |
| S3 | **SQLite WAL** como Store do `pet_runtime` com `kill -9` por fase | Retoma sem duplicar efeito | Simplificar Store? |
| S4 | `croner` + `chrono-tz` em `rules/scheduled.rs` com DST simulado | F4 IANA/DST sem código próprio | Reutilizar recorrência |
| S5 | `rmcp` expondo 3 ferramentas do Guardian | Ferramentas MCP com *grants* por cima | MCP como formato |
