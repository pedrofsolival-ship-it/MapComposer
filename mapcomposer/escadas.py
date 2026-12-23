"""Reconhecimento de escadas: células claras seguidas, separadas por degraus à mesma distância.

Cada escada fica num só objeto linear (símbolo derivado do 532 da norma), com os bordos e os
degraus desenhados pelo símbolo.
"""

import cv2
import numpy as np

from .ajuste import _traco_em_bico
from .cores import INDICE

PASSO_MM = 0.5  # distância entre degraus no símbolo 532
TRACO_MM = 0.1  # espessura dos bordos e dos degraus


def extrair_escadas(rgb, mm, ignorar=None):
    """Devolve [(ponto inicial, ponto final, largura em mm, número de vãos)].

    Os pontos são os eixos do primeiro e do último degrau; a largura mede-se entre os eixos dos bordos.
    ignorar: píxeis de outros símbolos já reconhecidos.
    """
    claridade = rgb.max(axis=2).astype(np.float32)
    escuro = np.clip(1 - claridade / 145, 0, 1)
    # Em baixa resolução, um degrau fino tem falhas a meio-tom, por onde os vãos comunicam:
    # numa segunda passagem basta que o píxel seja mais escuro do que os vizinhos.
    marcado = claridade < 0.75 * cv2.dilate(claridade, np.ones((5, 5), np.uint8))
    if ignorar is not None:
        escuro[ignorar] = 1
    saida = []
    for traco, erro_max in ((escuro, 0.24), (np.where(marcado, 1, escuro).astype(np.float32), 0.17)):
        for s in _sequencias(_celulas(traco, mm), traco, mm):
            e = _ajustar(escuro, s, mm, erro_max)
            if e and all(_afastadas(e, outra, mm) for outra in saida):
                saida.append(e)
    return saida


def _afastadas(e, outra, mm):
    """Falso se o meio de uma das escadas cair dentro da outra."""
    for a, b in ((e, outra), (outra, e)):
        p, q = np.array(a[0]), np.array(a[1])
        d = (np.array(b[0]) + np.array(b[1])) / 2 - (p + q) / 2
        u = (q - p) / np.linalg.norm(q - p)
        if abs(d @ u) < np.linalg.norm(q - p) / 2 and abs(d @ np.array([-u[1], u[0]])) < a[2] * mm / 2:
            return False
    return True


def _celulas(escuro, mm):
    """Manchas claras pequenas cercadas de preto: centro e píxeis de cada uma."""
    _, etiquetas, medidas, centros = cv2.connectedComponentsWithStats((escuro < 0.5).astype(np.uint8), connectivity=4)
    altura, largura = escuro.shape
    saida = []
    for i in range(1, len(medidas)):
        x, y, w, h, a = medidas[i]
        if not 0.06 * mm * mm < a < 0.6 * mm * mm or max(w, h) > 1.4 * mm:
            continue
        if x == 0 or y == 0 or x + w == largura or y + h == altura:
            continue
        yy, xx = np.nonzero(etiquetas[y:y + h, x:x + w] == i)
        saida.append((centros[i], np.column_stack([xx + x, yy + y]).astype(float)))
    return saida


def _medidas(pontos, u):
    """Extensão da célula na direção u e na perpendicular."""
    v = np.array([-u[1], u[0]])
    folga = abs(u[0]) + abs(u[1])  # cada píxel tem dimensão
    return np.ptp(pontos @ u) + folga, np.ptp(pontos @ v) + folga


def _sequencias(celulas, escuro, mm):
    """Junta as células alinhadas, à distância de um degrau."""
    centros = np.array([c for c, _ in celulas]) if celulas else np.zeros((0, 2))
    pares = []
    for i in range(len(celulas)):
        perto = np.linalg.norm(centros - centros[i], axis=1)
        for j in np.nonzero((perto > 0.3 * mm) & (perto < 0.64 * mm))[0]:
            if j <= i:
                continue
            d = centros[j] - centros[i]
            u = d / perto[j]
            x, y = np.round((centros[i] + centros[j]) / 2).astype(int)
            if escuro[max(y - 1, 0):y + 2, max(x - 1, 0):x + 2].max() < 0.5:
                continue
            (a, b), (c, e) = (_medidas(celulas[k][1], u) for k in (i, j))
            # Os vãos têm a mesma largura, e o seu comprimento é o passo menos um traço.
            if abs(b - e) > 0.16 * mm or min(b, e) < 0.22 * mm or max(abs(a - perto[j]), abs(c - perto[j])) > 0.2 * mm:
                continue
            if len(celulas[i][1]) < 0.62 * a * b or len(celulas[j][1]) < 0.62 * c * e:
                continue
            pares.append((abs(b - e) + abs(a - c), i, int(j), u))
    ligacoes = {}
    for _, i, j, u in sorted(pares, key=lambda p: p[0]):
        for k, sentido in ((i, u), (j, -u)):
            if any(abs(w @ sentido) < 0.95 or w @ sentido > 0 for _, w in ligacoes.get(k, [])):
                break  # já está noutra escada, com outra direção
        else:
            ligacoes.setdefault(i, []).append((j, u))
            ligacoes.setdefault(j, []).append((i, -u))
    vistas, saida = set(), []
    for k in ligacoes:
        if k in vistas or len(ligacoes[k]) > 1:
            continue
        fila = [k]
        while True:
            vistas.add(fila[-1])
            seguintes = [j for j, _ in ligacoes[fila[-1]] if j not in vistas]
            if not seguintes:
                break
            fila.append(seguintes[0])
        saida.append([celulas[i] for i in fila])
    return saida


def _ajustar(escuro, celulas, mm, erro_max=0.24):
    """Posição, direção e medidas com que a escada desenhada mais se parece com a imagem."""
    n = len(celulas)
    centros = np.array([c for c, _ in celulas])
    eixo = centros[-1] - centros[0]
    u = eixo / np.linalg.norm(eixo)
    comprido = np.linalg.norm(eixo) * n / (n - 1)
    largo = np.mean([_medidas(p, u)[1] for _, p in celulas]) + 0.08 * mm
    x = np.array([*centros.mean(0), np.arctan2(u[1], u[0]), comprido, largo])

    raio = int(np.hypot(comprido, largo) / 2 + 4)
    a = np.round(x[:2]).astype(int) - raio
    b = a + 2 * raio + 1
    if a.min() < 0 or b[0] > escuro.shape[1] or b[1] > escuro.shape[0]:
        return None
    janela = escuro[a[1]:b[1], a[0]:b[0]]
    # Para lá dos bordos pode haver muros ou edifícios: só conta o interior e os próprios traços.
    zona = _pintar(janela.shape, a, [_retangulo(x, 0.5 * TRACO_MM * mm)]) > 0.5

    def erro(y):
        return float(np.abs(_pintar(janela.shape, a, _tracos(y, n, mm)) - janela)[zona].sum())
    melhor = erro(x)
    passos = np.array([1, 1, np.radians(3), 1, 1.0])
    for _ in range(4):
        mudou = True
        while mudou:
            mudou = False
            for i in range(5):
                for s in (1, -1):
                    y = x.copy()
                    y[i] += s * passos[i]
                    e = erro(y)
                    if e < melhor - 0.02:
                        x, melhor, mudou = y, e, True
        passos /= 2
    comprido, largo = x[3] / mm, x[4] / mm
    if melhor > erro_max * zona.sum() or not 0.3 < largo < 1.4:
        return None
    meio = np.array([np.cos(x[2]), np.sin(x[2])]) * x[3] / 2
    return tuple(x[:2] - meio), tuple(x[:2] + meio), largo, n


def _retangulo(x, folga=0.0):
    u = np.array([np.cos(x[2]), np.sin(x[2])]) * (x[3] / 2 + folga)
    v = np.array([-np.sin(x[2]), np.cos(x[2])]) * (x[4] / 2 + folga)
    return x[:2] + np.array([-u - v, u - v, u + v, -u + v])


def _tracos(x, n, mm):
    p, q, r, s = _retangulo(x)
    linhas = [(p, q), (s, r)] + [(p + (q - p) * k / n, s + (r - s) * k / n) for k in range(n + 1)]
    return [_traco_em_bico(a, b, 2 * b - a, TRACO_MM * mm)[0] for a, b in linhas]


def _pintar(forma, origem, poligonos):
    tela = np.zeros((forma[0] * 4, forma[1] * 4), np.uint8)
    for p in poligonos:
        cv2.fillPoly(tela, [np.round(((p - origem + 0.5) * 4 - 0.5) * 16).astype(np.int32)], 255, shift=4)
    return cv2.resize(tela, forma[::-1], interpolation=cv2.INTER_AREA) / 255


def segue_a_norma(escada, mm):
    """O símbolo só desenha o número certo de degraus se a distância entre eles for perto da normal."""
    p, q, _, n = escada
    return round(np.hypot(q[0] - p[0], q[1] - p[1]) / mm / PASSO_MM) == n


def linha_da_escada(escada, mm):
    """Linha do objeto: passa meio traço para lá do primeiro e do último degrau."""
    p, q, _, _ = escada
    p, q = np.array(p), np.array(q)
    u = (q - p) / np.linalg.norm(q - p) * TRACO_MM / 2 * mm
    return [(*(p - u), 0), (*(q + u), 0)]


def tracos_da_escada(escada, mm):
    """Bordos e degraus como linhas de dois pontos."""
    p, q, largo, n = escada
    p, q = np.array(p), np.array(q)
    d = q - p
    v = np.array([-d[1], d[0]]) / np.linalg.norm(d) * largo * mm / 2
    linhas = [(p - v, q - v), (p + v, q + v)] + [(p + d * k / n - v, p + d * k / n + v) for k in range(n + 1)]
    return [[(*a, 0), (*b, 0)] for a, b in linhas]


def unir_sob_escadas(base, escadas, mm):
    """Por baixo dos degraus continua a cor que se vê nos vãos (altera `base`)."""
    for p, q, largo, _ in escadas:
        p, q = np.array(p), np.array(q)
        u = (q - p) / np.linalg.norm(q - p) * TRACO_MM / 2 * mm
        v = np.array([-u[1], u[0]]) / (TRACO_MM / 2) * (largo - TRACO_MM) / 2
        cantos = np.array([p + u - v, q - u - v, q - u + v, p + u + v])
        x0, y0 = np.maximum(np.floor(cantos.min(0)).astype(int), 0)
        x1, y1 = np.ceil(cantos.max(0)).astype(int) + 1
        janela = base[y0:y1, x0:x1]
        dentro = np.zeros(janela.shape, np.uint8)
        cv2.fillPoly(dentro, [np.round((cantos - (x0, y0)) * 16).astype(np.int32)], 1, shift=4)
        cores = janela[(dentro > 0) & (janela != INDICE["preto"])]
        if len(cores):
            janela[dentro > 0] = np.bincount(cores).argmax()
