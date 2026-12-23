"""Conversão de uma imagem num mapa OMAP."""

import argparse

import cv2
import numpy as np

from . import omap
from .areas import extrair_areas
from .cores import INDICE, classificar, procurar_tinta, retirar_sobrepostos
from .linhas import extrair_muros
from .pilares import completar_coberturas, extrair_pilares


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
    abertos = extrair_areas(base, "terreno_aberto", mm, tapar_mm2=1.5, alisar_mm=0.4,
                            tolerancia_mm=0.1, esquadria=True, tinta=tinta,
                            classes_visiveis=classes)
    objetos = [("401", "area", p) for p in abertos]
    objetos += [("521", "area", p) for p in extrair_areas(base, "edificio", mm, esquadria=True,
                                                            tinta=tinta, classes_visiveis=classes)]
    quadrados, alongados, ocupado = extrair_pilares(rgb, classes, mm)
    # A cobertura fica na lista antes dos edifícios.
    objetos = [("522", "area", p) for p in extrair_areas(
        completar_coberturas(base, ocupado, mm), "cobertura", mm, minimo_mm2=0.25, esquadria=True,
        tinta=tinta, largura_mm=0.1, classes_visiveis=classes)] + objetos
    objetos += [("522.1", "ponto", [[p]]) for p in quadrados]
    objetos += [(omap.PILAR_ALONGADO, "linha", [l]) for l in alongados]
    sem_pilares = np.where(ocupado, INDICE["cobertura"], classes)
    objetos += [("515", "linha", [l]) for l in extrair_muros(sem_pilares, mm, tinta=tinta)]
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
    for codigo, nome in (("521", "edifícios"), ("401", "terreno aberto"), ("522", "coberturas"), ("515", "muros"),
                         ("522.1", "pilares"), (omap.PILAR_ALONGADO, "pilares alongados")):
        print(f"{codigo} {nome}: {sum(c == codigo for c, _, _ in objetos)}")


if __name__ == "__main__":
    main()
