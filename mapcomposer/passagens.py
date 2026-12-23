"""Passagens a dois níveis: faixas de riscas brancas inclinadas por cima do que o mapa mostra."""

import cv2
import numpy as np
from skimage.measure import label, regionprops

from .cores import preencher
from .omap import codigo_da_passagem
from .tramas import _aneis


def extrair_passagens(rgb, mm, minimo=3):
    """Devolve ([(símbolo, polígono)], imagem sem as riscas)."""
    branco = rgb.min(axis=2) > 225
    etiquetas = label(branco, connectivity=1)
    riscas = []
    for r in regionprops(etiquetas):
        if not 0.08 * mm * mm < r.area < 2.5 * mm * mm:
            continue
        curto, longo = r.axis_minor_length, r.axis_major_length
        if 0.18 * mm < curto < 0.6 * mm and longo > 1.7 * curto and r.solidity > 0.6:
            angulo = np.arctan2(np.cos(r.orientation), np.sin(r.orientation)) % np.pi  # sentido da risca, y para baixo
            riscas.append((r.label, *r.centroid[::-1], angulo, longo))
    if len(riscas) < minimo:
        return [], rgb
    riscas = np.array(riscas)
    centros, angulos = riscas[:, 1:3], riscas[:, 3]
    dono = np.arange(len(riscas))
    vizinhos = np.zeros(len(riscas), int)
    for i in range(len(riscas)):
        torcido = np.abs((angulos - angulos[i] + np.pi / 2) % np.pi - np.pi / 2)
        u = np.array([np.cos(angulos[i]), np.sin(angulos[i])])
        d = centros - centros[i]
        ao_longo, ao_lado = np.abs(d @ u), np.abs(d[:, 0] * u[1] - d[:, 1] * u[0])
        juntos = (torcido < np.radians(17)) & (ao_lado > 0.45 * mm) & (ao_lado < 1.0 * mm) & (ao_longo < 0.6 * riscas[:, 4] + 0.3 * mm)
        vizinhos[i] = juntos.sum()
        for j in np.nonzero(juntos)[0]:
            dono[dono == dono[j]] = dono[i]
    objetos, limpa = [], rgb
    for g in np.unique(dono):
        grupo = riscas[dono == g]
        if len(grupo) < minimo:
            continue
        angulo = np.angle(np.mean(np.exp(2j * grupo[:, 3]))) / 2 % np.pi
        # Os bocados de risca que uma linha cortou pertencem à mesma faixa.
        zona = np.isin(etiquetas, grupo[:, 0]).astype(np.uint8)
        margem = int(1.2 * mm)
        elemento = cv2.getStructuringElement(cv2.MORPH_ELLIPSE, (int(0.95 * mm) | 1,) * 2)
        zona = cv2.morphologyEx(np.pad(zona, margem), cv2.MORPH_CLOSE, elemento)[margem:-margem, margem:-margem]
        perto = cv2.dilate(zona, np.ones((int(0.5 * mm) | 1,) * 2, np.uint8)) > 0
        restos = [r.label for r in regionprops(label(branco & perto, connectivity=1)) if r.area < 2.5 * mm * mm]
        tirar = np.isin(label(branco & perto, connectivity=1), restos)
        zona = cv2.morphologyEx(np.pad(((zona > 0) | tirar).astype(np.uint8), margem), cv2.MORPH_CLOSE, elemento)[margem:-margem, margem:-margem]
        # A risca tem uma orla a meio-tom, que não é a cor do chão.
        orla = cv2.dilate(tirar.astype(np.uint8), np.ones((5, 5), np.uint8)) > 0
        orla &= rgb.max(axis=2) > 140
        if limpa is rgb:
            limpa = rgb.copy()
        preto = rgb.max(axis=2) < 140
        y, x = np.nonzero(zona)
        janela = np.s_[max(y.min() - margem, 0):y.max() + margem, max(x.min() - margem, 0):x.max() + margem]
        for c in range(3):
            cheio = preencher(limpa[janela][:, :, c], orla[janela] | preto[janela])
            limpa[janela][:, :, c][orla[janela]] = cheio[orla[janela]]
        codigo = codigo_da_passagem(np.degrees(angulo))
        objetos += [(codigo, p) for p in _aneis(zona > 0, mm, 0, 0, 0.6 * mm * mm, 0.1)]
    return objetos, limpa
