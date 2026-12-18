# Loop do servidor escondido — design

## Por quê
Hoje um servidor precisa de `while running { receive {...} }` ou de uma chamada
recursiva de cauda (`counter(n + k);`) escrita à mão em toda cláusula. Queremos
que a linguagem repita o `receive`, para que o programador escreva só o que
fazer com cada mensagem (como os handlers da `spawned`).

## Objetivos / não-objetivos
- Objetivo: declarar um servidor sem `while` e sem recursão explícita.
- Objetivo: estado mutável que persiste entre mensagens.
- Não-objetivo: remover `process` + `while` ou a recursão de cauda (continuam válidos).
- Não-objetivo: geração de código (TAC/RISC-V).

## Abordagens consideradas
- **A — estado mutável (escolhida pelo Bernardo):** parâmetros e variáveis
  locais são o estado; a linguagem volta ao `receive` depois de cada cláusula.
- B — cada cláusula define o próximo estado (`next(...)`): mais funcional, mas
  exige escrever `next` sempre que o estado muda, perto da recursão manual que
  queremos evitar.

## Sintaxe
```c
server counter(int n) {
    int total = 0;                     // opcional: inicialização, roda uma vez
    inc(int k)    => { n = n + k; total = total + 1; }
    get(pid from) => { send from ! value(n); }
    stop()        => { exit; }
}
```
- `server nome(params) { statements* cláusulas+ }`. Os statements de
  inicialização (declarações, prints etc.) vêm antes das cláusulas e rodam uma
  única vez. As cláusulas têm a mesma forma das do `receive`.
- `spawn counter(0)` funciona igual a um `process`.
- `exit;` encerra o servidor. **Decisão minha:** usar `exit` e não `stop`, porque
  `stop` já é tag de mensagem nas fixtures (`send c ! stop()`), e reservar a
  palavra quebraria esses programas.

## Semântica
- O runtime executa as declarações, depois repete: espera uma mensagem que case
  com alguma cláusula, executa a cláusula no **mesmo ambiente** (as mudanças
  em `n` e `total` persistem) e volta a esperar.
- `exit;` termina o processo normalmente. Fora do corpo de uma cláusula de
  `server`, é erro de tipo.
- `return` dentro de um `server` é erro de tipo. Chamar o próprio servidor na
  cauda também (não faz sentido aqui).
- A detecção de deadlock/quiescência continua a mesma: um servidor esperando
  mensagem conta como `Waiting`.

## Onde mexe (decisões minhas, o builder pode ajustar)
- `src/parser/identifiers.rs`: reservar `exit` (e `sender`, do remetente
  implícito). **Ajuste na implementação:** `server` *não* é reservada, porque
  só inicia uma declaração de topo e há testes com um processo chamado `server`.
- `src/parser/processes.rs`: `server_decl`, que reaproveita o parser de cláusulas do `receive`.
- `src/ir/ast.rs`: `ProcessDecl` ganha um `kind` (`Process` | `Server`), e
  `Statement::Exit`. O corpo de um servidor é guardado como
  `Block([declarações..., Receive { cláusulas }])`.
- `src/semantic/type_checker.rs`: checar o servidor como processo e validar o
  uso de `exit` e `return`.
- `src/interpreter/exec_stmt.rs`: `Flow::Exit`.
- `src/interpreter/runtime.rs` (`run_process`): para `Server`, roda as
  declarações uma vez e depois executa o `Receive` em laço no mesmo ambiente,
  até chegar um `Flow::Exit`.

## Testes e docs
- Fixture `tests/fixtures/actor_counter_server.minic` (o counter no formato
  novo) + caso em `tests/cli/actors.test` com a mesma saída do counter atual.
- Parser: `tests/parser_actors.rs`. Type checker: `exit` fora de servidor,
  `return` em servidor, cláusula com tipos errados. Interpretador:
  `tests/interpreter_actors.rs`.
- Docs: `docs/01-language.md`, `docs/05-type-checker.md`, `docs/06-interpreter.md`.

## Implementado junto: remetente implícito
`sender` (tipo `pid`) dentro de qualquer cláusula de `receive`/`server`;
`RtMessage.from` é preenchido pelo `send`. Fora de cláusula é erro de tipo.

## Deixado para o builder
- Nomes internos e a mensagem exata dos erros.
- Se o código do `receive` é extraído para uma função compartilhada ou chamado direto.

## Revisão (2026-12-18): sem a palavra `server`

Depois da revisão com o Bernardo, a palavra `server` saiu. O pedido do
professor era que o laço fosse abstraído "quando declaramos um processo", então
o próprio `process` decide pelo formato do corpo:

- corpo com cláusulas direto (`process counter(int n) { init* cláusula+ }`) →
  `ProcessKind::Loop`: a linguagem repete o `receive` até `exit;`;
- qualquer outro corpo → `ProcessKind::Once`: roda uma vez, como antes.

Internamente nada mudou além dos nomes: `server_decl` virou parte de
`process_decl`, `run_server` virou `run_loop`, `check_server_body` virou
`check_loop_body`. As seções acima descrevem a primeira versão, com `server`.

## Revisão 2 (2026-12-18): recursão de cauda removida

Com o laço escondido, a recursão de cauda ficou redundante e saiu da
linguagem: `Statement::Recur`, `Flow::Recur` e `check_tail_recursion` foram
removidos, e um processo que chama a si mesmo recebe o erro comum de chamar
processo como função ("use spawn"). O `ProcessKind::Once` passa a rodar o
corpo uma única vez.

