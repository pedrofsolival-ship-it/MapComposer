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

Quem prefere uma janela usa o [Rafaires](crates/rafaires/LEIA-ME.md). Na linha de comandos basta indicar a imagem:

```
cargo run --release -p mapcomposer -- converter --imagem mapa.png
```

O mapa fica ao lado da imagem, em `mapa-convertido.ocd`. A resolução é a que o ficheiro diz ou, se não a disser, a que se calcula pelas linhas de norte; o conjunto de símbolos já vem no programa. O que for preciso mudar indica-se:

| Opção | O que é | Por omissão |
| --- | --- | --- |
| `--norma sprint` ou `floresta` | ISSprOM ou ISOM | `sprint` |
| `--escala 10000` | escala do mapa de floresta | `15000` |
| `--ppp 500` | resolução da imagem | descobre-se |
| `--modo rapido` | rascunho, em menos tempo | `final` |
| `--recorte 100,50,800,600` | converte só esta parte: canto, largura e altura, em píxeis | a imagem inteira |
| `--so curvas` | grava só as curvas de nível (101, 102 e 103) | todos os símbolos |
| `--saida mapa.omap` | `.ocd` ou `.omap` | `mapa-convertido.ocd` |

São aceites PNG e JPEG. A imagem original nunca é alterada. Se os píxeis não forem quadrados (resoluções diferentes de lado e de alto), a imagem é esticada em memória para ficar com as proporções certas; se o EXIF disser que está deitada, é posta de pé.

## Como converte os mapas de sprint

Se `--saida` acabar em `.ocd`, o mapa fica logo no formato OCAD 12. Um `.omap` já feito passa-se com `exportar --mapa mapa.omap --saida mapa.ocd`.

Primeiro reconhece os símbolos: cada hipótese é desenhada sobre o mapa e fica a que mais o aproxima da imagem. Depois faz o acerto fino, que também se pode usar sozinho num `.omap` já reconhecido:

```
cargo run --release -p mapcomposer -- acertar --mapa mapa.omap --imagem mapa.png --ppp 500 --saida acertado.omap --comparacao diferencas.png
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
cargo run --release -p mapcomposer -- pasta --pasta "mapas recebidos" --modo rapido
```

Converte, uma a uma, todas as imagens PNG e JPEG da pasta em `.ocd`, na subpasta `convertidos`, com um `resumo.csv` (erro, objetos, tempo e avisos). Só para mapas de sprint (ISSprOM). Uma imagem que falhe não para as outras, e o trabalho pode ser interrompido e retomado: os mapas já convertidos no mesmo modo não se repetem. Um `.ocd` substituído fica guardado em `convertidos/detalhes`.

- `--modo rapido`: rascunho, em cerca de metade do tempo (passos `rrdtrscrcA`, sem a última procura vértice a vértice).
- `--modo final`: o melhor resultado (por omissão).

A resolução vem do ficheiro ou, se ele não a disser, da distância entre as linhas de norte (30 ou 50 mm), confirmada pelos símbolos. Sem três linhas de norte é preciso indicá-la com `--ppp`. No Windows basta largar a pasta em cima do programa.

## Mapas de floresta: controlo passo a passo

Para converter, chega `mapcomposer converter --norma floresta`. O programa `mapcomposer-isom` serve para estudar o conversor: os argumentos vão por ordem e escolhem-se os passos do acerto.

```
cargo run --release -p mapcomposer-isom -- mapa.png "ISOM 2017-2_15000.omap" 300 7500 saida rrdrzjscapftzjcapfkmptmpl
```

Os argumentos são a imagem, o conjunto de símbolos (o do OpenOrienteering Mapper), os píxeis por polegada, a escala, o nome dos ficheiros de saída e os passos do acerto à imagem:

| Passo | O que faz |
| --- | --- |
| r | Desloca os vértices até o desenho coincidir com a imagem |
| d | Descobre como a imagem foi desenhada (amostras por píxel e avivamento) |
| s | Mede na imagem os tamanhos dos símbolos |
| c | Confere: tira, corrige e acrescenta objetos |
| a | Alivia: tira os vértices que a imagem não justifica |
| t | Une os traços da mesma curva auxiliar num só objeto |
| j | Liga as curvas de nível interrompidas por outros símbolos e endireita as bifurcações de caminhos |
| p | Afina as posições por frações de píxel |
| m | Desarruma um pouco os vértices, mesmo que o desenho piore, volta a acertá-los e fica com o melhor: tira-os de posições de que o acerto não sai sozinho |
| k | Explica de novo, com o menor número de símbolos, as pedras, os triângulos e os traços pretos soltos que se tocam; um traço solto é uma falésia e não um caminho |
| l | Tira as curvas de nível curtas de mais para existirem, ou prolonga com elas a linha que continuavam |
| f | Acrescenta o que a imagem mostra e o mapa não tem |
| z | Relê só as zonas problemáticas, com cada píxel dividido, experimenta nelas outras soluções e fica com o que melhor desenha a imagem; repete enquanto melhorar |

O ciclo do passo `z` ajusta-se com um último argumento, por exemplo `"niveis=1,2,4 voltas=6"`; o que não se indica fica com o valor por omissão:

| Ajuste | O que é | Por omissão |
| --- | --- | --- |
| niveis | Divisões de lado de cada píxel, em cada leitura (de 1 a 8; 0 para não reler) | 1,2 |
| hipoteses | Outras soluções que se experimentam por objeto: outro símbolo, linhas unidas ou partidas | 0 (4 na ISSprOM) |
| voltas | Vezes, no máximo, que se procuram e releem as zonas | 4 |
| diferenca | Diferença de cor de um píxel errado (0 a 255) | 90 |
| minimo | Píxeis errados e seguidos que fazem uma zona | 8 |
| lado | Tamanho máximo das zonas próximas que se leem juntas, em píxeis | 110 |
| margem | Píxeis lidos à volta da zona | 64 |
| ganho | Quanto tem de descer o erro da zona, em píxeis | 2 vezes o mínimo da conferência |
| objeto | Custo de cada objeto, em píxeis errados | 1.5 |
| regra | Custo de cada coisa sem sentido num mapa, em píxeis errados | 4 |

O passo `a` deixa direitos os troços tapados por outros símbolos.

O programa grava dois mapas:

- `saida.omap`: as coordenadas contam-se do canto da imagem.
- `saida-ocad.omap`: o mesmo mapa, preparado para passar a `.ocd`. O formato OCAD não regista a posição das tramas, que se contam da origem das coordenadas; por isso o programa procura, a partir das riscas e dos pontos da imagem, onde estava essa origem e põe lá o zero. O ficheiro só é criado se houver tramas suficientes para a encontrar.

O `.ocd` obtém-se abrindo `saida-ocad.omap` no Mapper e guardando nesse formato.

### O que a medida diz e o que não diz

Desenhar um mapa conhecido e convertê-lo de novo mostra até onde chega o conversor. Não mostra o limite da imagem: nos dois primeiros casos o mapa certo reproduz a imagem quase por inteiro, por isso o que sobra são falhas da conversão.

| Imagem (300 píxeis por polegada) | Diferença sem tramas |
| --- | --- |
| Mapa conhecido, desenhado com as coordenadas exatas | 0,28% |
| Mapa conhecido, com os pontos das linhas arredondados a meio píxel | 0,43% a 0,53% |
| O mesmo, com a largura dos traços a mudar com a direção | 0,59% |
| Imagem de ensaio | 0,62% |

Uma diferença menor nem sempre é um mapa melhor. Num recorte de 700 x 500 píxeis de outro mapa conhecido:

| Conversão | Diferença sem tramas | Distância média das curvas de nível às certas | Vértices das curvas |
| --- | --- | --- | --- |
| Com o passo `a` (alívio dos vértices) | 0,54% | 0,177 píxeis | 4801 |
| Sem ele | 0,33% | 0,188 píxeis | 7732 |
| Mapa certo | cerca de 0% | 0 | 4856 |

A segunda conversão teve ainda quatro acertos a mais no fim e toques mais finos no polimento; com os mesmos acertos, a primeira fica em 0,50% e à mesma distância (0,178). Os vértices a mais seguem o ruído dos píxeis e não a linha. O mapa conhecido também tinha passado pelo alívio, o que o favorece nesta comparação.

Na imagem de ensaio veem-se as duas deformações:

- Os centros dos pontos da malha do símbolo 402 afastam-se do lugar certo 0,15 píxeis, tanto como num mapa conhecido desenhado com o arredondamento (0,14) e muito mais do que num desenhado com as coordenadas exatas (0,03).
- Um traço do mesmo símbolo não tem a mesma largura em todas as direções: a curva 102 é cerca de um quarto de píxel mais grossa a 45 graus e outro tanto mais fina a 70 graus. É o que se espera de uma ponta de caneta poligonal. As larguras medidas na metade esquerda do mapa também aproximam o desenho da imagem na metade direita.

A tabela de larguras foi medida na própria imagem, por isso os 0,59% são uma estimativa. Nenhum símbolo com largura constante reproduz esta deformação: a parte da diferença que ela causa não se tira só com um mapa mais certo, mas não está medida em separado.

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
