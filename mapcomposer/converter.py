"""Conversão de uma imagem num mapa OMAP."""

import argparse
from collections import Counter

import cv2
import numpy as np

from . import omap
from .areas import extrair_areas
from .cores import INDICE, classificar, procurar_tinta, retirar_sobrepostos
from .linhas import extrair_muros
from .pilares import completar_coberturas, extrair_pilares
from .pontos import extrair_pontos
from .superficies import dividir, extrair_superficies
from .tracos import (extrair_arvores, extrair_bordos, extrair_curvas_de_nivel, extrair_linhas_norte,
                     mascara_de_linhas)


def abrir_imagem(caminho, recorte=None):
    bruta = cv2.imread(str(caminho), cv2.IMREAD_UNCHANGED)
    if bruta is None:
        raise ValueError(f"Não foi possível abrir a imagem: {caminho}")
    if recorte:
        x, y, largura, altura = recorte
        bruta = bruta[y:y + altura, x:x + largura]
        if not bruta.size:
            raise ValueError("O recorte fica fora da imagem.")
    if bruta.ndim == 2:
        return cv2.cvtColor(bruta, cv2.COLOR_GRAY2RGB)
    if bruta.shape[2] == 4:  # transparência sobre papel branco
        alfa = bruta[:, :, 3:].astype("uint16")
        bruta = ((bruta[:, :, :3] * alfa + 255 * (255 - alfa) + 127) // 255).astype("uint8")
    return cv2.cvtColor(bruta, cv2.COLOR_BGR2RGB)


def reconhecer(rgb, ppp):
    """Devolve os objetos reconhecidos: (código, tipo, anéis em píxeis)."""
    mm = ppp / 25.4
    classes = classificar(rgb)
    base = retirar_sobrepostos(classes, mm)
    tinta = procurar_tinta(classes)
    quadrados, alongados, ocupado = extrair_pilares(rgb, classes, mm)
    com_coberturas = completar_coberturas(base, ocupado, mm)
    coberturas = extrair_areas(com_coberturas, "cobertura", mm, minimo_mm2=0.25, esquadria=True,
                               tinta=tinta, largura_mm=0.1, classes_visiveis=classes)
    abertos = extrair_areas(base, "terreno_aberto", mm, tapar_mm2=1.5, alisar_mm=0.4,
                            tolerancia_mm=0.1, esquadria=True, tinta=tinta,
                            classes_visiveis=classes)
    edificios = extrair_areas(base, "edificio", mm, esquadria=True,
                              tinta=tinta, classes_visiveis=classes)
    sem_pilares = np.where(ocupado, INDICE["cobertura"], classes)
    muros = extrair_muros(sem_pilares, mm, tinta=tinta)

    superficies = extrair_superficies(dividir(com_coberturas, mm), mm, tinta=tinta)
    objetos = [(s, "area", p) for s, p in superficies if s != "401"]
    objetos += [("401", "area", p) for p in abertos]
    objetos += [("522", "area", p) for p in coberturas]
    objetos += [("521", "area", p) for p in edificios]
    objetos += [("522.1", "ponto", [[p]]) for p in quadrados]
    objetos += [(omap.PILAR_ALONGADO, "linha", [l]) for l in alongados]
    objetos += [("515", "linha", [l]) for l in muros]

    # Linhas finas: só as que nenhum dos símbolos anteriores já desenha.
    desenhado = ocupado > 0
    for linhas, largura in (([(a, True) for p in edificios for a in p], 0.14),
                            ([(a, True) for p in coberturas for a in p], 0.10),
                            ([(l, False) for l in muros], 0.40)):
        desenhado = desenhado | mascara_de_linhas(linhas, classes.shape, (largura + 0.08) * mm)
    pontos, sob_pontos = extrair_pontos(rgb, mm)
    objetos += [(s, tipo, [l]) for s, tipo, l in extrair_bordos(rgb, desenhado | sob_pontos, mm)]
    curvas, declives = extrair_curvas_de_nivel(rgb, mm)
    objetos += [(s, "linha", [l]) for s, l in curvas]
    objetos += [("101.1", "ponto", [[p]]) for p in declives]
    norte, agua = extrair_linhas_norte(rgb, mm, sob_pontos)
    objetos += [("601.5", "linha", [l]) for l in norte]
    objetos += [("306", "linha", [l]) for l in agua]
    objetos += [(s, "ponto", [[(x, y, 0)]]) for s, x, y in extrair_arvores(classes, mm)]
    objetos += [(s, "ponto", [[(x, y, a)]]) for s, x, y, a in pontos]
    return objetos


def main():
    a = argparse.ArgumentParser(prog="mapcomposer", description=__doc__)
    a.add_argument("imagem")
    a.add_argument("destino", help="ficheiro .omap a criar")
    a.add_argument("--simbolos", required=True, help="conjunto de símbolos .omap (ISSprOM)")
    a.add_argument("--ppp", type=float, required=True, help="resolução em pontos por polegada")
    a.add_argument("--escala", type=int, default=4000)
    a.add_argument("--recorte", type=int, nargs=4, metavar=("X", "Y", "LARGURA", "ALTURA"))
    o = a.parse_args()
    objetos = reconhecer(abrir_imagem(o.imagem, o.recorte), o.ppp)
    omap.escrever(o.simbolos, o.destino, objetos, o.ppp, o.escala)
    for codigo, n in sorted(Counter(c for c, _, _ in objetos).items()):
        print(f"{codigo}: {n}")


if __name__ == "__main__":
    main()
