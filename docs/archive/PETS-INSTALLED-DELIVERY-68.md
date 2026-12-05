# Proposta de entrega Coucou .68 — 22/11/2026

O RPM `0.5.1-mochi.68` tem SHA-256
`8046e48a24f6f944994d7b27e10e44dbcc6eebf94b7209849e45664a433b3a1c`.
O executável empacotado tem SHA-256
`55721255676b37d9e71b14618f592738032ff215964aaab9947ebfcbfa79c762`.
O prefixo privado passou o instalador restrito e os percursos nativos
de anexos, decisões, código, diffs, voz virtual e regras 6/7.
[RPM privado](../.build/release-checkpoints/Coucou-0.5.1-mochi.68-native-8046e48a24f6f944.rpm) ·
[Validação técnica](../PETS-VALIDATION.md#rpm68-paridade-2211).

O launcher da conta aponta para a .63 e os hashes do launcher,
executável e recibo coincidem com a última observação. O launcher
versionado pelo sysworkspace aponta para a .62. A troca de versão
foi preparada no projeto e passou a verificação de sintaxe.
[Observação e âmbito](../../.build/consolidated-parity-68-20261122/INSTALL-SCOPE-BASELINE.json).

Se o proprietário autorizar este artefacto e este âmbito, a entrega
encerra normalmente a aplicação, cria uma cópia Coucou específica
e verifica-a com ambos os leitores. O instalador restrito publica
o prefixo .68 e o gestor HOME altera só `.local/bin/coucou` com
backup transacional. A entrega preserva os prefixos .44, .62 e .63,
os dados, as preferências, as credenciais e os modelos. O registo
Coucou no sysworkspace seria focado e assinado, com os hooks ativos.

A verificação instalada limita-se à identidade do executável,
arranque e leitura na interface, com zero inferência de teste
real ou paga e zero quota Copilot/GitHub. A reversão do launcher
repõe a seleção .63. Um restauro de dados é uma decisão própria
que exige verificar a cópia e preservar os dados posteriores.

A instalação .63 continua selecionada. A aceitação humana e de
hardware permanece aberta. O corte de permissão em Xvfb persiste
na .68. O ensaio XWayland isolado falhou no arranque do servidor.
O PR e a publicação do fork continuam em pausa.
