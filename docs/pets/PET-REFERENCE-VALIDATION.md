# Validação do percurso de referência F1/F2

O percurso usa o runtime, o store, a autoridade e os testes originais. Uma
fixture não é aceitação instalada. A matriz em `../status/adapters.json` é gerada
de testes efetivamente executados com `windows/scripts/provider-parity.mjs`;
`not_run` nunca equivale a capacidade suportada.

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

## Cartões e âmbito da autorização

Os cartões de chat apresentam apenas as escolhas nativas capturadas para o
pedido. Uma autorização Codex `acceptForSession` tem âmbito de sessão;
`allow_always`/`reject_always` de ACP são decisões memorizadas pelo agente,
não uma autorização limitada à sessão. As escolhas são apresentadas
individualmente, com o âmbito nativo; quando não há autorização de sessão ou
memorização anunciada, o cartão explicita a ausência sem criar uma opção.

O cartão da ilha proveniente do hook é outro percurso: o relay transporta
apenas autorização ou recusa pontual. O botão indica «Allow once» e permite
responder no terminal em todos os agentes desse percurso. A passagem ao
terminal não autoriza nada, conserva o pedido exato e bloqueia cliques
concorrentes. Uma falha de confirmação mantém o cartão e apresenta o erro,
sem afetar um pedido que o tenha substituído.

Uma fixture no browser e os testes dos construtores reais verificam
apresentação/encaminhamento, não a candidata Tauri. A opção de sessão no hook
continua dependente de um protocolo nativo que a transporte ou de grants
explícitos com identidade, âmbito, expiração e revogação. Não há conversão
de `allow_once` em decisão persistente nem aprovação global; efeitos
destrutivos/externos conservam a sua aprovação explícita.
