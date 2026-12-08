# Arranque diferido no runtime comum

Integrado localmente e validado nativamente em privado —09/11/2026, dependência parcial de AUTO-02. O dispatcher atual já conserva uma intenção assinada de arrancar quando houver recurso. Esta unidade acrescenta `notBeforeAt` absoluto UTC à revisão nativa de uma resposta local finita e ao caminho comum de autoridade/lease/efeito. É uma dependência das ocorrências, sem novo scheduler ou saldo.

ExecutionStart2 e Goal66 distinguem o contrato; a ausência do campo conserva o formato1. O hash assinado da admissão existente inclui a hora exata. A espera não adquire recurso físico nem pede carregamento ou inferência. A data não renova consentimento, orçamento ou prazo; mudanças de dados/destino e revogação continuam a bloquear uso. Retoma mantém a data original.

A varredura de execução pedida avança o cursor ao selecionar cada lote. Se
um objetivo aguardar o estado do sujeito, estiver fora da hora ou falhar uma
releitura transitória, o lote seguinte chega aos objetivos posteriores. A
espera por recurso respeita a ordem dos pedidos que partilham o fornecedor ou
o recurso físico. O trabalho interativo pode ultrapassar no máximo três vezes
cada cabeça de fila afetada. Uma ultrapassagem que cruza as duas filas conta
uma vez por cabeça distinta. A admissão e a reserva do efeito continuam a
exigir a autoridade original.

Quando a ocorrência assinada precisa de uma sondagem antes da admissão, a
espera conserva o lugar na fila entre rondas, com a mesma concessão e prazo.
A manutenção só atualiza a presença na fila. O scheduler volta a validar a
ocorrência antes de iniciar a sondagem e mantém o recurso enquanto houver IO.

Uma data passada significa que a barreira temporal já está satisfeita e exige a mesma aprovação; uma data igual ou posterior ao prazo é recusada. A interface deve apresentar UTC exato, sem confundir fuso da sessão com o contrato.

Este é um objetivo de uma execução. Regras, concessões próprias de dados futuros, ocorrências únicas, IANA/DST, skip/coalesce/decisão e notificações deduplicadas continuam a fazer parte do objetivo integral. Não se reutiliza consentimento manual para recorrência. O backend comum tem de estar disponível; não se ativa um serviço do anfitrião. [Contrato e aceitação](../../.build/pet-goal-execution-next-r1/scheduled-goal-start/CONTRACT.json).


## Composição e prova

Source2/1281 ficheiros, binário privado [build46](../../.build/pet-goal-execution-next-r1/host-native-development-20261107/build46/BUILD-RESULT.json), distinto do pacote normal44 e da instalação normal43. A interface mostra a hora UTC tanto na aprovação inicial como na confirmação original retida. Revisão, autoridade e orçamento vinculam o mesmo campo; o utilizador não pode substituí-lo na confirmação.

O filtro Rust de execução finita valida antecipação/tampering/Stop, persistência e formato antigo; os testes web e TypeScript validam a ponte, a correspondência da revisão e a hora visível. Na janela nativa, a tentativa antecipada não obteve lease/recurso, reiniciar manteve o registo em fila e a única chamada ao fornecedor sintético chegou depois da hora original, com a vista de tarefas fechada. Os critérios livres ficaram por verificar; a resposta não terminou falsamente o objetivo.

Backup/restauro inativo preservaram todos os bytes; a ativação sem grants conservou hora, orçamento e contabilidade como histórico. A revisão de configuração do leitor anterior44 pode aceitar uma ativação sem grants, porque não concede execução; a leitura nativa desse Goal66 é recusada sem o destruir. O leitor atual não apresenta o consumo posterior desconhecido como zero nem disponibiliza continuação. Um único recibo de importação de rascunho legado vazio foi acrescentado no arranque atual; os registos anteriores mantiveram-se. [Manifesto de prova e correções de QA](../../.build/pet-goal-execution-next-r1/scheduled-goal-start/VERIFIED.json).

Não foram feitas chamadas reais/pagas nem alterada a instalação ou o anfitrião. A prova não cobre regras recorrentes, dados futuros de uma regra, IANA/DST, arranque com backend indisponível, áudio real ou aceitação humana.
