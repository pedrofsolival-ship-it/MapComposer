#!/usr/bin/env bash
# Testa a leitura e a construção do desenho no computador, sem Android.
# Com argumentos, desenha um mapa num PNG: ./testar.sh mapa.ocd saida.png [ppp]
set -euo pipefail
raiz=$(cd "$(dirname "$0")" && pwd)
base=$raiz/app/src
saida=$(mktemp -d)
trap 'rm -rf "$saida"' EXIT
find "$base/main/java/pt/mapcomposer/visualizador/ocd" \
    "$base/main/java/pt/mapcomposer/visualizador/desenho" "$base/test" -name '*.java' > "$saida/fontes.txt"
javac -nowarn -encoding UTF-8 -d "$saida" @"$saida/fontes.txt"
if [ $# -gt 0 ]; then
    java -cp "$saida" pt.mapcomposer.visualizador.DesenharPng "$@"
else
    java -cp "$saida" pt.mapcomposer.visualizador.TesteLeitor
fi
