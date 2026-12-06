# Validação do percurso de referência F1/F2

O percurso usa o runtime, o store, a autoridade e os testes originais. Uma
fixture não é aceitação instalada. A matriz em `../status/adapters.json` é gerada
de testes efetivamente executados com `windows/scripts/provider-parity.mjs`;
`not_run` nunca equivale a capacidade suportada.

Para os quatro pets com AI (Codex, agy, Copilot e Ollama), a sonda em
`../../windows/spikes/acp-probe/README.md` distingue catálogo, resposta real,
pedido de permissão retirado e cancelamento confirmado pelo protocolo. São
provas diretas dos providers: não promovem a matriz de fixtures nem substituem
o percurso pelo adaptador/UI do Coucou. Catálogo vazio no endpoint Ollama é um
bloqueio desse endpoint, não prova de ausência de ficheiros nem autorização para
descarregar modelos. O teste de um GGUF existente num servidor temporário também
não prova que o serviço global ou o pet tenham acesso ao modelo.

Para ACP, `allow_always`/`reject_always` deixam a persistência ao agente e não
provam âmbito de sessão. Aceitar uma opção limitada à sessão exige semântica
nativa explícita, identidade, expiração e revogação verificadas; nunca inferir
isso do rótulo nem selecionar um modo permissivo automaticamente. A migração
segue os gates da [ADR-0009](../adr/0009-acp-reuse-boundary.md).

## Execução no ambiente nativo

Carregar primeiro o ambiente de projeto fixado em `AGENTS.md`/`STORAGE.md`, sem
instalar dependências globais. Listar os casos não executa código do runtime:

```sh
python3 linux/test-m4-reference.py --list
```

Com o SDK/target/lock de compatibilidade do checkout canónico:

```sh
python3 linux/test-m4-reference.py \
  --sdk-id ID_DO_SDK \
  --target "$CARGO_TARGET_DIR" \
  --compatibility-lock CAMINHO_DO_LOCK
```

O runner passa cada filtro existente por `storage-governance build-run`, com
`--offline --locked`. Reutiliza chat local, protocolo nativo Ollama,
recuperação de planeamento financiado, peer/memória entre processos e fechos
Stop/ACK incertos. Uma fase falhada ou um filtro que execute zero testes impede
um recibo verde e para as fases seguintes. Os logs e o recibo ficam numa pasta
privada nova do projeto; nenhum perfil pessoal é restaurado.

`--mode native-crash` executa separadamente o supervisor SIGKILL original,
com PipeWire/Pulse e workers privados, nos pontos `beforeDispatch`, `commitSent`
e `afterDispatch`. O helper é o existente, não um modelo novo da máquina de
estados. Não equivale a fechar a janela pública ou reiniciar o computador.

## Aceitação da candidata

Depois das fixtures, recolher prova na RPM candidata instalada: identidade e
contexto corretos, janela fechada, reinício da app e do PC, consumo/reservas
preservados, Pause/Cancel, efeito confirmado não repetido e efeito incerto
reconciliado. Registar versão/hash, commit ou manifesto exato, plataforma,
âmbito e limitações no recibo da entrega. Copilot real só com autorização de
quota. Nenhum destes scripts instala uma RPM, ativa grants ou fecha issues.
