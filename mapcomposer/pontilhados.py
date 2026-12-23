"""Linhas de pontos: sulcos (108, castanho) e bordos de passagens inferiores (512.2, preto)."""

import cv2
import numpy as np
from scipy.spatial import cKDTree
from skimage.measure import label, regionprops

from .cores import preencher
from .curvas import ajustar_linha

# Símbolo, distância entre pontos (mínima e máxima, mm), lado de cada ponto (mm).
LINHAS = [("108", (0.42, 0.72), (0.10, 0.56)), ("512.2", (0.34, 0.62), (0.12, 0.36))]


def extrair_pontilhados(rgb, mm, minimo=4):
    """Devolve ([(símbolo, linha)], imagem sem os pontos)."""
    cor = rgb.astype(np.int16)
    castanho = (cor[:, :, 0] > 120) & (cor[:, :, 2] < 95) & (cor[:, :, 1] > 70) & (cor[:, :, 0] - cor[:, :, 1] > 68)
    objetos, apagar = [], np.zeros(rgb.shape[:2], bool)
    for (simbolo, passo, lado), tinta in zip(LINHAS, (castanho, rgb.max(axis=2) < 120)):
        etiquetas = label(tinta, connectivity=2)
        pontos, donos = [], []
        for r in regionprops(etiquetas):
            h, w = r.bbox[2] - r.bbox[0], r.bbox[3] - r.bbox[1]
            if max(h, w) <= lado[1] * mm and min(h, w) >= lado[0] * mm and max(h, w) <= 1.8 * min(h, w) and r.area > 0.45 * h * w:
                pontos.append(r.centroid[::-1])
                donos.append((r.label, r.area))
        if len(pontos) < minimo:
            continue
        pontos, areas = np.array(pontos), np.array([a for _, a in donos], float)
        for serie in _series(pontos, areas, passo[0] * mm, passo[1] * mm):
            if len(serie) < minimo:
                continue
            p = pontos[serie]
            passos = np.linalg.norm(np.diff(p, axis=0), axis=1)
            if passos.std() > 0.16 * passos.mean() + 0.3:
                continue
            p = _prolongar(_prolongar(p, tinta)[::-1], tinta)
            u = (p[0] - p[1], p[-1] - p[-2])
            densa = np.vstack([p[:1] + 0.1 * u[0], p, p[-1:] + 0.1 * u[1]])
            t = np.concatenate([[0], np.cumsum(np.linalg.norm(np.diff(densa, axis=0), axis=1))])
            s = np.linspace(0, t[-1], int(t[-1]))
            densa = np.column_stack([np.interp(s, t, densa[:, k]) for k in (0, 1)])
            objetos.append((simbolo, ajustar_linha(densa, mm, tolerancia_mm=0.08)))
            apagar |= np.isin(etiquetas, [donos[i][0] for i in serie])
    if not objetos:
        return [], rgb
    apagar = cv2.dilate(apagar.astype(np.uint8), np.ones((5, 5), np.uint8)) > 0
    limpa = np.dstack([preencher(rgb[:, :, c], apagar) for c in range(3)])
    return objetos, limpa


def _prolongar(p, tinta):
    """Acrescenta no fim os pontos que tocam noutro traço: há tinta no sítio previsto e um intervalo antes."""
    def cheio(q):
        x, y = np.round(q).astype(int)
        janela = tinta[max(y - 1, 0):y + 2, max(x - 1, 0):x + 2]
        return janela.mean() if janela.size else 0

    p = list(p)
    for _ in range(12):
        passo = (p[-1] - p[max(-4, -len(p))]) / (min(4, len(p)) - 1)
        if cheio(p[-1] + passo) < 0.75 or cheio(p[-1] + passo / 2) > 0.35:
            break
        p.append(p[-1] + passo)
    return np.array(p)


def _series(pontos, areas, perto, longe):
    """Encadeia pontos do mesmo tamanho, a distâncias parecidas e sem quinas apertadas."""
    pares = [[] for _ in pontos]
    for i, j in cKDTree(pontos).query_pairs(longe):
        if np.linalg.norm(pontos[i] - pontos[j]) >= perto and max(areas[i], areas[j]) < 2.2 * min(areas[i], areas[j]):
            pares[i].append(j)
            pares[j].append(i)

    def seguinte(a, b, usados):
        u = pontos[b] - pontos[a]
        melhor = None
        for c in pares[b]:
            v = pontos[c] - pontos[b]
            cosseno = u @ v / (np.linalg.norm(u) * np.linalg.norm(v))
            if c not in usados and cosseno > 0.8 and (melhor is None or cosseno > melhor[0]):
                melhor = (cosseno, c)
        return None if melhor is None else melhor[1]

    usados, series = set(), []
    for i in range(len(pontos)):
        if i in usados:
            continue
        melhor = []
        for j in pares[i]:
            if j in usados:
                continue
            serie = [i, j]
            for _ in range(2):
                while (c := seguinte(serie[-2], serie[-1], usados | set(serie))) is not None:
                    serie.append(c)
                serie.reverse()
            if len(serie) > len(melhor):
                melhor = serie
        if len(melhor) >= 3:
            usados |= set(melhor)
            series.append(melhor)
    return series
