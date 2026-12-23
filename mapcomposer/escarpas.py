"""Escarpas transponíveis (202.1): traço de 0,30 mm com riscos a cada 0,75 mm, só de um lado.

O traço e os riscos têm espessuras parecidas e confundem-se com muros e com os pontos deles: por
isso reconhecem-se antes. As intransponíveis (201, 0,50 mm) saem dos muros grossos, em `significado`.
"""

import cv2
import numpy as np
from scipy.ndimage import distance_transform_edt
from skimage.measure import label, regionprops
from skimage.morphology import skeletonize

from .cores import preencher
from .curvas import ajustar_linha, centrar
from .linhas import juntar, podar, tracar
from .significado import _com_divisoes, _divisoes_nas_quinas, _Linha
from .taludes import separar_taludes

LARGURA_MM = (0.22, 0.37)  # espessura do traço; o de um muro ou de uma vedação tem 0,40 mm
PASSO_MM = 0.75


def extrair_escarpas(rgb, mm):
    """Devolve ([linha], imagem sem elas)."""
    preto = (rgb.max(axis=2) < 110).astype(np.uint8)
    disco = cv2.getStructuringElement(cv2.MORPH_ELLIPSE, (int(0.25 * mm) | 1,) * 2)
    traco = cv2.morphologyEx(preto, cv2.MORPH_OPEN, disco)  # os riscos (0,18 mm) são mais finos do que o disco
    riscos = _riscos(preto, traco, mm)
    if len(riscos) < 4:
        return [], rgb
    raio = distance_transform_edt(np.pad(traco, 1))[1:-1, 1:-1]
    caminhos = juntar(podar(tracar(skeletonize(traco > 0)), raio), raio)
    linhas = [(np.array(c, float)[:, ::-1], np.ones(len(c), bool), 0.0) for c in caminhos if len(c) > 1.6 * mm]
    achadas, _ = separar_taludes(linhas + [(r, np.ones(len(r), bool), 0.0) for r in riscos], mm)
    escarpas, apagar = [], np.zeros(preto.shape, np.uint8)
    for _, pontos, _ in achadas:
        centrados, esquerda, direita, validos = centrar(pontos, rgb, (0, 0, 0))
        if not LARGURA_MM[0] * mm < np.percentile(esquerda + direita, 40) < LARGURA_MM[1] * mm:
            continue
        linha = _Linha(ajustar_linha(centrados, mm, validos))
        vistos, seus = [], []
        for r in riscos:
            s, d = linha.pe(r[0])
            if abs(d) < 0.4 * mm and linha.pe(r[-1])[1] > 0.35 * mm:
                seus.append(r)
                if 0 < s < linha.total:
                    vistos.append(s)
        # Numa vedação os riscos vêm aos pares: faltam muitos dos que uma escarpa teria.
        if len(vistos) < 0.75 * linha.total / (PASSO_MM * mm):
            continue
        escarpas.append(_com_divisoes(linha, _divisoes_nas_quinas("202.1", linha, sorted(vistos), mm)))
        for r in seus:
            cv2.polylines(apagar, [np.round(r).astype(np.int32)], False, 1, int(0.34 * mm))
        cv2.polylines(apagar, [np.round(pontos).astype(np.int32)], False, 1, int(0.6 * mm))
    if not escarpas:
        return [], rgb
    # Só se apaga o preto e os meios-tons da orla dele.
    apagar = (apagar > 0) & (cv2.dilate(preto, np.ones((5, 5), np.uint8)) > 0)
    fundo = apagar | (cv2.dilate(preto, np.ones((3, 3), np.uint8)) > 0)
    limpa = rgb.copy()
    for c in range(3):
        limpa[:, :, c][apagar] = preencher(rgb[:, :, c], fundo)[apagar]
    return escarpas, limpa


def _riscos(preto, traco, mm):
    """Traços curtos encostados a um traço mais largo: [pontos da base à ponta]."""
    distancia = distance_transform_edt(traco == 0)
    achados = []
    for r in regionprops(label(preto & (distancia > 1.5), connectivity=2)):
        if not 0.03 * mm * mm < r.area < 0.2 * mm * mm:
            continue
        (cx, cy), (a, b), angulo = cv2.minAreaRect(r.coords[:, ::-1].astype(np.float32))
        a, b, angulo = a + 1, b + 1, np.radians(angulo)
        if a < b:
            a, b, angulo = b, a, angulo + np.pi / 2
        if not 0.25 * mm < a < 0.8 * mm or not 0.11 * mm < r.area / a < 0.27 * mm:
            continue
        u = np.array([np.cos(angulo), np.sin(angulo)]) * a / 2
        base, ponta = sorted(((cx, cy) - u, (cx, cy) + u), key=lambda p: _em(distancia, p))
        if _em(distancia, base) < 3.5 and _em(distancia, ponta) > 0.2 * mm:
            n = int(a) + 3
            achados.append(base + (ponta - base) * np.linspace(-0.12, 1, n)[:, None])
    return achados


def _em(campo, p):
    x, y = np.clip(np.round(p).astype(int), 0, np.array(campo.shape[::-1]) - 1)
    return campo[y, x]
