# Arquitetura do sistema de pets autónomos

Visão atual e curta (substitui `PETS-ARCHITECTURE.md`, agora em `archive/`, como
referência de leitura). Sem histórico: o diário está em `docs/archive/`.
Plano de execução: [PETS-AUTONOMY-PLAN.md](PETS-AUTONOMY-PLAN.md) e
[REFACTOR-PLAN.md](REFACTOR-PLAN.md). Estado dos requisitos:
[status/requirements.json](status/requirements.json).

## 1. Objetivo

Cada pet tem identidade, contexto e permissões próprias e consegue percorrer
sozinho o ciclo *perceber → propor → admitir → executar → verificar → memorizar*,
sempre dentro de grants revogáveis. "Autónomo" **não** significa
auto-autorizado.

## 2. Camadas

```text
┌────────────────────────── Superfícies (clientes) ──────────────────────────┐
│ Habitat/bar DMS · cartões · chat · voz · notificações · Definições          │
└──────────────▲─────────────────────────────────────────────▲───────────────┘
               │ comandos Tauri tipados (lib.rs)               │ eventos
┌──────────────┴──────────── Backend Coucou (processo Tauri) ──┴──────────────┐
│ Perceção     hooks/pipe · presença · pet_calendar · pet_sources · pet_health │
│              pet_host_inventory · MPRIS · fontes PIF (só leitura)            │
│ Decisão      rules/scheduled · objetivos do utilizador · planning (proposta) │
│ Admissão     admission · authority · pet_capabilities · pet_system_access ·  │
│              orçamentos e reservas                                           │
│ Execução     dispatcher (Driver) → adaptadores (Codex, Gravity, Copilot,     │
│              Ollama, LM Studio, runtimeOnly, native_system_plan)             │
│ Verificação  criteria · recibos · reconciliação de incerteza                 │
│ Memória      pet_memory · assistant_memory · artefactos com proveniência     │
│ Cooperação   messages · plan_publication · authority_peer_publication       │
│ Recuperação  store · lease_controller · lease_maintenance · backup/restauro  │
└──────────────▲─────────────────────────────────────────────▲───────────────┘
               │ CLI/JSON (leitura + plano)                    │ pipelines aprovadas
┌──────────────┴──────────────── Fora do Coucou ──────────────┴──────────────┐
│ sysworkspace (único executor do anfitrião)   PIF (extração/ingestão/índice) │
│ CLIs autenticados (codex, agy, copilot)       Ollama local 127.0.0.1:11434  │
└──────────────────────────────────────────────────────────────────────────────┘
```

Restrições de desenho: sem daemon novo, sem broker externo, sem segundo
scheduler/ledger, sem modelo residente por pet, 0 % CPU com todos os pets a
dormir.

## 3. Ciclo autónomo único

Todos os disparadores (pedido, voz, regra, evento, mensagem de outro pet, finding
do Guardian) entram no mesmo ciclo:

```text
Perceber → Propor → Admitir → Reservar → Executar → Verificar → Memorizar/Notificar
    ▲                                                                │
    └──────────── Recuperar (reinício, lease expirada, incerteza) ◄──┘
```

- **Propor**: literal (zero inferência, `runtimeOnly`) ou proposta de modelo
  limitada ao catálogo de planos tipados (`plans.rs`). Uma proposta nunca autoriza
  efeitos.
- **Admitir**: interseção de implementação × suporte observado × configuração ×
  grants × política × orçamento. Persistido **antes** dos efeitos.
- **Verificar**: critérios ligados (`criteria.rs`); texto livre fica "por
  verificar", nunca "concluído".
- **Recuperar**: um efeito incerto é reconciliado, nunca repetido em silêncio.

### Captura de voz

Uma entrada de voz captura as preferências, a configuração dos pets, a origem
autorizada, o microfone selecionado e o motor ASR antes de abrir o dispositivo.
O endpoint nativo é identificado e mantido pelo worker de áudio; durante a
gravação, as rotas manual e contínua revalidam a origem e a seleção a cada 250 ms.
Uma revogação fecha a captura, descarta o áudio em memória e impede transcrição
ou envio posterior. Os testes sintéticos não substituem a aceitação com áudio e
hardware reais.

## 4. Progressão de autonomia por pet

Avança concedendo grants a classes de ator existentes; não há esquema de níveis
novo.

| Passo | Ator com grant | Significado | Exemplo |
|---|---|---|---|
| 1 | `nativeUser` | O utilizador desencadeia; o pet executa | "Codex, revê este repo" |
| 2 | `taskRuntime` + `runtimeOnly` | Rotina determinística, zero inferência | Guardian recolhe inventário semanal |
| 3 | `taskRuntime` + `providerModel` | Rotina com modelo, plano limitado ao catálogo | Preparação diária com calendário |
| 4 | Delegação via mesh | Outro pet pede; o destinatário admite com os seus grants | Guardian pede ao Ollama uma explicação |

Cada passo é revogável por pet × operação × recurso; o restauro nunca reativa
grants executáveis.

## 5. Pets e papéis

| Pet (ID estável) | Papel | Inferência |
|---|---|---|
| `ai_ollama` | Conversa local, ditado, coordenador **opcional** | Local, a pedido |
| `agent_codex` | Engenharia de software, objetivos longos | Conta ChatGPT (`codex app-server`) |
| `agent_antigravity` | Engenharia/pesquisa | Conta `agy` |
| `agent_copilot` | Sessões Copilot CLI; aprovações reais | Conta GitHub |
| `agent_system_guardian` | Saúde, segurança, manutenção; **determinístico** | Nenhuma; pode pedir ao Ollama via mesh |
| Pets de serviço (Spotify, calendário…) | Controlos do domínio | Nenhuma |

A fábrica de pets parte de `windows/src-tauri/pets.factory.json`;
`pets.default.json` é **gerado**, nunca editado à mão ([PET-FACTORY.md](pets/PET-FACTORY.md)).

## 6. Guardian ⇄ sysworkspace

```text
Guardian (Coucou)                                  sysworkspace
  observar (runtimeOnly) ───────────────────────►  leitura: manifestos/estado
  baseline + findings determinísticos
  proposta (diff/transação)
  [opcional] Ollama explica o finding via mesh
  cartão de decisão ─► clique do utilizador ─────► scripts/workstation.py
                                                   transação + commit assinado
  verificar (nova observação) ◄─────────────────── recibo
```

O Guardian nunca escreve no anfitrião, não aprova o próprio plano e não contorna
recusas via outro pet. O sysworkspace funciona sem o Coucou.

## 7. Fontes e ingestão

Extração, ingestão e indexação (RSS, IMAP, documentos, notas) são da **PIF**. O
Coucou consome o resultado em modo só de leitura, com proveniência e frescura.
Conectores em falta → issue em `PedroMglo/PIF`; sem extratores paralelos.

## 8. Mapa de código

| Área | Local | Notas |
|---|---|---|
| Runtime autónomo | `windows/src-tauri/src/pet_runtime/` | ~333 ficheiros; autoridade (`authority_*`), admissão, store, leases, driver. Alvo: crate `pets-core` ([#72](https://github.com/PedroMglo/coucou/issues/72)) |
| Ports e transporte | `windows/crates/pets-core/`, `windows/crates/pets-adapters/` | Port de provider e primeiro transporte OpenAI compatível sem Tauri/áudio; admissão e ledger permanecem no host ([ADR-0007](adr/0007-provider-port.md)) |
| Módulos de pets | `windows/src-tauri/src/pet_*.rs` | calendário, fontes, saúde, inventário, fábrica, chat, helper |
| Memória | `assistant_memory.rs`, `pet_memory` | com proveniência |
| Comandos/UI | `windows/src-tauri/src/lib.rs`, `windows/src/` | TS: ilha, hub, definições, vistas |
| Relay de hooks | `windows/hook/` | `coucou-hook` |
| Testes | `windows/tests/` (JS), `#[test]` Rust | ver `AGENTS.md` |

O Hub de Definições anima os canvases montados na janela visível. Remover uma
página liberta os bitmaps e os ouvintes globais do ponteiro, mesmo com a janela
oculta. Um canvas remontado volta a desenhar com as dimensões da vista. O
desenho dos acessórios reutiliza as amostras de ângulo da cabeça e conserva
uma cópia dos pontos de cada arco devolvido.

### Ledger de consumo (`pet_observability`)

O consumo por tentativa é registado como snapshots do servidor com sequência,
nunca como deltas: uma repetição é ignorada e um conflito na mesma sequência é
rejeitado. O ledger ativo é limitado (4 096 tentativas, 4 MiB no pior caso
serializado). Quando cheio e sem tentativas pendentes, é arquivado num segmento
numerado e um novo ledger ativo começa; os arquivos não são apagados e entram
nos totais. Um índice permite recuperar um rename interrompido e um ledger
legado sem índice é migrado sem perda. A captura reenvia o último snapshot até
o actor confirmar a escrita.

## 9. Invariantes

Ver `AGENTS.md` (secção *Invariants*). Resumo: autonomia ≠ auto-autorização;
conteúdo externo é dado, nunca política; admissão persistida antes dos efeitos;
ações destrutivas/externas exigem clique; Guardian determinístico e sysworkspace
único executor; suporte desconhecido ≠ suportado; Ollama opcional; IDs de pets
estáveis; segredos só em cofre; sem telemetria.

## 10. Glossário

- **Admissão (Admission)**: decisão persistida de que um pedido pode avançar,
  derivada de grants, política e orçamento.
- **Authority**: registo de quem pode o quê (pet × operação × recurso),
  incluindo delegações, retiradas e restauros.
- **Driver / adaptador**: ponte para um executor concreto (CLI, Ollama,
  `runtimeOnly`, plano nativo).
- **`runtimeOnly`**: execução determinística sem inferência.
- **Grant**: permissão revogável concedida a uma classe de ator.
- **Lease**: reserva temporária de um recurso ou tarefa, com expiração e
  manutenção.
- **Mesh**: mensagens entre pets; o destinatário admite com os seus próprios
  grants ([PET-MESH-CONTRACT.md](pets/PET-MESH-CONTRACT.md)).
- **Molde (template)**: definição da fábrica a partir da qual se instancia um pet.
- **Recibo**: prova durável de um efeito e do seu critério de verificação.
- **Reconciliação**: tratamento de um efeito incerto sem o repetir às cegas.

## 11. Contratos normativos

[PET-RULES.md](pets/PET-RULES.md) · [PET-CAPABILITIES-CONTRACT.md](pets/PET-CAPABILITIES-CONTRACT.md) ·
[PET-MESH-CONTRACT.md](pets/PET-MESH-CONTRACT.md) · [PET-SYSTEM-ACCESS-CONTRACT.md](pets/PET-SYSTEM-ACCESS-CONTRACT.md) ·
[PET-DETERMINISTIC-RUNTIME.md](pets/PET-DETERMINISTIC-RUNTIME.md) · [PET-INFERENCE-BINDING.md](pets/PET-INFERENCE-BINDING.md) ·
[PET-FACTORY.md](pets/PET-FACTORY.md) · [SYSTEM-GUARDIAN-ARCHITECTURE.md](pets/SYSTEM-GUARDIAN-ARCHITECTURE.md).
