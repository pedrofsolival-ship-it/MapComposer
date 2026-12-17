# MapComposer

Programa em Rust para converter imagens de mapas (pixéis) em mapas vetoriais OCAD (`.ocd`), a partir da classificação por cor e da forma das áreas de pixéis.

## Estado

Fase 1 (interface mínima):

- barra lateral esquerda com os **mapas** abertos (nome, dimensões, fechar) e os **processos** da conversão (calibração, classificação por cor, vetorização, atribuição de símbolos, exportação OCAD), por enquanto apenas marcadores sem lógica;
- **visualizador** com zoom em torno do cursor (roda do rato ou gesto de pinça), deslocamento por arrasto, «Ajustar» (também com duplo clique) e «100 %»; imagens maiores do que o limite de textura da placa gráfica são divididas em ladrilhos;
- barra de estado com o zoom, o pixel sob o cursor e a sua cor (RGB e hexadecimal);
- tema claro e escuro, com a identidade «Baliza» (ver abaixo).

## Organização

| Pasta | Conteúdo |
|---|---|
| `crates/mc-core` | Modelo do projeto (mapas e processos), sem interface |
| `crates/mc-app` | O programa `mapcomposer` (egui): janela, barra lateral, visualizador |

O `PanZoom` (zoom e deslocamento) vem do crate `pp-ui` do [purplepen-rust](https://github.com/pedrofsolival-ship-it/purplepen-rust), como dependência git numa revisão fixa. A primeira compilação demora alguns minutos (inclui o Skia, através do `pp-ui`).

## Tema

O aspeto segue a direção de marca «Baliza» (Direção B, fase 2), e não o tema do Purple Pen: cores dos temas claro e escuro dos tokens de design (primária `#C2410C` / `#FF7A3D`, acento `#FF6A13`), cantos retos, sombra rígida no botão primário, títulos em Archivo, texto em Atkinson Hyperlegible e números em JetBrains Mono. Os valores estão em `crates/mc-app/src/tema.rs`; os testes verificam os contrastes WCAG indicados na página de tokens.

Os tipos de letra estão em `assets/fonts`, com as respetivas licenças (SIL Open Font License 1.1), obtidos do repositório oficial do Google Fonts.

## Utilização

```bash
cargo run --release -p mc-app -- caminho/para/mapa.png
```

Formatos aceites: PNG, JPEG e WebP. Também se pode abrir com o botão «Abrir imagem…» ou arrastar ficheiros para a janela. `--escuro` arranca com o tema escuro.

```bash
cargo test --workspace
```

Em Linux, o programa precisa das bibliotecas de sistema do X11/Wayland e do OpenGL (por exemplo `libxkbcommon-x11-0` e Mesa).
