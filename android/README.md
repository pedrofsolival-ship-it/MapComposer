# Visualizador OCD para Android

Aplicação que abre ficheiros OCAD (`.ocd`) e mostra o mapa, com ampliação, deslocação e barra de escala. Só visualiza: não altera os ficheiros. Não usa a Internet nem pede permissões.

## O que suporta

| Tema | Estado |
| --- | --- |
| Android | 6.0 ou superior |
| Versões do formato | 12 e 2018, verificadas com mapas reais; 9 a 11, só com ficheiros de teste criados pelo código |
| Símbolos | pontos, linhas (tracejadas, duplas, com símbolos), áreas (tramas, padrões, contornos), textos e retângulos |
| Não mostra | imagens de fundo, imagens incorporadas e objetos sem símbolo |

Os tipos de letra que não existam no dispositivo são substituídos.

## Compilar e testar

Não é preciso o Android Studio. Em Ubuntu 24.04:

```sh
sudo apt-get install aapt apksigner zipalign dalvik-exchange libandroid-23-java default-jdk
./testar.sh                              # testes, no computador
./testar.sh mapa.ocd saida.png 300       # desenha um mapa num PNG a 300 ppp
CHAVE=/caminho/chave.jks SENHA_CHAVE=... ./construir.sh
```

O APK fica em `build/visualizador-ocd.apk`. A chave de assinatura não está no repositório: sem a mesma chave, o Android não aceita atualizar uma instalação existente. Em cada versão nova, aumentar `versionCode` em `app/src/main/AndroidManifest.xml`.

## Organização

- `ocd/`: leitura do formato. Não depende do Android.
- `desenho/`: aplica os símbolos aos objetos e obtém formas simples, por ordem de cor. Não depende do Android.
- `Desenhador`, `VistaMapa` e `Principal`: desenho, gestos e ecrã no Android.
