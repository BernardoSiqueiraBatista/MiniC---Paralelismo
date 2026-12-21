# MiniC Paralelismo — Segunda entrega

Bernardo · Ton · Danilo

Roteiro para apresentar, em três partes:

1. **Como a MiniC roda por baixo, agora:** threads, `Mutex`, `Condvar`, o correio (`rt`), o crachá (`ctx`) e como o `sender` passa de um processo para o outro.
2. **As mudanças da entrega:** antes → agora, com o código que faz o trabalho.
3. **O type checker:** seção final com os tipos, as funções e as regras.

## Quem apresenta

Divisão do tempo: **Bernardo 40%, Ton 40%, Danilo 20%** (cerca de 26 minutos). O Ton fica com as partes de mais código: parser, type checker, interpretador e runtime.

| Ordem | Slides | Quem | Tempo | Assunto | Seções deste arquivo |
|---|---|---|---|---|---|
| 1 | 1–5 | **Bernardo** | 6 min | Capa, o que a revisão pediu, antes e agora do `while running`, o `sender` visto pelo programador | Início, 8 e 9 |
| 2 | 6–7 | **Bernardo** | 2 min | O counter de exemplo e o léxico | O programa que vamos seguir |
| 3 | 8–14 | **Ton** | 10 min | Por baixo dos panos: parser, type checker, runtime (threads, `Mutex`, `Condvar`), o laço por dentro (`run_loop`), como o `sender` viaja (`ctx.pid`), erros de tipo e o passo a passo | Parte 1 (1 a 7), runtime da seção 8 e Parte 3 (14) |
| 4 | 15 | **Bernardo** | 2 min | Demo ao vivo | 13 |
| 5 | 16–20 | **Danilo** | 5 min | Dois processos conversando, paralelismo medido, Tokio × `spawned`, decisão | 10, 11 e 12 |
| 6 | 21 | **Bernardo** | 1 min | Fechamento | 13 |

Totais: Bernardo cerca de 11 min, Ton cerca de 10 min, Danilo cerca de 5 min.

---

## O que a revisão pediu *(Bernardo)*

| Pedido | O que fizemos | Quem |
|---|---|---|
| Fugir do `while running` | Um `process` só de cláusulas repete o `receive` sozinho | Bernardo |
| Remetente em toda mensagem | `sender`: o pid de quem enviou, implícito | Bernardo |
| Dois spawns conversando | Ping-pong entre processos diferentes e entre instâncias do mesmo | Danilo |
| Garantir o paralelismo | Benchmark: 3,58x com 4 processos | Danilo |
| Threads do Rust ou biblioteca de actors | `std::thread` × `spawned` × Tokio medidos: manter `std::thread` | Danilo |

Geração de código ficou fora, como combinado.

## O programa que vamos seguir *(Bernardo)*

```c
process counter(int n) {
    inc(int k) => { n = n + k; }
    get()      => { send sender ! value(n); }
    stop()     => { exit; }
}

void main() {
    pid c = spawn counter(0);
    send c ! inc(5);
    send c ! inc(2);
    send c ! get();
    receive {
        value(int v) => { print(v); }   // imprime 7
    }
    send c ! stop();
}
```

```bash
cargo run -- --run tests/fixtures/actor_counter_server.minic
7
```

---

# Parte 1 — Como a MiniC roda por baixo *(Ton)*

## 1. Cada processo é uma thread do sistema operacional

```rust
// src/interpreter/runtime.rs, Runtime::spawn (resumido)
let pid = st.next_pid;                        // reserva o próximo pid (main = 0)
st.next_pid += 1;
st.procs.insert(pid, ProcEntry {
    status: Status::Running,
    mailbox: VecDeque::new(),                 // fila de mensagens vazia
    cond: Arc::new(Condvar::new()),           // onde a thread vai dormir
});
thread::Builder::new()
    .stack_size(8 * 1024 * 1024)              // 8 MiB de pilha
    .spawn(move || run_process(rt, pid, decl, args));
```

- `spawn counter(0)` cria uma **thread de verdade** do sistema operacional.
- O SO distribui as threads pelos núcleos: dois processos podem rodar **ao mesmo tempo** em núcleos diferentes.
- Cada processo tem as **próprias variáveis**. Nada é compartilhado entre processos; a única troca é por mensagem.
- O `main` também é um processo: o pid 0.

## 2. O correio central: o `Runtime` (`rt`)

Existe **um único** `Runtime` durante o programa inteiro. Ele guarda a fila de cada processo.

```rust
// src/interpreter/runtime.rs
pub struct Runtime {
    state: Mutex<State>,          // tudo o que muda, atrás de um cadeado
    done_cond: Condvar,           // avisa o main quando todos terminaram
    pub program: CheckedProgram,  // o programa, para o spawn achar os processos
}

struct State {
    procs: HashMap<Pid, ProcEntry>,   // pid → dados do processo
    next_pid: Pid,                    // próximo pid livre
    alive: usize,                     // processos vivos
    waiting: usize,                   // processos dormindo num receive
    // ...
}

struct ProcEntry {
    status: Status,                   // Running, Waiting(tags) ou Finished
    mailbox: VecDeque<RtMessage>,     // a fila de mensagens
    cond: Arc<Condvar>,               // onde a thread dorme
    // ...
}
```

Pense no `Runtime` como **o correio**: uma caixa postal (`mailbox`) por processo, uma lista de quem está esperando carta (`status`) e um jeito de acordar quem espera (`cond`).

## 3. O `Mutex`: o cadeado do correio

### O problema

Cada processo é uma thread, e várias threads mexem nas filas **ao mesmo tempo**. Exemplo: o `main` põe `inc(5)` na fila do counter no exato momento em que o counter tira `get()` dessa mesma fila. Uma `VecDeque` não foi feita para ser alterada por duas threads de uma vez: os ponteiros internos podem ficar inconsistentes, uma mensagem pode sumir ou o programa pode quebrar. Isso se chama **condição de corrida** (*race condition*).

### A solução: um cadeado na porta

Pense na sala do correio com **um cadeado na porta**:

- só **uma thread por vez** entra na sala;
- para mexer em qualquer fila (ler, tirar ou pôr mensagem), a thread **tranca o cadeado** primeiro;
- quem chega com o cadeado fechado **espera na porta** até ele abrir;
- quando termina, a thread **abre o cadeado** e a próxima entra.

Isso é o `Mutex` (*mutual exclusion*, exclusão mútua). No runtime, **tudo** o que muda (as filas, os status, os contadores) fica dentro de um único `Mutex`:

```rust
// src/interpreter/runtime.rs
pub struct Runtime {
    state: Mutex<State>,             // o State inteiro fica atrás do cadeado
    // ...
}

fn lock_state(&self) -> MutexGuard<'_, State> {
    self.state.lock().unwrap()       // tranca e devolve o "guard" (a chave)
}
```

### Trancar e abrir: o `guard`

```rust
let mut guard = self.lock_state();   // 1. tranca: se outra thread está com a chave, espera aqui
entry.mailbox.push_back(msg);        // 2. mexe nas filas: só esta thread está na sala
drop(guard);                         // 3. abre: a próxima thread entra
```

`lock()` devolve um **`MutexGuard`**, o `guard`. Ele é **a chave na mão**:

- enquanto o `guard` existe, o cadeado está fechado e só esta thread mexe no `State`;
- quando o `guard` deixa de existir, o cadeado abre **sozinho**. Isso acontece de dois jeitos: com `drop(guard)`, que abre na hora, ou quando a função termina (num `return`, por exemplo), porque o Rust descarta o `guard` no fim do escopo.

| Conceito | O que é |
|---|---|
| `Mutex<State>` | O `State` só pode ser acessado por quem tem a chave. O Rust **não compila** um acesso sem passar pelo `Mutex`. |
| `lock()` | Pede a chave. Se outra thread está com ela, esta thread **espera** na porta. |
| `MutexGuard` (o `guard`) | A chave em mãos. Enquanto ele existe, só esta thread mexe no `State`. |
| `drop(guard)` | Devolve a chave agora. Sem ele, o Rust devolve sozinho no fim do bloco. |

Por isso, no `receive`, o `return Ok((idx, msg))` também abre o cadeado: o `guard` sai de escopo e é descartado.

### Um cadeado só, para todos

É **um cadeado para todos os processos** (lock global), e não um por fila. A vantagem: com o cadeado fechado, o runtime vê o estado de **todos** os processos de uma vez, e por isso consegue contar com exatidão quantos estão vivos e quantos estão dormindo. É assim que ele detecta deadlock (seção 7).

O custo, medido pelo Danilo: com muitos processos trocando mensagens, eles fazem fila pelo cadeado. Com 16 pares de ping-pong, 64% das tentativas encontram o cadeado ocupado. Em programas que só calculam, isso não pesa, porque o processo só toca no cadeado para mandar ou receber. A evolução seria um cadeado por fila, que no protótipo deu até 24 vezes mais vazão, mas exigiria refazer a detecção de deadlock.

**Importante:** o `Mutex` **não** faz ninguém dormir esperando mensagem. Ele só protege os dados. Quem faz a thread dormir e acordar é o `Condvar`, a seguir.

## 4. O `Condvar`: dormir e acordar sem gastar CPU

Um processo que chega num `receive` sem mensagem **não** fica girando num laço perguntando "chegou? chegou?" (isso seria *busy-wait* e gastaria 100% de um núcleo). Ele **dorme**, e quem manda a mensagem o acorda. Quem faz isso é o `Condvar` (*condition variable*, variável de condição). Cada processo tem o **seu**.

### No `receive`: olhar a fila e, se não tem, dormir

```rust
// src/interpreter/runtime.rs, Runtime::receive (resumido)
let mut guard = self.lock_state();              // 1. tranca o cadeado
loop {
    if let Some(pos) = entry.mailbox.iter().position(|m| tags.contains(&m.tag)) {
        let msg = entry.mailbox.remove(pos).unwrap();
        return Ok((idx, msg));                  // 2. achou: sai, e o guard abre o cadeado
    }
    entry.status = Status::Waiting(tags);       // 3. anota "estou esperando estas tags"
    st.waiting += 1;
    // (aqui entra a checagem de deadlock da seção 7)
    guard = my_cond.wait(guard).unwrap();       // 4. abre o cadeado e dorme
}                                               // 5. acordou com o cadeado de volta: olha a fila de novo
```

O passo 4 é o principal. O `wait` faz **três coisas**:

1. **abre o cadeado**, para que outras threads (por exemplo, quem vai mandar a mensagem) consigam entrar na sala;
2. **põe a thread para dormir**: o sistema operacional a tira da fila de execução, e ela usa **0% de CPU**;
3. quando alguém a acorda, **tranca o cadeado de novo** antes de retornar. Por isso a linha é `guard = ...`: ela recebe a chave de volta.

Depois de acordar, o `loop` volta ao passo 2 e olha a fila outra vez, agora com a mensagem lá.

### Por que abrir e dormir precisam ser um passo só

Imagine que fossem dois passos separados: "abro o cadeado" e depois "durmo". A mensagem poderia chegar **exatamente entre os dois**. O `send` tentaria acordar uma thread que ainda não dormiu, o aviso se perderia, e ela dormiria **para sempre** com a mensagem já na fila. Esse problema se chama *lost wake-up* (despertar perdido). O `wait` do `Condvar` existe justamente para isso: abrir o cadeado e dormir acontecem de forma atômica, e nenhum aviso se perde.

### No `send`: pôr na fila, abrir o cadeado e acordar

```rust
// src/interpreter/runtime.rs, Runtime::send (resumido)
let mut guard = self.lock_state();              // 1. tranca
entry.mailbox.push_back(msg);                   // 2. põe a mensagem no fim da fila do destino
if destino_espera_essa_tag {
    entry.status = Status::Running;             // 3. marca que ele vai acordar
    st.waiting -= 1;
}
drop(guard);                                    // 4. abre o cadeado
cond.notify_one();                              // 5. acorda só a thread do destino
```

- `notify_one()` acorda a thread que dorme no `Condvar` **daquele processo**. Como cada processo tem o seu `Condvar`, só o destinatário acorda; os outros continuam dormindo.
- Só acorda se o destino espera **aquela tag**. Uma mensagem que nenhuma cláusula atual trata fica na fila sem acordar ninguém.
- O `drop(guard)` vem **antes** do `notify_one()`. Ao acordar, a thread do destino precisa trancar o cadeado de novo; se o `send` ainda estivesse com ele, ela acordaria só para esperar na porta. Abrindo antes, ela entra direto.

### O caminho completo, com o counter

```
counter: tranca → fila vazia → marca Waiting → wait (abre e dorme)      💤 0% CPU
main:    tranca → põe get() na fila do counter → abre → notify_one
counter: acorda → tranca de novo → acha get() → return (abre) → roda a cláusula
```

| | O que faz | O que **não** faz |
|---|---|---|
| `Mutex` | Garante que só uma thread mexe nas filas por vez | Não faz ninguém dormir esperando mensagem |
| `Condvar` | Faz a thread dormir sem gastar CPU e permite acordá-la | Não protege os dados: trabalha junto com o `Mutex` |

## 5. O crachá de cada thread: o `ctx`

O código abaixo é o do repositório, completo. Os comentários em português foram acrescentados para a apresentação.

### A struct (`src/interpreter/runtime.rs`)

```rust
/// Process identifier.
pub type Pid = u64;                  // um pid é só um número inteiro sem sinal

/// Reserved PID for the initial `main` process.
pub const MAIN_PID: Pid = 0;         // o main é sempre o processo 0

/// Execution context for the currently running process.
#[derive(Clone)]                     // o crachá pode ser copiado (barato: um número e um ponteiro)
pub struct ProcCtx {
    pub pid: Pid,                    // quem sou eu
    pub rt: Arc<Runtime>,            // o correio central, o mesmo para todas as threads
}
```

| Linha | O que significa |
|---|---|
| `pub type Pid = u64;` | `Pid` é um apelido para `u64`. O pid é só um número. |
| `pub const MAIN_PID: Pid = 0;` | O `main` sempre recebe o pid 0. |
| `#[derive(Clone)]` | Permite copiar o crachá. A cópia do `Arc` não copia o runtime, só aumenta um contador. |
| `pub pid: Pid` | O número deste processo. |
| `pub rt: Arc<Runtime>` | Um ponteiro para o correio. `Arc` (*Atomically Reference Counted*) deixa várias threads apontarem para o **mesmo** objeto ao mesmo tempo e só o libera quando a última solta. |

### Onde o crachá do `main` nasce (`src/interpreter/mod.rs`)

```rust
/// Interpret a type-checked MiniC program, starting execution at `main`.
pub fn interpret(program: &CheckedProgram) -> Result<(), RuntimeError> {
    let mut env = base_env(program);                     // variáveis globais: funções e stdlib
    if env.get("main").is_none() {
        return Err(RuntimeError::new("no 'main' function found"));
    }

    let rt = Arc::new(Runtime::new(program.clone()));   // cria O correio (um só no programa todo)
    let ctx = ProcCtx {
        pid: MAIN_PID,                                   // o crachá do main: pid 0
        rt: Arc::clone(&rt),                             // aponta para o correio
    };

    let main_result = eval_call("main", vec![], &mut env, &ctx).map(|_| ());   // roda o main
    let main_err = main_result.as_ref().err().cloned();
    rt.finish(MAIN_PID, main_result);                    // avisa o correio que o main acabou

    let children_result = rt.wait_all();                 // espera todos os outros processos
    match main_err {
        Some(e) => Err(e),
        None => children_result,
    }
}
```

1. Cria o `Runtime` uma única vez e o embrulha num `Arc` para poder compartilhar.
2. Monta o crachá do `main` com `pid: 0`.
3. Roda o `main` passando o crachá (`&ctx`).
4. Quando o `main` termina, avisa o runtime (`finish`) e espera as outras threads (`wait_all`).

### Onde o crachá de cada processo nasce (`src/interpreter/runtime.rs`)

O `spawn` cria a thread nova, e a primeira coisa que ela roda é `run_process`:

```rust
fn run_process(rt: Arc<Runtime>, pid: Pid, decl: CheckedProcessDecl, args: Vec<Value>) {
    let ctx = ProcCtx {
        pid,                                       // o pid que o spawn reservou: 1, 2, ...
        rt: Arc::clone(&rt),                       // o mesmo correio do main
    };
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut env = super::base_env(&rt.program);   // variáveis próprias deste processo
        if decl.kind == ProcessKind::Loop {
            return run_loop(&decl, &mut env, &ctx, args);   // processo só de cláusulas: laço escondido
        }
        // A run-once process: bind the arguments and run the body.
        for ((name, _), val) in decl.params.iter().zip(args) {
            env.declare(name.clone(), val);
        }
        exec_stmt(&decl.body, &mut env, &ctx).map(|_| ())   // processo normal: roda uma vez
    }));
    let result = match outcome {
        Ok(res) => res,
        Err(_) => Err(RuntimeError::new("internal panic in process")),
    };
    rt.finish(pid, result);                        // avisa o correio que este processo acabou
}
```

- Cada thread monta o **seu** crachá, com o **seu** pid, mas aponta para o **mesmo** `rt`.
- Cada thread cria o **seu** `env`: por isso as variáveis de um processo não aparecem no outro.
- O `catch_unwind` garante que, se algo der muito errado dentro do processo, o runtime ainda é avisado (`finish`).

### Para onde o crachá vai

```rust
pub fn exec_stmt(stmt: &CheckedStmt, env: &mut Environment<Value>, ctx: &ProcCtx) -> ExecResult
pub fn eval_expr(expr: &CheckedExpr, env: &mut Environment<Value>, ctx: &ProcCtx) -> Result<Value, RuntimeError>
```

Toda função do interpretador recebe três coisas:

| Parâmetro | O que é |
|---|---|
| `stmt` / `expr` | O pedaço da árvore que vai ser executado. |
| `env` | As **variáveis** deste processo (`n`, `k`, `sender`…). |
| `ctx` | A **identidade** deste processo (`pid`) e o acesso ao correio (`rt`). |

É por causa do `ctx` que o `self` funciona: `Expr::SelfPid => Ok(Value::Pid(ctx.pid))`.

## 6. Como o `sender` passa de um processo para o outro

```
 main  (ctx.pid = 0)             fila do counter                 counter  (ctx.pid = 1)
 send c ! get();       ──►   RtMessage { tag: "get",     ──►     sender = 0
                                   args: [],                     send sender ! value(7);
                                   from: 0 }
```

### A mensagem (`src/interpreter/runtime.rs`)

```rust
pub struct RtMessage {
    pub tag: String,          // o nome da mensagem: "get"
    pub args: Vec<Value>,     // os valores dos argumentos: []
    /// Pid of the process that sent the message (read with `sender`).
    pub from: Pid,            // quem enviou: 0
}
```

### Passo 1: o `send` monta a mensagem e carimba o remetente (`src/interpreter/exec_stmt.rs`)

```rust
// --- Asynchronous message send ---
Statement::Send { target, message } => {
    // 1. calcula o destino: precisa ser um pid
    let to = match eval_expr(target, env, ctx)? {
        Value::Pid(p) => p,
        v => {
            return Err(RuntimeError::new(format!(
                "send target must be a pid, got: {}",
                v
            )))
        }
    };
    // 2. calcula o valor de cada argumento: inc(5) → [5]
    let arg_vals: Result<Vec<Value>, RuntimeError> = message
        .args
        .iter()
        .map(|a| eval_expr(a, env, ctx))
        .collect();
    // 3. entrega ao correio, com o remetente carimbado
    ctx.rt.send(
        to,
        RtMessage {
            tag: message.tag.clone(),
            args: arg_vals?,
            from: ctx.pid,          // ← o remetente: o pid do crachá de quem está rodando
        },
    );
    Ok(Flow::Normal)                 // o send não espera resposta: segue em frente
}
```

| Linha | O que faz |
|---|---|
| `eval_expr(target, env, ctx)?` | Calcula o destino. Em `send c ! ...`, lê a variável `c`, que vale `Pid(1)`. |
| `Value::Pid(p) => p` | Se é um pid, guarda o número. Senão, erro "send target must be a pid". |
| `.map(\|a\| eval_expr(a, env, ctx))` | Calcula cada argumento: `inc(5)` vira `[Int(5)]`. |
| `ctx.rt.send(to, ...)` | Pelo crachá, chega ao correio e pede a entrega ao processo `to`. |
| `tag: message.tag.clone()` | Copia o nome da mensagem, porque ela vai para outra thread. |
| `args: arg_vals?` | Os valores calculados. O `?` interrompe se algum argumento deu erro. |
| `from: ctx.pid` | **O remetente.** Quem executa o `send` é quem enviou. Ninguém passa nada. |
| `Ok(Flow::Normal)` | O `send` é assíncrono: não espera resposta, o processo segue. |

### Dentro do correio: `Runtime::send` (`src/interpreter/runtime.rs`)

```rust
pub fn send(&self, to: Pid, msg: RtMessage) {
    let mut guard = self.lock_state();                    // tranca o Mutex do correio
    let st = &mut *guard;
    let wake_cond = if let Some(entry) = st.procs.get_mut(&to) {   // acha o processo destino
        if matches!(entry.status, Status::Finished) {
            return;                                       // destino já terminou: descarta
        }
        let matches_wait = match &entry.status {          // ele está dormindo esperando esta tag?
            Status::Waiting(waiting_tags) => waiting_tags.iter().any(|t| t == &msg.tag),
            _ => false,
        };
        entry.mailbox.push_back(msg);                     // põe a mensagem no fim da fila
        if matches_wait {
            entry.status = Status::Running;               // marca como acordado
            st.waiting -= 1;
            Some(Arc::clone(&entry.cond))                 // guarda o Condvar dele para acordar
        } else {
            None                                          // não estava esperando: nada a acordar
        }
    } else {
        None
    };
    // Release the mutex before waking the recipient thread so it can
    // immediately acquire the lock upon waking.
    drop(guard);                                          // destranca ANTES de acordar
    if let Some(cond) = wake_cond {
        cond.notify_one();                                // acorda só o destino
    }
}
```

1. Tranca o cadeado (`lock_state`).
2. Se o destino já terminou, a mensagem é descartada em silêncio.
3. Põe a mensagem **no fim** da fila do destino (`push_back`).
4. Se o destino estava dormindo esperando essa tag, marca como `Running` e guarda o `Condvar` dele.
5. Destranca e só depois acorda o destino (`notify_one`), para que ele consiga pegar o cadeado na hora.

### Passo 2: o `receive` pega a mensagem (`Runtime::receive`, `src/interpreter/runtime.rs`)

```rust
pub fn receive(&self, me: Pid, tags: &[String]) -> Result<(usize, RtMessage), RuntimeError> {
    let mut guard = self.lock_state();                              // tranca o correio
    loop {
        let st = &mut *guard;
        let entry = st.procs.get_mut(&me).expect("current process must exist");   // a MINHA fila

        // 1. tem na fila alguma mensagem com uma das minhas tags? pega a mais antiga
        if let Some(pos) = entry.mailbox.iter().position(|m| tags.contains(&m.tag)) {
            let msg = entry.mailbox.remove(pos).unwrap();          // tira da fila
            if matches!(entry.status, Status::Waiting(_)) {
                entry.status = Status::Running;
                st.waiting -= 1;
            }
            let idx = tags.iter().position(|t| *t == msg.tag).unwrap();   // qual cláusula casou
            return Ok((idx, msg));                                  // devolve a mensagem INTEIRA, com o from
        }

        // 2. não tem: marco que estou esperando estas tags
        if !st.shutdown {
            match &mut entry.status {
                Status::Waiting(prev_tags) => { *prev_tags = tags.to_vec(); }
                Status::Running => {
                    entry.status = Status::Waiting(tags.to_vec());
                    st.waiting += 1;
                }
                Status::Finished => unreachable!("finished process cannot call receive"),
            }

            // 3. todos os vivos estão esperando? então ninguém mais vai mandar nada
            if st.waiting == st.alive {
                let waiters = trigger_shutdown(st, &self.done_cond);
                // ... (devolve deadlock se sou o main, ou encerramento silencioso se não sou)
            }
        }

        // ... (se o programa está encerrando, sai)

        // 4. durmo no MEU Condvar: solta o cadeado e espera alguém me acordar
        let my_cond = Arc::clone(&entry.cond);
        guard = my_cond.wait(guard).unwrap();
        // acordei: o loop volta ao passo 1 e procura a mensagem de novo
    }
}
```

Os dois `// ...` escondem só o tratamento de encerramento e deadlock (seção 7); o resto é o código como está.

### Passo 3: o `from` vira a variável `sender` (`src/interpreter/exec_stmt.rs`)

```rust
// --- Selective blocking receive ---
Statement::Receive { clauses } => {
    // 1. as tags que eu aceito: ["inc", "get", "stop"]
    let tags: Vec<String> = clauses.iter().map(|c| c.tag.clone()).collect();
    // 2. pede ao correio a próxima mensagem (pode dormir aqui)
    let (idx, msg) = ctx.rt.receive(ctx.pid, &tags)?;
    let arg_vals = msg.args;
    let clause = &clauses[idx];                       // a cláusula que casou
    if arg_vals.len() != clause.params.len() {
        return Err(RuntimeError::new(format!(
            "message '{}' expects {} arguments, got {}",
            clause.tag,
            clause.params.len(),
            arg_vals.len()
        )));
    }
    let outer_keys = env.names();                     // lembra o que existia antes
    // 3. liga os parâmetros da cláusula: k = 5
    for ((param_name, _), val) in clause.params.iter().zip(arg_vals) {
        env.declare(param_name.clone(), val);
    }
    // A nested receive rebinds `sender`; restore the outer one after.
    let outer_sender = env.get(SENDER_BINDING).cloned();          // guarda o sender de fora, se houver
    env.declare(SENDER_BINDING.to_string(), Value::Pid(msg.from)); // 4. sender = from da mensagem
    let res = exec_stmt(&clause.body, env, ctx);                  // 5. roda o corpo da cláusula
    env.remove_new(&outer_keys);                                  // 6. apaga k e sender
    if let Some(prev) = outer_sender {
        env.set(SENDER_BINDING, prev);                            //    devolve o sender de fora
    }
    res
}
```

| Linha | O que faz |
|---|---|
| `clauses.iter().map(\|c\| c.tag.clone())` | Lista as tags que este `receive` aceita. |
| `ctx.rt.receive(ctx.pid, &tags)?` | Pede ao correio a mensagem mais antiga da **minha** fila (`ctx.pid`) com uma dessas tags. Pode dormir. |
| `clauses[idx]` | Escolhe a cláusula que casou com a mensagem. |
| `env.declare(param_name, val)` | Cria os parâmetros da cláusula: `k = 5`. |
| `env.get(SENDER_BINDING)` | Se já existe um `sender` (receive dentro de receive), guarda para devolver depois. |
| `env.declare(SENDER_BINDING, Value::Pid(msg.from))` | **Cria `sender` com o `from` da mensagem.** |
| `exec_stmt(&clause.body, env, ctx)` | Roda o corpo da cláusula. |
| `env.remove_new(&outer_keys)` | Apaga tudo o que a cláusula criou (`k`, `sender`). |

O nome escondido é uma constante:

```rust
pub const SENDER_BINDING: &str = "sender";   // sender é palavra reservada: nunca colide com o usuário
```

### Passo 4: usar o `sender` (`src/interpreter/eval_expr.rs`)

```rust
Expr::SelfPid => Ok(Value::Pid(ctx.pid)),           // self: o pid do MEU crachá

// Bound by the enclosing `receive` clause (see `SENDER_BINDING`).
Expr::Sender => env.get(SENDER_BINDING).cloned().ok_or_else(|| {
    RuntimeError::new("sender used outside of a receive clause".to_string())
}),                                                  // sender: a variável criada no passo 3
```

- `self` vem do **crachá** (`ctx.pid`): quem eu sou.
- `sender` vem do **ambiente** (`env`): quem mandou a mensagem que estou tratando.

O `sender` é da **mensagem**, não do processo: cada mensagem tratada tem o seu.

## 7. Quando ninguém mais anda

Como tudo está atrás de um cadeado só, o runtime sabe exatamente quantos processos estão vivos e quantos estão dormindo. Se **todos** os vivos estão esperando (`waiting == alive`), ninguém mais vai mandar mensagem:

- o `main` ainda espera → **deadlock**: o programa para com erro;
- o `main` já terminou → os processos ociosos são encerrados em silêncio.

Por isso o `exit;` é opcional no counter: sem ele, o processo dorme e é encerrado quando o `main` acaba. O `exit;` serve para encerrar antes, por decisão do programa.

---

# Parte 2 — As mudanças da entrega

## 8. Fugir do `while running` *(Bernardo: antes e agora · Ton: o parser e o runtime)*

**Antes: o programador escrevia o laço**

```c
process counter(int start) {
    int n = start;
    bool running = true;                     // variável de controle
    while running {                          // laço escrito à mão
        receive {
            inc(int k) => { n = n + k; }
            stop() => { running = false; }   // desligar o laço
        }
    }
}
```

**Agora: o programador escreve só o que fazer com cada mensagem**

```c
process counter(int n) {
    inc(int k) => { n = n + k; }
    stop()     => { exit; }
}
```

**O parser: o formato do corpo decide** (`src/parser/processes.rs`, resumido)

```rust
alt((
    map(loop_body, |b| (ProcessKind::Loop, b)),       // corpo só de cláusulas → repete
    map(block_statement, |b| (ProcessKind::Once, b)), // corpo normal → roda uma vez
))
```

Não há palavra nova: é o mesmo `process`. Um worker com código normal continua rodando uma vez.

**O runtime: o `while` agora mora aqui** (`src/interpreter/runtime.rs`, `run_loop`, resumido)

```rust
for ((nome, _), valor) in decl.params.iter().zip(args) {
    env.declare(nome.clone(), valor);             // n = 0
}
let (receive, init) = seq.split_last();           // o último statement é o Receive
for st in init { exec_stmt(st, env, ctx)?; }      // inicialização, uma vez
loop {                                            // ← o while running que saiu do programa
    match exec_stmt(receive, env, ctx)? {
        Flow::Normal => {}                        // tratou uma mensagem: volta a esperar
        Flow::Exit   => return Ok(()),            // exit; → o processo termina
    }
}
```

| Linha | O que faz |
|---|---|
| `env.declare(nome, valor)` | Cria as variáveis dos parâmetros: `n = 0`. |
| `seq.split_last()` | Separa o corpo em inicialização e o `Receive`. |
| `for st in init` | Roda a inicialização uma vez, antes do laço. |
| `loop { ... }` | Repete o `Receive`: dorme no `Condvar`, acorda com uma mensagem, roda a cláusula. |
| `Flow::Exit => return` | A cláusula executou `exit;`: sai do laço e a thread termina. |

O `env` **não é reiniciado** entre as voltas: `n` vai de 0 a 5 a 7.

### Como funciona o laço infinito

O `loop { }` do `run_loop` é um **laço infinito**: não tem condição de parada no topo, como o `while running` tinha. Isso parece perigoso, mas não gasta CPU, porque **cada volta para dentro do `receive`**, e o `receive` dorme no `Condvar` (seção 4) até chegar uma mensagem.

Uma volta do laço, passo a passo:

```
loop {
    exec_stmt(receive)
      → Runtime::receive: tranca o Mutex e olha a fila
          tem mensagem?  sim → tira da fila, abre o Mutex
                         não → marca Waiting, wait (abre o Mutex e dorme 💤)
                               ... um send chega e chama notify_one ...
                               acorda, tranca de novo, tira a mensagem, abre
      → liga os parâmetros (k = 5) e o sender
      → roda o corpo da cláusula (n = n + k)
      → devolve Flow::Normal  ou  Flow::Exit (se a cláusula fez exit;)
    Normal → volta ao topo do loop e espera a próxima mensagem
    Exit   → return: a thread termina
}
```

Com o counter do exemplo (`main` manda `inc(5)`, `inc(2)` e `get()`):

| Volta | O que acontece | `n` |
|---|---|---|
| 1 | Fila vazia → dorme. O `main` manda `inc(5)` e acorda o counter. Roda `n = n + 5`. | 5 |
| 2 | `inc(2)` já está na fila → não dorme. Roda `n = n + 2`. | 7 |
| 3 | Tira `get()`. Responde `value(7)` para o `sender`. | 7 |
| 4 | Fila vazia → dorme de novo, esperando a próxima mensagem. | 7 |

O laço termina de três jeitos:

1. **`exit;`** numa cláusula: o `exec_stmt` devolve `Flow::Exit`, o `run_loop` faz `return` e a thread termina. É o jeito explícito, decidido pelo programa.
2. **Encerramento automático:** se o `main` já terminou e todos os processos vivos estão dormindo (`waiting == alive`), ninguém mais pode mandar mensagem. O runtime acorda todos com um aviso de encerramento, e o `receive` devolve um erro de *shutdown* que faz a thread terminar em silêncio (seção 7). Por isso o counter sem `exit;` não trava o programa.
3. **Erro de execução** dentro de uma cláusula, como uma divisão por zero: o `?` propaga o erro, o processo termina, o runtime imprime `RuntimeError in process counter#1: ...` e os outros processos continuam rodando.

Resumindo: o `while running` virou o `loop` do `run_loop`, o `running = false` virou o `exit;`, e o "esperar a próxima mensagem" é o `wait` do `Condvar`, que dorme sem gastar CPU.

A recursão de cauda, que era a solução anterior, **saiu da linguagem**: com o laço no runtime, ficou redundante.

## 9. O remetente implícito (`sender`) *(Bernardo)*

**Antes: quem pedia mandava o próprio endereço**

```c
send c ! get(self);                            // "me responda aqui"
get(pid from) => { send from ! value(n); }
```

**Agora: toda mensagem já carrega o remetente**

```c
send c ! get();
get() => { send sender ! value(n); }           // sender = quem mandou get()
```

Por baixo: o `send` grava `from: ctx.pid` e o `receive` declara `sender = msg.from` (seção 6).

## 10. Dois processos conversando (Danilo)

**Antes: `while running` dos dois lados e o pid passado à mão**

```c
process pong() {
    bool running = true;
    while running {
        receive {
            ping(pid from, int round) => { send from ! pong(self, round); }
            done() => { running = false; }
        }
    }
}
```

**Agora: as duas mudanças juntas**

```c
process pong() {
    bola(int n) => {
        print("pong");
        print(n);
        send sender ! volta(n);          // responde a quem jogou
    }
    fim() => { exit; }
}

process ping(pid parceiro, int rodadas) {
    int n = 1;
    send parceiro ! bola(n);             // saque: roda uma vez, antes do laço
    volta(int m) => {
        print("ping");
        print(m);
        if m == rodadas {
            send parceiro ! fim();
            exit;
        } else {
            n = m + 1;
            send parceiro ! bola(n);
        }
    }
}

void main() {
    pid p = spawn pong();
    pid q = spawn ping(p, 3);
}
```

```bash
cargo run -- --run tests/fixtures/actor_pingpong_simples.minic
pong 1   ping 1   pong 2   ping 2   pong 3   ping 3
```

- Duas threads e uma mensagem em trânsito por vez: a ordem é sempre a mesma.
- O `pong` nunca recebe o pid do `ping`: responde com `sender`.

Duas instâncias do mesmo processo conversando: `tests/fixtures/actor_peers.minic` (b 1, a 2 … a 6).

## 11. Paralelismo medido (Danilo)

| Processos | Em paralelo | Em sequência | Speedup |
|---|---|---|---|
| 1 | 1,56 s | 1,56 s | 1,00x |
| 4 | 1,58 s | 5,67 s | **3,58x** |
| 8 | 2,24 s | 11,05 s | 4,94x |
| 22 | 3,70 s | 29,47 s | 7,96x |

- 4 processos fazem 4 vezes o trabalho no tempo de 1.
- Acima de 6, o limite é o hardware (6 núcleos de desempenho).
- Teste automático: `test_cpu_bound_workers_run_in_parallel`.

## 12. Por que manter `std::thread` (Danilo)

| Opção | Ganho medido | Custo para a MiniC |
|---|---|---|
| **`std::thread` (atual)** | Paralelismo real, sem dependências | Um `Mutex` global pesa com muitas mensagens |
| `spawned` | Mesmo custo de thread no modo threads | Despacha por tipo, sem `receive` seletivo por tag; exigiria gerar Rust |
| Tokio | Tasks até 500x mais baratas de criar | Reescrever o interpretador inteiro em `async` |

- O custo de uma mensagem é do **interpretador** (~12 µs), não do runtime (~0,8 µs).
- **Decisão:** manter `std::thread` e trazer as **ideias** da `spawned`: o laço escondido e o remetente implícito.

## 13. Fechamento *(Bernardo)*

| Antes | Agora | Onde está o trabalho |
|---|---|---|
| `while running` + flag + `running = false` | `process` só de cláusulas + `exit;` | `run_loop` no runtime |
| `get(self)` e `get(pid from)` | `get()` e `send sender ! ...` | `from: ctx.pid` no `send`, `sender` no `receive` |
| — | `sender` só em cláusula, `exit;` só no laço, sem `return` no laço | type checker (seção 14) |

**118 testes de actors** passando.

**Demo ao vivo**

```bash
cargo run -- --run   tests/fixtures/actor_counter_server.minic          # 7
cargo run -- --run   tests/fixtures/actor_pingpong_simples.minic        # pong 1 ping 1 ...
cargo run -- --check tests/fixtures/actor_sender_outside_receive.minic  # erro de tipo
```

---

# Parte 3 — O type checker *(Ton)*

## 14. O type checker

Arquivo: `src/semantic/type_checker.rs`. Ele roda **depois do parser e antes do runtime**. Se encontra um erro, o programa nem começa a rodar.

### 14.1 Entrada e saída

```rust
pub fn type_check(program: &UncheckedProgram) -> Result<CheckedProgram, TypeError>
```

- **Recebe** a árvore do parser, com todo nó marcado `ty: ()` (sem tipo).
- **Devolve** a mesma árvore com cada nó marcado com o seu `Type`, ou um `TypeError` com a mensagem do primeiro erro.

### 14.2 Os tipos (`src/ir/ast.rs`)

```rust
pub enum Type {
    Unit,                       // void
    Int,
    Float,
    Bool,
    Str,
    Array(Box<Type>),           // int[], pid[][], ...
    Fun(Vec<Type>, Box<Type>),  // assinatura de função: parâmetros → retorno
    Pid,                        // endereço de um processo (spawn, self, sender)
    Process(Vec<Type>),         // assinatura de processo: tipos dos parâmetros
    Any,                        // só para funções nativas como print
}
```

| Tipo | Onde aparece no counter |
|---|---|
| `Int` | `n`, `k`, o `5` de `inc(5)` |
| `Pid` | `c`, `self`, `sender` |
| `Process([Int])` | o nome `counter` no ambiente: "processo que recebe um int" |
| `Fun([Any], Unit)` | o `print` |
| `Unit` | `main` (void) e todo statement |

### 14.3 As estruturas que ele usa

| Estrutura | Para que serve |
|---|---|
| `Environment<Type>` | Tabela nome → tipo do que está em escopo. `snapshot()` e `restore()` abrem e fecham escopos (blocos, cláusulas, corpos de função). |
| `MessageTable` (`HashMap<String, Vec<Type>>`) | A tabela global de mensagens: tag → tipos dos argumentos. |
| `SENDER_SCOPE` | Nome escondido `"sender"`, declarado só dentro das cláusulas. Onde não existe, `sender` é erro. |
| `EXIT_SCOPE` | Nome escondido `"exit"`, declarado só nas cláusulas de um processo `Loop`. Onde não existe, `exit;` é erro. |

Os nomes escondidos não colidem com variáveis do usuário porque `sender` e `exit` são palavras reservadas.

### 14.4 As funções, na ordem em que rodam

| Função | O que faz |
|---|---|
| `type_check` | Ponto de entrada. Exige `void main()`, registra as assinaturas e chama o resto. |
| `check_top_level_names` | Proíbe dois processos ou funções com o mesmo nome, ou redefinir uma função nativa. |
| *(registro)* | Põe no ambiente cada função como `Type::Fun` e cada processo como `Type::Process`, **antes** de checar os corpos: assim um processo pode dar `spawn` em outro declarado depois. |
| `collect_messages` | Pré-passada: percorre todas as cláusulas do programa e monta a `MessageTable`. Mesma tag com tipos diferentes é erro. |
| `type_check_fun_decl` | Confere uma função: parâmetros e corpo, com o tipo de retorno esperado. |
| `type_check_process_decl` | Confere um processo. Se é `Loop`: inicialização primeiro, depois declara `EXIT_SCOPE` e confere as cláusulas, e no fim chama `check_loop_body`. |
| `type_check_stmt` | Confere um statement: declaração, atribuição, `if`, `while`, `send`, `receive`, `exit;`… No `receive`, declara os parâmetros da cláusula e o `SENDER_SCOPE`. |
| `type_check_expr` | Calcula o tipo de uma expressão: `n + k` é `Int`, `spawn counter(0)` é `Pid`, `sender` é `Pid` (se estiver numa cláusula). |
| `check_process_args` | Confere o `spawn`: quantidade e tipos dos argumentos contra o `Type::Process`. |
| `check_call` | Confere chamada de função; se o nome é um processo, erro "use spawn". |
| `check_loop_body` | Proíbe `return` dentro de um processo `Loop`. |
| `types_compatible` | Diz se um tipo pode ser usado onde outro é esperado (aceita `Int` ↔ `Float`). |

```rust
fn types_compatible(a: &Type, b: &Type) -> bool {
    match (a, b) {
        (_, Type::Any) => true,                                         // print aceita tudo
        (Type::Int, Type::Int) | (Type::Pid, Type::Pid) /* ... */ => true,
        (Type::Int, Type::Float) | (Type::Float, Type::Int) => true,   // coerção numérica
        (Type::Array(a), Type::Array(b)) => types_compatible(a, b),
        _ => false,
    }
}
```

### 14.5 O counter passando pelo type checker

1. `main` existe e é `void main()`.
2. Registra `counter: Process([Int])`.
3. `collect_messages` monta a tabela: `inc → [Int]`, `get → []`, `stop → []`, `value → [Int]`.
4. Confere o processo `counter` (é `Loop`): declara `n: Int` e o `EXIT_SCOPE`, e confere cada cláusula. Em cada uma, declara o `SENDER_SCOPE`.
   - `inc(int k)`: `n = n + k` é `Int = Int`. ✔
   - `get()`: `send sender ! value(n)`: `sender` é `Pid` (está numa cláusula), `value` está na tabela com `[Int]`, `n` é `Int`. ✔
   - `stop()`: `exit;` está numa cláusula de `Loop`. ✔
5. Confere o `main`:
   - `spawn counter(0)`: `0` é `Int`, igual ao `Process([Int])`. O resultado é `Pid`. ✔
   - `send c ! inc(5)`: `c` é `Pid`, `inc` está na tabela, `5` é `Int`. ✔
6. Devolve a árvore com todos os tipos preenchidos.

### 14.6 As regras e as mensagens de erro

| Regra | Programa errado | Mensagem |
|---|---|---|
| Toda tag enviada é recebida por alguém | `send c ! nada();` | message 'nada' is never received by any process |
| Argumentos batem com a tabela de mensagens | `send c ! inc(true);` | argument 1 of message 'inc': expected Int, got Bool |
| Destino do `send` é um `pid` | `send 5 ! inc(1);` | send target must be Pid, got Int |
| Mesma tag, mesmos tipos no programa todo | `inc(int k)` e `inc(bool b)` | message 'inc' is received with inconsistent signatures: [Int] and [Bool] |
| `spawn` com argumentos certos | `spawn counter(true)` | argument 1 to process counter: expected Int, got Bool |
| Processo não é função | `counter(1);` | 'counter' is a process; use spawn to start it |
| `sender` só dentro de cláusula | `void main() { send sender ! ping(); }` | sender is only valid inside the body of a receive clause |
| `exit;` só no processo com laço | `process w() { receive { stop() => { exit; } } }` | exit; is only valid inside the clauses of a looping process |
| Sem `return` no processo com laço | `process s() { stop() => { return; } }` | process 's' repeats its clauses automatically; use exit; instead of return |

```bash
cargo run -- --check tests/fixtures/actor_sender_outside_receive.minic
Type error: sender is only valid inside the body of a receive clause
```
