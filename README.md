# MapComposer

Converte a imagem de um mapa de orientação num mapa vetorial editável, com os objetos ligados aos símbolos corretos. O resultado é um rascunho para revisão por um cartógrafo.

## Estado

Piloto (fase 1), para imagens digitais limpas com símbolos de sprint. Reconhece estes símbolos:

| Grupo | Códigos |
| --- | --- |
| Áreas | 214, 301.1, 301.3, 302.1, 307.1, 308, 401, 403, 405, 406, 408, 410, 501.5, 501.11, 520, 521, 522, 714 |
| Áreas com trama | 213, 402, 402.1, 404, 404.1, 407, 409, 412.1, 501.3, 709 |
| Linhas | 101, 102, 103, 104, 104.1, 108, 201, 202.1, 301.6, 302.6, 305, 306, 408.3, 410.1, 501.1, 506, 509.1, 512.2, 513.1, 513.2, 515, 516, 518, 601.5, 708, 709.1 |
| Pontos | 101.1, 109, 207, 208.1, 208.2, 210.3, 311, 313, 417, 418, 419, 522.1, 526, 530, 531 |
| Auxiliares, fora da norma | 204.9 (ponto preto redondo pequeno, de significado por confirmar), 104.9 (talude, nas partes da linha sem riscos), 501.30 (pavimento com pontos cinzentos), 505.9 (bordo tracejado de um caminho não pavimentado), 512.8xx (faixa de riscas brancas de uma passagem a dois níveis; xx é a inclinação em múltiplos de 5 graus, derivado do 709), 512.9 (triângulo de entrada de ponte ou túnel, 512.1 na ISSprOM 2019-2), 513.7 (muro sem pontos), 513.8 (ponto de muro sem traço reconhecível), 515.9 (muralha com 0,70 mm, mais espessa do que o 515), 522.2 (pilar alongado), 532.xxx (escada com a largura indicada em centésimos de milímetro, derivada do 532) |

As passagens a dois níveis ficam com os bordos em 512.2, as entradas em 512.9 e as riscas brancas numa área 512.8xx. A posição de cada risca dentro da área é a do símbolo.

Cada escada fica num só objeto linear, com os bordos e os degraus desenhados pelo símbolo. Se a distância entre degraus não for a do símbolo (0,5 mm), fica em linhas soltas (501.1).

Os muros e as vedações ficam com o símbolo que o seu desenho tem na norma:

| Na imagem | Símbolo |
| --- | --- |
| Traço grosso | 515, muro intransponível |
| Traço muito grosso, com cerca de 0,70 mm | 515.9, auxiliar: muralha |
| Traço grosso com riscos perpendiculares de um lado | 201, escarpa intransponível (202.1 se o traço for médio) |
| Traço grosso com pares de riscos inclinados | 518, vedação intransponível |
| Traço médio com pontos inteiros | 513.1, muro transponível |
| Traço médio com meios pontos | 513.2, muro de suporte transponível (meios pontos do lado mais baixo) |
| Traço médio sem pontos | 513.7, auxiliar: pode ser um muro ou um bordo mais grosso; a rever |
| Traço médio com riscos isolados | 516, vedação transponível |
| Traço médio junto a água | 301.6, margem de água intransponível |

Os pontos e os riscos são desenhados pelo símbolo, e por isso a sua posição pode diferir um pouco da imagem.

## Utilização

```
pip install -r requirements.txt
python -m mapcomposer.converter mapa.png mapa.omap --simbolos "ISSprOM 2019_4000.omap" --ppp 500
```

- `--simbolos`: conjunto de símbolos incluído na instalação do OpenOrienteering Mapper (pasta `symbol sets/4000`).
- `--ppp`: resolução da imagem, em pontos por polegada. Dela dependem as dimensões do mapa.
- As imagens com menos de cerca de 420 ppp são ampliadas, e as cores de outras exportações são levadas para as conhecidas. As que não têm correspondência aparecem num aviso.
- `--recorte X Y LARGURA ALTURA`: converte apenas uma parte da imagem.

Para obter um ficheiro OCAD, abrir o `.omap` no OpenOrienteering Mapper e gravar como "OCAD version 12".

## Conversor em Rust

Faz a conversão completa, sem Python, a partir da imagem original:

```
cargo run --release -- converter --imagem mapa.png --ppp 500 --simbolos "ISSprOM 2019_4000.omap" --saida mapa.omap --tramas tramas.png --comparacao diferencas.png
```

Se `--saida` acabar em `.ocd`, o mapa fica logo no formato OCAD 12. Um `.omap` já feito passa-se com `exportar --mapa mapa.omap --saida mapa.ocd`.

Primeiro reconhece os símbolos: cada hipótese é desenhada sobre o mapa e fica a que mais o aproxima da imagem. Depois faz o acerto fino, que também se pode usar sozinho num `.omap` já reconhecido:

```
cargo run --release -- acertar --mapa mapa.omap --imagem mapa.png --ppp 500 --saida acertado.omap --comparacao diferencas.png
```

Desenha o mapa como o programa que fez a imagem, ajusta a posição de cada vértice, corrige símbolos trocados e acrescenta ou retira o que não coincide. Os passos escolhem-se com `--passos`, uma letra por passo:

| Letra | Passo |
| --- | --- |
| `d` | descobre como a imagem foi desenhada (subdivisão do píxel, larguras inteiras, avivamento) |
| `t` | descobre as tintas que se somam ao que está por baixo e o branco das árvores |
| `r` | ajusta os vértices |
| `c` | confere cada objeto: símbolo, pontas, vértices em falta, partes que faltam |
| `s` | acerta as medidas dos símbolos (raios, larguras, intervalos) |
| `p` | acaba o ajuste por frações de píxel |
| `e` | endireita: tira os vértices que a imagem não pede e os bicos entre curvas seguidas |

A imagem deve ser a original, sem ampliação nem alteração das cores. Com `--ignorar`, uma máscara indica as zonas que não contam (por exemplo, tramas).

### Uma pasta inteira

```
cargo run --release -- pasta --pasta "mapas recebidos" --modo rapido
```

Converte, uma a uma, todas as imagens PNG e JPEG da pasta em `.ocd`, na subpasta `convertidos`, com um `resumo.csv` (erro, objetos, tempo e avisos). Só para mapas de sprint (ISSprOM). Uma imagem que falhe não para as outras, e o trabalho pode ser interrompido e retomado: os mapas já convertidos no mesmo modo não se repetem. Um `.ocd` substituído fica guardado em `convertidos/detalhes`.

- `--modo rapido`: rascunho, em cerca de metade do tempo (passos `rrdtrscrcA`, sem a última procura vértice a vértice).
- `--modo final`: o melhor resultado (por omissão).

A resolução vem do ficheiro ou, se ele não a disser, da distância entre as linhas de norte (30 ou 50 mm), confirmada pelos símbolos. Sem três linhas de norte é preciso indicá-la com `--ppp`. No Windows basta largar a pasta em cima do programa.

## Medir a qualidade

Com o ficheiro OCAD original (versão 12 ou 2018) do mesmo mapa:

```
python -m mapcomposer.avaliar mapa.omap original.ocd --ppp 500 --desvio X Y --recorte X Y LARGURA ALTURA
```

`mapcomposer.desenhar` desenha o `.omap` com os símbolos dele e mede os píxeis que diferem da imagem (`diferenca`).

## Limitações conhecidas

- Foram testadas oito imagens de cinco exportações diferentes. As tramas de pontos e de riscas são reconhecidas pela distância regular entre elementos; zonas muito pequenas podem falhar.
- Em imagens de baixa resolução, os pormenores com menos de cerca de 0,3 mm (coberturas pequenas, degraus de escadas) podem perder-se ou ficar deformados.
- Traços pretos grossos de outros símbolos podem ser tomados por muros.
- Alguns arcos curtos ainda ficam com lados retos, e degraus pequenos dos muros podem ficar alisados.
- O que está tapado por outros símbolos só é reconstituído sob linhas finas e árvores.
- Reentrâncias e quinas com menos de cerca de 0,2 mm na imagem podem perder-se.

## Testes

```
python -m pytest
```

Os mapas têm autor: não juntar imagens nem ficheiros de mapas a este repositório.
