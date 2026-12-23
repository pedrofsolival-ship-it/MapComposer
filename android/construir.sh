#!/usr/bin/env bash
# Compila e assina o APK só com pacotes do Ubuntu, sem o Android Studio:
#   apt-get install aapt apksigner zipalign dalvik-exchange libandroid-23-java default-jdk
#
# Uso: CHAVE=/caminho/chave.jks SENHA_CHAVE=... ./construir.sh
# Todas as versões têm de ser assinadas com a mesma chave, ou o Android recusa a atualização.
set -euo pipefail
cd "$(dirname "$0")"

: "${CHAVE:?indique o ficheiro da chave de assinatura}"
: "${SENHA_CHAVE:?indique a senha da chave}"
export SENHA_CHAVE
PLATAFORMA=${PLATAFORMA:-/usr/lib/android-sdk/platforms/android-23/android.jar}
ORIGEM=app/src/main
SAIDA=build

rm -rf "$SAIDA"
mkdir -p "$SAIDA/gerado" "$SAIDA/classes"
aapt package -f -m -J "$SAIDA/gerado" -M "$ORIGEM/AndroidManifest.xml" -S "$ORIGEM/res" \
    -I "$PLATAFORMA" -F "$SAIDA/base.apk"
find "$ORIGEM/java" "$SAIDA/gerado" -name '*.java' > "$SAIDA/fontes.txt"
javac -nowarn -encoding UTF-8 -source 8 -target 8 -bootclasspath "$PLATAFORMA" \
    -d "$SAIDA/classes" @"$SAIDA/fontes.txt"
dalvik-exchange --dex --min-sdk-version=23 --output="$SAIDA/classes.dex" "$SAIDA/classes"
(cd "$SAIDA" && aapt add base.apk classes.dex > /dev/null)
zipalign -f -p 4 "$SAIDA/base.apk" "$SAIDA/alinhado.apk"
apksigner sign --ks "$CHAVE" --ks-pass env:SENHA_CHAVE \
    --out "$SAIDA/visualizador-ocd.apk" "$SAIDA/alinhado.apk"
apksigner verify "$SAIDA/visualizador-ocd.apk"
echo "Pronto: $SAIDA/visualizador-ocd.apk"
