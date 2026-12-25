# Rafaires, versão 0.3.0

Converte a imagem de um mapa de orientação num mapa OCAD, inteira ou só a zona escolhida, e mostra os dois lado a lado.

## Converter

1. Guarde o `Rafaires.exe` numa pasta e abra-o. Não precisa de instalação nem de Internet.
2. Se o Windows avisar que o programa é desconhecido, é porque ainda não tem assinatura digital: "Mais informações" e "Executar mesmo assim".
3. Abra a imagem (PNG ou JPEG), pelo botão ou arrastando o ficheiro para a janela.
4. Carregue em "Selecionar zona" e desenhe um retângulo sobre a imagem. Uma zona pequena dá um resultado depressa.
5. Carregue em "Converter esta zona" e confirme o tipo de mapa (sprint ou floresta), a escala e a resolução.
6. Compare o resultado. Se estiver bem, use "Alargar" para uma zona maior, ou "Converter imagem inteira".
7. Carregue em "Gravar mapa" e escolha `.ocd` (OCAD 12) ou `.omap` (OpenOrienteering Mapper).

Enquanto converte, a barra mostra a etapa, a percentagem, o tempo decorrido e uma estimativa do que falta. "Cancelar" para a conversão.

Para apagar o resultado e fazer outro, carregue em "Fechar mapa" (na faixa azul ou no menu Ficheiro). Ao abrir outra imagem, o mapa da anterior também se fecha. Se ainda não estiver gravado, o programa pergunta primeiro.

**A resolução tem de estar certa**, senão os símbolos são mal lidos. Se a imagem não a indicar, o programa calcula-a pelas linhas de norte: confirme o tipo de mapa e a escala, de que o cálculo depende. Se não encontrar essas linhas, avisa.

| Ensaio | Tipo e escala | Resolução |
| --- | --- | --- |
| `machico.png` | Sprint, 1:4000 | 495,3 ppp (píxeis por polegada) |
| `mira-norte.png` | Floresta, 1:7500 | 300 ppp |

## Assinalar erros

1. Com a imagem e o mapa abertos, carregue em "Assinalar erro" (E).
2. Carregue no sítio do erro, na imagem ou no mapa. O ponto fica com um número nos dois lados.
3. No painel da direita, escolha o tipo de erro e escreva o que está mal e como devia ficar. Pode assinalar o seguinte logo a seguir; arrastar e ampliar continuam a funcionar.
4. No fim, carregue em "Exportar relatório". Fica um ficheiro `.json` com todos os pontos.

Cada ponto guarda a posição, os símbolos que lá estão, a norma, a escala, a resolução e a zona com que o mapa foi convertido, a versão do programa e um recorte de 12 x 12 mm da imagem e do mapa. Quem receber o ficheiro fica com esses recortes: tenha-o em conta se o mapa não for seu.

Para continuar mais tarde, abra a imagem e depois o relatório, em "Relatório", "Abrir relatório".

## Comandos

| Ação | Como |
| --- | --- |
| Selecionar zona, converter | Z, C |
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

Rever e corrigir (fases seguintes), converter vários mapas seguidos, abrir `.ocd` (use o `.omap` do mesmo mapa) e mostrar os textos do mapa.

## Compilar

`cargo build --release -p rafaires`. Para Windows a partir de Linux: `--target x86_64-pc-windows-gnu`, com o `mingw-w64` instalado.

Os conjuntos de símbolos vêm do OpenOrienteering Mapper, com a licença GPL 3 ou posterior (pasta `simbolos`).
