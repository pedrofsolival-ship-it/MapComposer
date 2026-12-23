"""Divisão do mapa em superfícies coloridas que encaixam umas nas outras.

Cada píxel fica com uma só cor de área, incluindo os que estão por baixo de traços. As
cores de baixo prolongam-se um pouco sob as de cima, na ordem em que o mapa é impresso,
para que não fiquem frestas entre polígonos ajustados em separado.
"""

import cv2
import numpy as np
from scipy.ndimage import binary_fill_holes, find_objects
from skimage.measure import find_contours, label

from .cores import INDICE, preencher
from .formas import area, regularizar

# Da cor impressa por cima para a de baixo, com o símbolo da área.
ORDEM = [
    ("roxo", "714"), ("edificio", None), ("cobertura", None), ("pavimento_transito", "501.11"),
    ("pavimento", "501.5"), ("azul", "301.1"), ("azul_30", "302.1"), ("area_interdita", "520"), ("verde", "410"), ("verde_60", "408"),
    ("verde_30", "406"), ("terreno_aberto", "401"), ("terreno_aberto_irregular", "403"),
    ("branco", "405"),
]


def dividir(base, mm, minimo_mm2=0.12):
    """Reparte todos os píxeis pelas cores de área. base: classes sem sobrepostos."""
    nucleo = np.ones((3, 3), np.uint8)
    minimo = minimo_mm2 * mm * mm
    mapa = np.full(base.shape, 255, np.uint8)
    for nome, _ in ORDEM:
        mancha = cv2.morphologyEx((base == INDICE[nome]).astype(np.uint8), cv2.MORPH_OPEN, nucleo)
        etiquetas = label(mancha, connectivity=1)
        grandes = np.bincount(etiquetas.ravel()) >= (minimo if nome != "branco" else 0.6 * minimo)
        grandes[0] = False
        mapa[grandes[etiquetas]] = INDICE[nome]
    return preencher(mapa, mapa == 255)


def extrair_superficies(mapa, mm, sobreposicao_mm=0.15, tolerancia_mm=0.045, tinta=None):
    """Devolve [(símbolo, polígono)] de baixo para cima."""
    objetos = []
    raio = int(round(sobreposicao_mm * mm))
    disco = cv2.getStructuringElement(cv2.MORPH_ELLIPSE, (2 * raio + 1,) * 2)
    acima = np.zeros(mapa.shape, bool)
    for nome, simbolo in ORDEM:
        propria = mapa == INDICE[nome]
        if simbolo and propria.any():
            # O branco imprime-se por cima das outras cores: não pode passar dos seus limites.
            mascara = propria if nome == "branco" else propria | ((cv2.dilate(propria.astype(np.uint8), disco) > 0) & acima)
            objetos += [(simbolo, p) for p in _poligonos(mascara, mm, tolerancia_mm, tinta)]
        acima |= propria
    return objetos[::-1]


def _poligonos(mascara, mm, tolerancia_mm, tinta):
    etiquetas = label(mascara, connectivity=1)
    poligonos = []
    for i, janela in enumerate(find_objects(etiquetas), 1):
        forma = etiquetas[janela] == i
        if forma.sum() < 0.1 * mm * mm:
            continue
        forma = np.pad(forma, 1)
        cheia = binary_fill_holes(forma)
        buracos = label(cheia & ~forma, connectivity=1)
        tamanhos = np.bincount(buracos.ravel())
        forma |= (tamanhos < 0.05 * mm * mm)[buracos] & (buracos > 0)
        y0, x0 = janela[0].start - 1, janela[1].start - 1
        aneis = []
        for contorno in find_contours(forma.astype(float), 0.5):
            anel = regularizar(contorno[:-1, ::-1] + (x0, y0), mm, tolerancia_mm=tolerancia_mm, tinta=tinta)
            if len(anel) >= 3 and area(anel) > 0.03 * mm * mm:
                aneis.append(anel)
        if aneis:
            aneis.sort(key=area, reverse=True)
            poligonos.append(aneis)
    return poligonos
