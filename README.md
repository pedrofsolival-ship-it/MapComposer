# MapComposer

Programa em Rust para converter imagens de mapas (pixéis) em mapas vetoriais OCAD (`.ocd`), a partir da classificação por cor e da forma das áreas de pixéis.

## Estado

Fase 1 (interface mínima):

- barra lateral esquerda com os **mapas** abertos (nome, dimensões, fechar) e os **processos** da conversão (calibração, classificação por cor, vetorização, atribuição de símbolos, exportação OCAD), por enquanto apenas marcadores sem lógica;
- **visualizador** com zoom em torno do cursor (roda do rato ou gesto de pinça), deslocamento por arrasto, «Ajustar» (também com duplo clique) e «100 %»; imagens maiores do que o limite de textura da placa gráfica são divididas em ladrilhos;
- barra de estado com o zoom, o pixel sob o cursor e a sua cor (RGB e hexadecimal);
- tema claro e escuro, no estilo da Claude (ver abaixo).

## Organização

| Pasta | Conteúdo |
|---|---|
| `crates/mc-core` | Modelo do projeto (mapas e processos), sem interface |
| `crates/mc-app` | O programa `mapcomposer` (egui): janela, barra lateral, visualizador |

O `PanZoom` (zoom e deslocamento) vem do crate `pp-ui` do [purplepen-rust](https://github.com/pedrofsolival-ship-it/purplepen-rust), como dependência git numa revisão fixa. A primeira compilação demora alguns minutos (inclui o Skia, através do `pp-ui`).

## Tema

O aspeto segue o estilo da Claude (Anthropic), e não o tema do Purple Pen. As cores e os tipos de letra vêm da skill oficial de marca da Anthropic ([`brand-guidelines`](https://github.com/anthropics/skills/blob/main/skills/brand-guidelines/SKILL.md)): escuro `#141413`, claro `#faf9f5`, cinzentos `#b0aea5` e `#e8e6dc`, laranja `#d97757`, títulos em Lora e interface em Poppins. Os cinzentos neutros do tema escuro foram amostrados de capturas da aplicação Claude; alguns tons intermédios foram derivados para cumprir o contraste WCAG AA (ver `crates/mc-app/src/tema.rs`). O laranja tem só 3,1:1 com branco, por isso o botão primário usa texto escuro (5,9:1). Os números usam JetBrains Mono.

Os tipos de letra estão em `assets/fonts`, com as respetivas licenças (SIL Open Font License 1.1), obtidos do repositório oficial do Google Fonts.

## Transferir

Os executáveis para Windows e Linux estão nas [releases](https://github.com/pedrofsolival-ship-it/MapComposer/releases), geradas pelo fluxo `.github/workflows/release.yml` ao enviar uma etiqueta `v*`.

## Utilização

```bash
cargo run --release -p mc-app -- caminho/para/mapa.png
```

Formatos aceites: PNG, JPEG e WebP. Também se pode abrir com o botão «Abrir imagem…» ou arrastar ficheiros para a janela. `--escuro` arranca com o tema escuro.

```bash
cargo test --workspace
```

Em Linux, o programa precisa das bibliotecas de sistema do X11/Wayland e do OpenGL (por exemplo `libxkbcommon-x11-0` e Mesa).
