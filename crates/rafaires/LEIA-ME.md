# Rafaires, versão 0.1 (fase 1: janela e vista)

Mostra a imagem de um mapa e o mapa convertido, lado a lado ou um sobre o outro, para os comparar.

## Utilizar

1. Guarde o `Rafaires.exe` numa pasta e abra-o. Não precisa de instalação nem de Internet.
2. Se o Windows avisar que o programa é desconhecido, é porque ainda não tem assinatura digital: "Mais informações" e "Executar mesmo assim".
3. Abra a imagem (PNG ou JPEG) e o mapa (`.omap`), pelos botões ou arrastando os dois ficheiros para a janela.
4. O programa procura sozinho onde o mapa assenta na imagem. Se não acertar, indique a resolução e o desvio no painel Encaixe.

| Ação | Como |
| --- | --- |
| Ampliar e reduzir | Roda do rato, ou + e - |
| Deslocar | Arrastar com o botão esquerdo |
| Ver o mapa inteiro | F |
| Lado a lado, sobrepor | 1, 2 |
| Mostrar ou esconder um símbolo | Caixa ao lado do símbolo |
| Abrir imagem, abrir mapa | Ctrl+O, Ctrl+M |

Se a janela não aparecer ou ficar em branco, experimente abrir com a opção `--opengl`.

## Ainda não faz

Converter, rever, corrigir e gravar (fases seguintes), abrir `.ocd` (use o `.omap` do mesmo mapa) e mostrar os textos do mapa. As cores no ecrã são aproximadas às da impressão.

## Compilar

`cargo build --release -p rafaires`. Para Windows a partir de Linux: `--target x86_64-pc-windows-gnu`, com o `mingw-w64` instalado.
