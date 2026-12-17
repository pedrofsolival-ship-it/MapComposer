# MapComposer

Programa em Rust para converter imagens de mapas (pixéis) em mapas vetoriais OCAD (`.ocd`), a partir da classificação por cor e da forma das áreas de pixéis.

## Estado

Fase 1 (interface mínima):

- barra lateral esquerda com os **mapas** abertos (nome, dimensões, fechar) e os **processos** da conversão (calibração, classificação por cor, vetorização, atribuição de símbolos, exportação OCAD), por enquanto apenas marcadores sem lógica;
- **visualizador** com zoom em torno do cursor (roda do rato ou gesto de pinça), deslocamento por arrasto, «Ajustar» (também com duplo clique) e «100 %»; imagens maiores do que o limite de textura da placa gráfica são divididas em ladrilhos;
- barra de estado com o zoom, o pixel sob o cursor e a sua cor (RGB e hexadecimal);
- tema claro e escuro.

## Organização

| Pasta | Conteúdo |
|---|---|
| `crates/mc-core` | Modelo do projeto (mapas e processos), sem interface |
| `crates/mc-app` | O programa `mapcomposer` (egui): janela, barra lateral, visualizador |

O tema, os tipos de letra e o `PanZoom` (zoom e deslocamento) vêm do crate `pp-ui` do [purplepen-rust](https://github.com/pedrofsolival-ship-it/purplepen-rust), como dependência git numa revisão fixa. A primeira compilação demora alguns minutos (inclui o Skia, através do `pp-ui`).

## Utilização

```bash
cargo run --release -p mc-app -- caminho/para/mapa.png
```

Formatos aceites: PNG, JPEG e WebP. Também se pode abrir com o botão «Abrir imagem…» ou arrastar ficheiros para a janela. `--escuro` arranca com o tema escuro.

```bash
cargo test --workspace
```

Em Linux, o programa precisa das bibliotecas de sistema do X11/Wayland e do OpenGL (por exemplo `libxkbcommon-x11-0` e Mesa).
