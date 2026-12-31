# Rafaires, versão 0.6.0

Converte a imagem de um mapa de orientação num mapa OCAD, inteira ou só a zona escolhida, e mostra os dois lado a lado. Também converte de seguida todas as imagens de uma pasta.

## Converter

1. Guarde o `Rafaires.exe` numa pasta e abra-o. Não precisa de instalação nem de Internet.
2. Se o Windows avisar que o programa é desconhecido, é porque ainda não tem assinatura digital: "Mais informações" e "Executar mesmo assim".
3. Abra a imagem (PNG ou JPEG), pelo botão ou arrastando o ficheiro para a janela.
4. Carregue em "Selecionar zona" e desenhe um retângulo sobre a imagem. Uma zona pequena dá um resultado depressa.
5. Carregue em "Converter esta zona" e confirme o tipo de mapa (sprint ou floresta), a escala, o modo e a resolução.
6. Compare o resultado. Se estiver bem, use "Alargar" para uma zona maior, ou "Converter imagem inteira".
7. Carregue em "Gravar mapa" e escolha `.ocd` (OCAD 12) ou `.omap` (OpenOrienteering Mapper).

Enquanto converte, a barra mostra a etapa, a percentagem, o tempo decorrido e uma estimativa do que falta. "Cancelar" para a conversão.

Para apagar o resultado e fazer outro, carregue em "Fechar mapa" (na faixa azul ou no menu Ficheiro). Ao abrir outra imagem, o mapa da anterior também se fecha. Se ainda não estiver gravado, o programa pergunta primeiro.

No fim, a barra de baixo diz o tempo, o erro (píxeis diferentes da imagem, sem contar as riscas e os pontos das áreas), os objetos e a resolução.

| Modo | Para quê |
| --- | --- |
| Final | O melhor resultado. Uma imagem inteira demora de poucos minutos a cerca de meia hora |
| Rápido | Um rascunho: no sprint, em cerca de metade do tempo; na floresta, o ganho é menor. O erro é um pouco maior |

**A resolução tem de estar certa**, senão os símbolos são mal lidos. Se a imagem não a indicar, o programa calcula-a pelas linhas de norte: confirme o tipo de mapa e a escala, de que o cálculo depende. Nos mapas de sprint, confirma-a ainda pelo tamanho dos símbolos antes de converter. Se não encontrar essas linhas, avisa.

| Ensaio | Tipo e escala | Resolução |
| --- | --- | --- |
| `machico.png` | Sprint, 1:4000 | 495,3 ppp (píxeis por polegada) |
| `mira-norte.png` | Floresta, 1:7500 | 300 ppp |

Para gravar só as curvas de nível, ligue "Só curvas de nível" nas opções da conversão. O programa lê o mapa todo na mesma, por isso não acaba mais depressa.

## Ajustar a imagem

Carregue em "Ajustar" (A). O ficheiro da imagem nunca muda: os ajustes ficam guardados neste computador e voltam quando abrir a mesma imagem, mesmo com outro nome. "Anular" (Ctrl+Z) desfaz a última alteração e "Repor a original" desfaz todas.

| Para | Como |
| --- | --- |
| Pôr a imagem direita | "Endireitar por uma linha" e arraste ao longo de uma linha que devia estar ao alto ou ao baixo, como uma linha de norte. Também pode escrever o ângulo |
| Corrigir proporções | Escreva a largura em relação à altura. Se o ficheiro disser resoluções diferentes nos dois sentidos, o programa corrige isto sozinho ao abrir |
| Usar só uma parte | "Desenhar a área" e puxe os lados e os cantos. "Esconder o que fica de fora" mostra só essa parte; nada se apaga |
| Saber a resolução | "Medir uma distância", arraste entre dois pontos de que saiba a distância e escreva-a, em milímetros no papel ou metros no terreno |
| Juntar a imagem a um mapa | "Alinhar por pontos" e carregue no mesmo sítio dos dois lados, em dois sítios afastados ou mais |

Rodar em ângulo ou esticar volta a calcular os píxeis, e as linhas ficam um pouco menos nítidas. Os quartos de volta e o recorte não têm esse efeito. Com erros assinalados, a imagem não se pode ajustar: exporte e feche primeiro o relatório.

Ao converter uma pasta, cada imagem leva os ajustes que já lhe tenha feito.

## Converter uma pasta

1. Carregue em "Pasta" e escolha a pasta, ou arraste-a para a janela.
2. Escolha o tipo de mapa, a escala e o modo, que são iguais para todas as imagens da pasta.
3. Deixe "Descobrir em cada imagem" ligado, ou desligue-o para indicar a resolução.
4. Carregue em "Converter". A tabela mostra o andamento de cada mapa; convertem-se dois de cada vez.
5. "Ver" abre a imagem e o mapa lado a lado, para comparar e assinalar erros.

Os `.ocd` ficam na subpasta `convertidos`, com um `resumo.csv` que abre no Excel; os `.omap` ficam em `convertidos/detalhes`. Uma imagem que falhe não para as outras. Pode parar e continuar noutro dia: os mapas já convertidos no mesmo modo não se repetem, e um `.ocd` substituído guarda-se em `detalhes`.

## Ajustar o repasse

Depois da primeira conversão, o programa volta a ler as zonas em que o mapa mais difere da imagem. Em "Repasse das zonas com mais erro", nas opções da conversão, ajustam-se as voltas, as zonas por volta, as hipóteses por objeto, as divisões do píxel e o erro em que pode parar. "Repor os valores normais" volta ao início.

## Rever o mapa e assinalar os erros

1. Abra a imagem e o mapa convertido, ou converta a imagem, e carregue em "Rever mapa" (R).
2. O programa mostra uma zona de cada vez, com o correto (a imagem) à esquerda e o convertido à direita. As zonas em branco não aparecem. Uma cruz marca, no outro lado, o sítio onde está o rato.
3. Se houver um erro, carregue nele, em qualquer dos lados. No painel da direita, escolha o tipo e escreva "O que está mal" e "Como devia ser". Enter passa ao campo seguinte. Se souber qual é o símbolo certo da norma, procure-o pelo nome ou pelo número.
4. Carregue em "Zona seguinte" (Espaço) quando tiver visto tudo.
5. No fim, carregue em "Exportar relatório". Fica um ficheiro `.json` com todos os pontos.

Para tirar dúvidas, segure a tecla X: a imagem e o mapa trocam de lado enquanto a segura.

O relatório guarda-se sozinho. Pode fechar o programa a meio: ao abrir a mesma imagem, os pontos voltam, e "Rever mapa" continua nas zonas por ver. "Fechar relatório", no menu "Relatório", apaga-os para começar de novo.

Para marcar um erro solto, sem percorrer o mapa, use "Assinalar erro" (E).

Cada ponto guarda a posição, os símbolos que lá estão, a norma, a escala, a resolução, o modo, o repasse e a zona com que o mapa foi convertido, a versão do programa e um recorte de 12 x 12 mm da imagem e do mapa. Quem receber o ficheiro fica com esses recortes: tenha-o em conta se o mapa não for seu.

## Comandos

| Ação | Como |
| --- | --- |
| Selecionar zona, converter | Z, C |
| Ajustar a imagem, anular | A, Ctrl+Z |
| Rever mapa | R |
| Zona seguinte, zona anterior | Espaço, Backspace |
| Trocar os lados | Segurar X |
| Assinalar erro | E |
| Gravar | Ctrl+S |
| Ampliar e reduzir | Roda do rato, ou + e - |
| Deslocar | Arrastar com o botão esquerdo |
| Ver o mapa inteiro | F |
| Lado a lado, sobrepor | 1, 2 |
| Mostrar ou esconder um símbolo | Caixa ao lado do símbolo |
| Abrir imagem, abrir mapa | Ctrl+O, Ctrl+M |

Ao abrir, o programa experimenta até três modos de desenho e escreve o que acontece em `rafaires-registo.txt`, na mesma pasta. Se a janela ficar em branco, experimente a opção `--opengl` ou `--sem-placa`.

## A saber

- Os textos e os logótipos fora do mapa também são lidos como símbolos. Escolher uma zona evita-o.
- Numa zona de floresta, as riscas e os pontos das áreas podem ficar um pouco deslocados no `.ocd`. O programa avisa quando acontece.
- As cores no ecrã são aproximadas às da impressão.

## Ainda não faz

Corrigir o mapa (fases seguintes), ler `.ocd` (ao abrir um, abre o `.omap` com o mesmo nome, se estiver na mesma pasta ou em `detalhes`) e mostrar os textos do mapa.

## Compilar

`cargo build --release -p rafaires`. Para Windows a partir de Linux: `--target x86_64-pc-windows-gnu`, com o `mingw-w64` instalado.

Os conjuntos de símbolos vêm do OpenOrienteering Mapper, com a licença GPL 3 ou posterior (pastas `simbolos` e `../issprom/simbolos`).
