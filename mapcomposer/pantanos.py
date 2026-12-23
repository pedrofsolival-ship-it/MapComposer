"""Pântanos: riscas azuis horizontais, curtas e a distâncias regulares, que formam uma só área."""

import cv2
import numpy as np
from skimage.measure import label, regionprops

from .cores import preencher
from .tramas import _aneis

# Símbolo, distância entre riscas e espessura mínima de cada uma, em mm.
RISCAS = [("308", 0.38, 0.0), ("307.1", 0.50, 0.2)]


def extrair_pantanos(rgb, mm):
    """Devolve ([(símbolo, polígono)], imagem sem as riscas)."""
    cor = rgb.astype(np.int16)
    azul = (cor[:, :, 2] - cor[:, :, 0] > 70) & (cor[:, :, 2] >= cor[:, :, 1] - 5)
    caixas = np.array([r.bbox for r in regionprops(label(azul, connectivity=1))
                       if r.bbox[2] - r.bbox[0] < 0.36 * mm and 0.3 * mm < r.bbox[3] - r.bbox[1] < 60 * mm], float).reshape(-1, 4)
    objetos, limpa = [], rgb
    for simbolo, passo, altura in RISCAS:
        serie = caixas[(caixas[:, 2] - caixas[:, 0] >= altura * mm)] if altura else caixas
        serie = serie[[_tem_par(c, serie, passo * mm) for c in serie]] if len(serie) else serie
        if len(serie) < 6:
            continue
        zona = np.zeros(rgb.shape[:2], np.uint8)
        for y0, x0, y1, x1 in serie:
            meio, folga = (y0 + y1) / 2, 0.5 * passo * mm + 1
            zona[max(int(meio - folga), 0):int(meio + folga) + 1, max(int(x0 - 0.2 * mm), 0):int(x1 + 0.2 * mm)] = 1
        margem = int(1.2 * mm)
        elemento = cv2.getStructuringElement(cv2.MORPH_ELLIPSE, (int(0.9 * mm) | 1,) * 2)
        zona = cv2.morphologyEx(np.pad(zona, margem), cv2.MORPH_CLOSE, elemento)[margem:-margem, margem:-margem]
        etiquetas = label(zona, connectivity=1)
        dona = etiquetas[((serie[:, 0] + serie[:, 2]) / 2).astype(int), ((serie[:, 1] + serie[:, 3]) / 2).astype(int)]
        for r in regionprops(etiquetas):
            minhas = serie[dona == r.label]
            if len(minhas) < 5 or np.ptp(minhas[:, 0]) < 2.5 * passo * mm:
                zona[etiquetas == r.label] = 0
        if not zona.any():
            continue
        # Só se apagam as riscas: uma linha de norte ou de água que atravesse a área é mais alta.
        dentro = cv2.dilate(zona, np.ones((int(0.3 * mm) | 1,) * 2, np.uint8)) > 0
        marcas = label(azul & dentro, connectivity=1)
        baixas = np.zeros(marcas.max() + 1, bool)
        for r in regionprops(marcas):
            baixas[r.label] = r.bbox[2] - r.bbox[0] < 0.36 * mm
        riscas = cv2.dilate(baixas[marcas].astype(np.uint8), np.ones((5, 3), np.uint8)) > 0
        riscas &= (rgb.max(axis=2) > 130) & ~(azul & ~baixas[marcas])
        if limpa is rgb:
            limpa = rgb.copy()
        for c in range(3):
            limpa[:, :, c] = preencher(limpa[:, :, c], riscas)
        objetos += [(simbolo, p) for p in _aneis(zona > 0, mm, 0, 0, 0.8 * mm * mm)]
        caixas = np.array([c for c in caixas if not any((c == s).all() for s in serie)]).reshape(-1, 4)
    return objetos, limpa


def _tem_par(caixa, serie, passo):
    """Há outra risca, à distância certa, por cima ou por baixo desta?"""
    distancia = np.abs((serie[:, 0] + serie[:, 2] - caixa[0] - caixa[2]) / 2)
    comum = np.minimum(serie[:, 3], caixa[3]) - np.maximum(serie[:, 1], caixa[1])
    lado = np.minimum(serie[:, 3] - serie[:, 1], caixa[3] - caixa[1])
    return bool(((np.abs(distancia - passo) < 0.14 * passo + 0.5) & (comum > 0.15 * lado)).any())
