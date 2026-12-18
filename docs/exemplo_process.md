# Exemplo: o mesmo contador em dois estilos

## Antes: o laço é do programador

```c
process counter(int start) {
    int n = start;
    bool running = true;
    while running {
        receive {
            inc(int k) => { n = n + k; }
            get(pid from) => { send from ! value(n); }
            stop() => { running = false; }
        }
    }
}

void main() {
    pid c = spawn counter(0);
    send c ! inc(5);
    send c ! inc(2);
    send c ! get(self);
    receive {
        value(int v) => { print(v); }
    }
    send c ! stop();
}
```

O programador escreve o `while running`, a variável de controle e passa o
próprio pid (`get(self)`) para receber a resposta.

---

## Agora: o laço é da linguagem

```c
process counter(int n) {
    inc(int k) => { n = n + k; }
    get() => { send sender ! value(n); }
    stop() => { exit; }
}

void main() {
    pid c = spawn counter(0);
    send c ! inc(5);
    send c ! inc(2);
    send c ! get();
    receive {
        value(int v) => { print(v); }
    }
    send c ! stop();
}
```

O corpo do processo é só a lista de cláusulas: a linguagem repete o `receive`,
o estado (`n`) persiste entre as mensagens e `exit;` encerra. A resposta vai
para `sender`, o pid de quem enviou a mensagem. Os dois programas imprimem `7`
(`tests/fixtures/actor_counter.minic` e `tests/fixtures/actor_counter_server.minic`).
