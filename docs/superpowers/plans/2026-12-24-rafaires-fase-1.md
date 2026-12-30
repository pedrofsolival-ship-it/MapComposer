# Rafaires, fase 1: janela e vista

> **Para quem executa:** seguir com superpowers:executing-plans, tarefa a tarefa.

**Objetivo:** um programa para Windows que abre a imagem de um mapa e o mapa .omap já convertido, e os mostra lado a lado ou sobrepostos.

**Arquitetura:** `crates/rafaires` é um executável que usa `mapcomposer-comum` diretamente. A janela (egui) só guarda o estado e trata os comandos. Um fio à parte desenha, em píxeis, a parte visível da imagem e do mapa, com o mesmo desenhador do conversor, e entrega duas texturas.

**Tecnologia:** Rust 1.95 ou superior, eframe 0.38.1, egui_extras 0.38.1 (SVG), rfd 0.18, egui_kittest 0.38.1 nos testes.

**Desenho aprovado:** documento "Rafaires: desenho do programa" e maqueta (fora do repositório).

## Regras gerais

- Windows de 64 bits, um só .exe, sem Internet, em português europeu, tema escuro.
- O conversor não muda de resultado: o que se acrescenta a `comum` é novo.
- Só aparecem na janela os comandos que já funcionam. Converter, rever, corrigir e exportar são das fases 2 a 5.
- Nenhum mapa nem imagem de mapa entra no repositório.

## Entradas que podem falhar

1. Imagem sem resolução escrita no ficheiro (frequente): a resolução deduz-se comparando o preto dos dois; se não for possível, usa-se 300 ppp e avisa-se. Tarefa 3.
2. Mapa cuja origem não é o canto da imagem (mapas de floresta): procura-se o desvio. Tarefa 3.
3. Ficheiro estragado, de outro tipo ou .ocd: mensagem clara, e o que estava aberto mantém-se. Tarefa 2.
4. Imagem muito grande (7812 x 8000): a janela não para enquanto abre ou desenha. Tarefas 2 e 4.
5. Janela pequena, ou só um dos dois ficheiros aberto. Tarefa 5.

## Tarefas

### 1. Tramas no desenho (`crates/comum/src/tramas.rs`, `simbolos.rs`, `desenho.rs`)

O desenhador do conversor deixa de fora as tramas (riscas e pontos repetidos dentro de uma área). A vista precisa delas.

- `SimboloArea.padroes: Vec<Padrao>`; `Padrao { angulo, passo, desvio, motivo: Motivo }`; `Motivo::Riscas { cor, largura }` ou `Motivo::Pontos { ponto, entre, desvio }`, em milésimos de milímetro.
- `Desenhador::tramas(&self, &Simbolo, &[Anel]) -> Vec<Trama>`; `Trama { limite: Forma, formas: Vec<Forma> }`.
- `Tela::pintar_trama(&mut self, &Trama)`: só dentro do limite.
- `Forma::ampliada(&self, k: f64, desvio: Ponto) -> Forma`.
- Testes: metade da área fica coberta por riscas com metade do passo; nada é pintado fora do limite; os pontos ficam à distância pedida.

### 2. Abrir ficheiros (`crates/rafaires/src/abrir.rs`)

- `imagem(&Path) -> Resultado<ImagemAberta>`: nome, píxeis reduzidos sucessivamente a metade e resolução (`pHYs` do PNG ou densidade JFIF do JPEG).
- `mapa(&Path) -> Resultado<MapaAberto>`: nome, escala, formas prontas por objeto, cores, lista de símbolos usados com nome, cor e número, e textos por desenhar.
- Testes: resolução dos dois formatos; erro para .ocd e para um ficheiro estragado; contagem dos símbolos.

### 3. Acertar a imagem com o mapa (`alinhar.rs`)

- `Encaixe { ppp, desvio }`; `encaixar(&ImagemAberta, &MapaAberto) -> Option<Encaixe>`.
- Mede-se que parte dos pontos pretos do mapa cai em preto na imagem. Primeiro com a origem no canto, a todas as resoluções de 72 a 1200; se não servir e a resolução for conhecida, procura-se o desvio, da imagem reduzida para a inteira.
- Testes: recupera uma resolução de 495,3 e um desvio de (120, -45); devolve `None` com uma imagem que não tem o mapa.

### 4. Desenhar a parte visível (`vista.rs`, `desenhar.rs`)

- `Vista { centro, ampliacao }`: conversão entre ecrã e imagem, ampliar mantendo o ponto do cursor, enquadrar.
- `desenhar(&Pedido) -> Resposta`, e `Desenhista`: um fio que trata sempre só o último pedido.
- Testes: o ponto sob o cursor não se mexe ao ampliar; ida e volta entre coordenadas; um símbolo escondido não se desenha.

### 5. Janela (`janela.rs`, `tema.rs`, `main.rs`)

- Menus Ficheiro, Ver, Mapa e Ajuda; barra; painéis Camadas e Símbolos; área do mapa; barra de estado. Medidas e cores da maqueta.
- Teclas: Ctrl+O, Ctrl+M, 1, 2, +, -, F. Arrastar ficheiros para a janela também os abre.
- Testes com egui_kittest: sem ficheiros mostra como começar; mudar de modo; esconder um símbolo; mensagem de erro.

### 6. Entrega

- Ícone e dados do ficheiro no .exe; compilação `x86_64-pc-windows-gnu`; execução em Wine; verificação visual com mapas de sprint e de floresta; LEIA-ME.
