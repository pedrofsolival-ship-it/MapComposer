"""Tanques e canais estreitos: água pouco profunda (302), com margem azul e fundo azul-claro."""

import cv2
import numpy as np
from skimage.measure import find_contours, label, regionprops

from .cores import PALETA, preencher
from .formas import regularizar
from .tracos import _circulo

MARGEM_MM = 0.18  # espessura da linha 302.6


def extrair_tanques(rgb, mm, largura_max_mm=1.2):
    """Devolve ([linha fechada pelo eixo da margem], imagem com os tanques só em azul-claro).

    Só os estreitos: nos outros, a divisão por superfícies encontra o fundo azul-claro.
    """
    cor = rgb.astype(np.int16)
    azulado = (cor[:, :, 2] - cor[:, :, 0] > 30) & (cor[:, :, 2] >= cor[:, :, 1])
    claro = azulado & (cor[:, :, 0] > 90)
    escuro = azulado & (cor[:, :, 0] < 125)
    # O fundo claro, livre da margem e das linhas que o atravessam.
    lado = max(3, int(0.3 * mm) | 1)
    fundo = cv2.morphologyEx((claro & (cor[:, :, 0] > 125)).astype(np.uint8), cv2.MORPH_CLOSE, np.ones((lado, lado), np.uint8))
    margens, apagar = [], np.zeros(rgb.shape[:2], bool)
    folga = int(0.5 * mm)
    for r in regionprops(label(fundo, connectivity=2)):
        if r.area < 0.15 * mm * mm or r.axis_major_length < 1.2 * mm or r.area / r.axis_major_length > largura_max_mm * mm:
            continue
        y0, x0 = max(r.bbox[0] - folga, 0), max(r.bbox[1] - folga, 0)
        janela = np.s_[y0:r.bbox[2] + folga, x0:r.bbox[3] + folga]
        dentro = np.zeros(rgb[janela].shape[:2], np.uint8)
        dentro[r.bbox[0] - y0:r.bbox[2] - y0, r.bbox[1] - x0:r.bbox[3] - x0] = r.image
        orla = (cv2.dilate(dentro, np.ones((5, 5), np.uint8)) > 0) & (dentro == 0)
        if escuro[janela][orla].mean() < 0.55:
            continue
        perto = cv2.dilate(dentro, cv2.getStructuringElement(cv2.MORPH_ELLIPSE, (int(0.52 * mm) | 1,) * 2)) > 0
        tudo = perto & azulado[janela] | (dentro > 0)
        # A abertura larga tira as linhas azuis que passam por cima ou que saem do tanque.
        lado = max(3, int(0.42 * mm) | 1)
        tudo = cv2.morphologyEx(tudo.astype(np.uint8), cv2.MORPH_OPEN, np.ones((3, 3), np.uint8))
        tudo = cv2.morphologyEx(np.pad(tudo, lado), cv2.MORPH_CLOSE, np.ones((lado, lado), np.uint8))[lado:-lado, lado:-lado]
        (cx, cy), (a, b), angulo = cv2.minAreaRect(np.argwhere(tudo)[:, ::-1].astype(np.float32))
        if tudo.sum() > 0.84 * (a + 1) * (b + 1):
            a, b = (max(m + 1 - MARGEM_MM * mm, 1) for m in (a, b))
            anel = [(float(x) + x0, float(y) + y0, 0) for x, y in cv2.boxPoints(((cx, cy), (a, b), angulo))]
        else:
            longe = cv2.distanceTransform(np.pad(tudo, 1), cv2.DIST_L2, 5)
            contornos = find_contours(longe, MARGEM_MM * mm / 2 + 0.5)
            if not contornos:
                continue
            c = max(contornos, key=len)[:-1, ::-1] + (x0 - 1, y0 - 1)
            anel = _circulo(c, 0.16) or regularizar(c, mm, tolerancia_mm=0.08)
        if len(anel) < 3:
            continue
        margens.append([*anel, (*anel[0][:2], 0)])
        apagar[janela] |= tudo > 0
    if not margens:
        return [], rgb
    limpa = rgb.copy()
    limpa[apagar & (rgb.max(axis=2) > 140)] = PALETA["azul_30"]
    orla = (cv2.dilate(apagar.astype(np.uint8), np.ones((5, 5), np.uint8)) > 0) & ~apagar & (rgb.max(axis=2) > 140)
    for c in range(3):  # os meios-tons à volta ficam com a cor do chão
        limpa[:, :, c][orla] = preencher(rgb[:, :, c], orla | apagar)[orla]
    return margens, limpa
