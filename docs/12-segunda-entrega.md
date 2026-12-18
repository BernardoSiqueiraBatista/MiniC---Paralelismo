# 10 — Segunda entrega: divisão de tarefas

Este documento lista o que falta para refinar a segunda entrega (type checker
e interpretador do projeto de paralelismo com actors) e, para cada pessoa,
quais partes do código ela vai mexer. **Geração de código (TAC/RISC-V) não
faz parte desta entrega**: entra só como pesquisa.

Peso: Bernardo 2x, Danilo x, Ton x.

---

## Contexto: o que já existe

| Etapa | Onde | Estado |
|-------|------|--------|
| Parser (`process`, `spawn`, `send`, `receive`, `self`) | `src/parser/` | Pronto |
| Type checker (tipo `Process`, tabela global de mensagens) | `src/semantic/type_checker.rs` | Pronto |
| Runtime (uma thread do SO por processo, mailbox + `Condvar`, detecção de deadlock) | `src/interpreter/runtime.rs` | Pronto |
| Recursão de cauda (`Statement::Recur` / `Flow::Recur`) | commit `936a8fd` | Removida nesta entrega: o laço escondido a substituiu |
| TAC | `src/ir/tac.rs`, `src/codegen/tac_code_gen.rs` | Só funções simples |

### Decisão sobre o runtime (proposta)

- **Tokio:** não compensa agora. Exigiria reescrever `exec_stmt` e
  `eval_expr` em `async`, e o ganho (centenas de milhares de tasks leves) não
  aparece nos nossos programas.
- **spawned (LambdaClass):** usar como referência de design, não como
  dependência. As mensagens dela são structs Rust tipadas por macro e o
  despacho é por tipo, enquanto a MiniC tem valores dinâmicos e `receive`
  seletivo por tag. As ideias que trazemos: loop escondido, remetente
  implícito e ciclo de vida.
- O benchmark do Danilo confirma ou derruba essa proposta.

Referência: <https://blog.lambdaclass.com/introducing-spawned-erlang-style-actors-for-rust/>

---

## Bernardo (2x): features de linguagem e integração

### 1. Remetente implícito em toda mensagem

**Objetivo:** toda mensagem carrega o pid de quem enviou. Dentro de uma
cláusula de `receive`, o processo consegue esse pid sem precisar passar
`pid from` como argumento (funciona como o `self`, mas para o remetente).

| Etapa | Arquivo | O que mexer |
|-------|---------|-------------|
| Parser | `src/parser/identifiers.rs` | Adicionar a nova palavra reservada à lista de reservadas |
| Parser | `src/parser/expressions.rs` | Novo parser ao lado do de `self` (`Expr::SelfPid`) |
| AST | `src/ir/ast.rs` | Nova variante em `Expr` (ao lado de `SelfPid`) |
| Type checker | `src/semantic/type_checker.rs` | Tipo `Type::Pid`; só é válido dentro do corpo de uma cláusula de `receive` (tratar em `Statement::Receive` e na checagem de expressões) |
| Runtime | `src/interpreter/runtime.rs` | `RtMessage` ganha o campo do remetente; `receive` passa a devolvê-lo |
| Interpretador | `src/interpreter/exec_stmt.rs` | `Statement::Send` preenche o remetente com `ctx.pid`; `Statement::Receive` disponibiliza o remetente no corpo da cláusula |
| Interpretador | `src/interpreter/eval_expr.rs` | Avaliar a nova expressão |

**Testes:** `tests/parser_actors.rs`, `tests/type_checker_actors.rs`
(uso fora de `receive` deve ser rejeitado), `tests/interpreter_actors.rs`,
uma fixture nova em `tests/fixtures/` e um caso em `tests/cli/actors.test`.

**Docs:** `docs/01-language.md`, `docs/05-type-checker.md`, `docs/06-interpreter.md`.

### 2. Loop do servidor escondido pela linguagem

**Objetivo:** declarar um processo servidor sem `while running` e sem a
chamada recursiva explícita; a linguagem repete o `receive` (como a spawned
faz com os handlers). Opcional: se o prazo apertar, a recursão de cauda já
resolve o "fugir do while running".

| Etapa | Arquivo | O que mexer |
|-------|---------|-------------|
| Parser | `src/parser/processes.rs` | Forma nova de declaração (sintaxe a definir) |
| AST | `src/ir/ast.rs` | Marcar o processo como servidor, ou desaçucarar para a forma com `Recur` |
| Type checker | `src/semantic/type_checker.rs` | Como o estado muda entre mensagens; como o servidor encerra; reaproveitar `check_tail_recursion` |
| Interpretador | `src/interpreter/runtime.rs` (`run_process`) | Reaproveitar o laço que já trata `Flow::Recur` |

**Testes:** reescrever o `counter` no formato novo (fixture + CLI) e casos de
erro no type checker.

### 3. Integração da entrega

- Revisar os PRs do Danilo e do Ton.
- Atualizar `docs/02-pipeline.md` e este documento com o que mudou.
- Abrir o PR da entrega.

---

## Danilo (x): runtime e paralelismo

### 1. Comparação de runtimes

Comparar o runtime atual (`std::thread`), a `spawned` no modo threads e o
Tokio, com o mesmo programa de teste. Pode ser um protótipo fora do `src/`
(por exemplo, um `examples/` ou um crate separado) para não mexer no runtime
principal.

### 2. Garantir e medir o paralelismo

| Onde | O que fazer |
|------|-------------|
| `tests/fixtures/` | Programa CPU-bound com N processos trabalhando ao mesmo tempo |
| `src/interpreter/runtime.rs` | Medir a disputa pelo `Mutex<State>` global (todas as mailboxes ficam nele). Se pesar, avaliar lock por mailbox. |
| `tests/interpreter_actors.rs` | Teste que mostra execução paralela (tempo com N processos menor que N vezes o tempo de um) |

### 3. Documento de decisão

Uma seção nova em `docs/06-interpreter.md` (ou arquivo próprio) com a tabela
de tempos e a decisão: manter o runtime ou trocar.

---

## Ton (x): testes de comunicação e pesquisa RISC-V

### 1. Dois processos conversando

| Onde | O que fazer |
|------|-------------|
| `tests/fixtures/` | Programa com dois processos diferentes trocando mensagens (base: `actor_pingpong.minic`) |
| `tests/fixtures/` | Duas instâncias do **mesmo** processo conversando entre si |
| `tests/cli/actors.test` | Casos `--run` com a saída esperada (só onde a ordem for determinística) |
| `tests/interpreter_actors.rs` | Testes equivalentes no nível do interpretador |

Quando o remetente implícito do Bernardo entrar, adaptar um desses programas
para usá-lo.

### 2. Pesquisa: instruções RISC-V alvo da MiniC

Documento (por exemplo `docs/11-riscv.md`) com uma tabela
"construção da MiniC → instruções RISC-V". Ponto de partida:

| Categoria | Onde procurar |
|-----------|---------------|
| Aritmética, comparação, desvios, `lw`/`sw`, `jal`/`jalr` | Base RV32I / RV64I |
| `*` e `/` | Extensão M |
| Mailboxes dos actors (`lr`/`sc`, `amoswap`, `fence`) | Extensão A |
| E/S (`print`, `readInt`) | `ecall` |

Relacionar cada linha com as instruções de `src/ir/tac.rs`.

---

## Checklist da entrega

- [x] Remetente implícito (Bernardo): `sender`, fixtures `actor_counter_server.minic` e `actor_pingpong_sender.minic`
- [x] Loop do servidor escondido (Bernardo): um `process` cujo corpo é uma lista de cláusulas (`process nome(params) { init* cláusulas+ }`) repete o `receive` sozinho; `exit;` encerra. Design em `docs/superpowers/specs/2026-12-18-server-loop-design.md`
- [x] Benchmark de paralelismo e decisão do runtime (Danilo): `bench/`, `docs/10-runtime-benchmarks.md`, decisão de manter `std::thread`
- [x] Programas com dois spawns + testes CLI: `actor_pingpong_pairs`, `actor_peers`, `actor_pingpong_loop` (feitos pelo Danilo, depois reescritos como processos com laço); `actor_pingpong_sender` usa o remetente implícito
- [x] Pesquisa RISC-V: `docs/11-riscv.md` (feita pelo Danilo)
- [x] Docs atualizados: `01-language`, `02-pipeline`, `05-type-checker`, `06-interpreter`
- [ ] PR da entrega aberto (Bernardo)

Fora do escopo: `tests/tac_gen.rs::test_if_else_with_relational_condition` falha no código-base de TAC, que o projeto não pede; já falhava antes desta entrega.

## O que mudou em relação ao plano

- **Sem a palavra `server`.** O laço escondido ficou na própria declaração: um
  `process` cujo corpo é uma lista de cláusulas repete o `receive` sozinho, e
  `exit;` encerra. Um `process` com corpo normal roda uma vez.
- **Recursão de cauda removida.** Com o laço no runtime, chamar o próprio
  processo (`counter(n + k);`) deixou de ter função e agora é erro de tipo
  ("use spawn"). Saíram `Statement::Recur`, `Flow::Recur` e
  `check_tail_recursion`; as fixtures que usavam recursão foram reescritas no
  formato novo, com a mesma saída (`actor_counter_recursive` saiu, por
  repetir `actor_counter_server`).
- **TAC e RISC-V** ficaram fora da apresentação: o projeto não pede geração
  de código. A pesquisa continua em `docs/11-riscv.md`.

