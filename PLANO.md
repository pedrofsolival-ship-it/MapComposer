# Plano de trabalho: noite de 2026-12-31

Pedido: melhorar o programa sem supervisão, por esta ordem: erros de execução, erros de dimensão, entraves ao utilizador, edição gráfica (alinhar imagens, proporções, recorte não destrutivo) e, no fim, conversão para `.ocd` a começar pelas curvas de nível.

## Ponto de partida

- Ramo `claude/project-thread-9uftmm`, criado a partir de `claude/project-thread-co5kgj` (commit `bbee71f`), o mais completo: tem o motor de sprint, o de floresta e o Rafaires 0.5.5. A árvore estava limpa, por isso esse commit é o estado guardado. O PR 8 (`claude/project-thread-tayjvw`) não está incluído.
- Rust: 206 testes aprovados, 1 ignorado (pede imagens que não estão no repositório). Python: 116 aprovados, 3 saltados. `cargo clippy`: só avisos de estilo.
- Estrutura: `crates/comum` (mapa, desenho, `.omap`, `.ocd`), `crates/issprom` (sprint), `crates/isom` (floresta), `crates/mapcomposer` (linha de comandos), `crates/rafaires` (programa com janela), `mapcomposer/` (piloto antigo em Python).
- Correr: `cargo run --release -p rafaires`. Testar: `cargo test --workspace` e `python -m pytest testes`.
- **Não existe planeamento de percursos neste repositório** (procurado por "percurso" e "course": só há nomes de símbolos). Nada a preservar aí; fica como pergunta no relatório.

## O que se provou estar mal

| N.º | Defeito | Como se viu |
| --- | --- | --- |
| D1 | `mapcomposer converter --ppp 0` ou `-5` para com uma falha interna; `--ppp nan` grava um mapa vazio e diz que correu bem | executado |
| D2 | Uma pasta de saída inexistente só se descobre no fim da conversão, que se perde | executado |
| D3 | `--saida x.pdf` grava um `.omap` com o nome errado; uma opção mal escrita é aceite em silêncio | executado |
| D4 | Uma imagem sem símbolos grava um mapa vazio, sem aviso | executado |
| D5 | As saídas podem ficar por cima da imagem ou do mapa original | leitura do código |
| D6 | Um PNG ou JPEG com resoluções diferentes na horizontal e na vertical é lido como se fossem iguais: o mapa sai deformado | leitura do código |
| D7 | A rotação indicada no EXIF de um JPEG é ignorada, e a resolução escrita só no EXIF também | leitura do código |
| D8 | Corrigir a resolução na janela não chega: ao converter outra vez, volta a do ficheiro | leitura do código |
| D9 | A resolução aceite ao ler o ficheiro vai até 5000 ppp, mas o campo da janela corta-a em 2400 sem dizer | leitura do código |
| D10 | Os tamanhos só aparecem em píxeis: não se percebe que a resolução está errada antes de converter | leitura do código |

Hipótese excluída: as medidas da grelha no `.ocd` (`g` e `d` do registo 1039) pareciam incoerentes com a escala, mas num ficheiro gravado pelo próprio OCAD também são independentes.

## Tarefas

Cada tarefa acaba com os testes todos aprovados e um commit.

### Prioridade 1: execução
- [x] **1.1** Linha de comandos: validar tudo antes de começar (D1 a D5). *Feito quando* cada caso da tabela der uma mensagem em português e código de saída 1, em menos de um segundo. (commit c827a69)

### Prioridade 2: dimensões
- [x] **2.1** Um só leitor de imagens para os dois programas, com a resolução horizontal e vertical, o EXIF e a rotação (D6, D7). *Feito quando* houver testes com PNG de 254 x 127 ppp, JPEG com EXIF e JPEG rodado. (commit 18d76cf)
- [x] **2.2** A resolução que a pessoa corrige mantém-se, e os limites são os mesmos em todo o lado (D8, D9). (commit 18d76cf)
- [x] **2.3** Tamanho em milímetros no papel e metros no terreno, na zona e nas opções (D10). (commit 18d76cf)

### Prioridade 3: entraves
- [x] **3.1** `mapcomposer converter --imagem mapa.png` chega: resolução descoberta, símbolos incluídos, saída ao lado da imagem, e `--norma floresta` em vez de um segundo programa com argumentos por ordem. (commit 84182d3)
- [x] **3.2** Abrir um `.ocd` abre o `.omap` com o mesmo nome, se existir, em vez de dar só um erro. (commit bf39d83)
- [x] **3.3** Medir a resolução na imagem com dois pontos e uma distância conhecida. (commit 23df554)

### Prioridade 4: edição gráfica
Nunca se altera o ficheiro original: guarda-se a lista de ajustes, e a imagem ajustada refaz-se a partir dele.
- [x] **4.1** Ajustes da imagem (módulo sem janela): quartos de volta, ângulo fino e proporção; o conversor aplica os mesmos. (commit 972e263 e 23df554)
- [x] **4.2** Janela: endireitar por uma linha, proporções, repor o original. (commit 23df554)
- [x] **4.3** Recorte não destrutivo: arrastar os lados e os cantos da área, medidas, esconder o que fica de fora. (commit 23df554)
- [x] **4.4** Alinhar o mapa com a imagem por pares de pontos. (commit 23df554)
- [x] **4.5** Guardar os ajustes e retomá-los ao abrir a mesma imagem. (commit 23df554)

### Prioridade 5: conversão, a começar pelas curvas de nível
O conversor completo já existe. O que falta para o que se pediu:
- [x] **5.1** Converter só as curvas de nível. *Feito quando* um mapa conhecido, desenhado e convertido, devolver as curvas no sítio, e o `.ocd` abrir no OpenOrienteering Mapper. (commit d692d6e)

### Fim
- [x] **6.1** `RELATORIO_NOTURNO.md`, `README.md` e `LEIA-ME.md` em dia.

## Revisão crítica do plano

- A 4.1 é a de maior risco: rodar ou esticar volta a calcular os píxeis e pode baixar a qualidade da conversão. Por isso os quartos de volta são exatos, o recorte não mexe nos píxeis, e a janela avisa nos outros casos.
- O recorte e a "zona a converter" que já existe são a mesma ideia: ficam uma só ferramenta, para não haver duas.
- Os pontos de um relatório de erros contam em píxeis da imagem: com ajustes diferentes ficariam no sítio errado. Os ajustes ficam bloqueados enquanto houver pontos.
- Valores das normas ISOM e ISSprOM: não se acrescenta nenhum. Distâncias entre linhas de norte já usadas no código ficam como estão.

## Decisões tomadas sem perguntar

- Sem push e sem pull request, como pedido. Também não se copiou o trabalho para fora do repositório.
- As skills que pedem aprovação do desenho foram seguidas sem essa pausa; o desenho é este documento.
- A 5.1 foi escrita antes de acabar a prioridade 4, porque mexia na mesma linha de argumentos do conversor que a 4.1. O resto seguiu a ordem pedida.
- A opção "só curvas de nível" lê o mapa todo e grava só as curvas. Ler só o castanho seria mais rápido, mas sem os muros, os caminhos e as escarpas por perto o programa confundia-os com curvas.
- Uma curva repetida por cima de outra (traços a tocar-se, a menos de 0,15 mm) sai do resultado. Os 0,15 mm são uma tolerância do programa, não um valor da norma.
- Os ajustes guardam-se na pasta de dados do Rafaires, ao lado dos relatórios de erros que já lá ficavam, e não junto da imagem.
