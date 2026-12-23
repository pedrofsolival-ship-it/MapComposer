"""Ajuste de linhas desenhadas: eixo com precisão inferior ao píxel, cantos vivos e curvas."""

import numpy as np
from scipy.ndimage import map_coordinates, median_filter

from .formas import CURVA


def direcoes(pontos, meio=4):
    """Direção unitária em cada ponto, pela corda entre vizinhos."""
    n = len(pontos)
    a, b = np.maximum(np.arange(n) - meio, 0), np.minimum(np.arange(n) + meio, n - 1)
    d = pontos[b] - pontos[a]
    return d / np.maximum(np.linalg.norm(d, axis=1), 1e-9)[:, None]


def medir_traco(pontos, rgb, cor, alcance=11):
    """Afastamento do eixo e larguras de cada lado, em píxeis, com os meios-tons.

    Devolve (desvio, esquerda, direita). O sentido positivo é a normal (-dy, dx).
    """
    pontos = np.asarray(pontos, float)
    u = direcoes(pontos)
    normal = np.column_stack([-u[:, 1], u[:, 0]])
    passo = 0.5
    s = np.arange(0, alcance + passo, passo)
    distancia = np.abs(rgb.astype(np.float32) - np.array(cor, np.float32)).max(2)

    def lado(sinal):
        xy = pontos[:, None] + sinal * s[None, :, None] * normal[:, None]
        d = map_coordinates(distancia, [xy[..., 1], xy[..., 0]], order=1, mode="nearest")
        # O fundo é onde a cor deixa de se afastar da cor do traço.
        sobe = (np.diff(d, axis=1) > 3) | (d[:, 1:] < 70)
        k = np.minimum(np.cumprod(sobe, axis=1).sum(1), len(s) - 1)
        fundo = np.maximum(d[np.arange(len(d)), k], 30)
        cobre = np.clip(1 - d / fundo[:, None], 0, 1) * (np.arange(len(s)) <= k[:, None])
        return (cobre.sum(1) - cobre[:, 0] / 2) * passo
    direita, esquerda = lado(1), lado(-1)
    return (direita - esquerda) / 2, esquerda, direita


def centrar(pontos, rgb, cor):
    """Põe os pontos no eixo do traço. Devolve (pontos, esquerda, direita, válidos)."""
    pontos = np.asarray(pontos, float)
    desvio, esquerda, direita = medir_traco(pontos, rgb, cor)
    largura = esquerda + direita
    tipica = np.median(largura)
    validos = np.abs(largura - tipica) < 0.35 * tipica + 0.3
    if len(pontos) >= 5:
        desvio = median_filter(desvio, 5, mode="nearest")
    u = direcoes(pontos)
    normal = np.column_stack([-u[:, 1], u[:, 0]])
    return pontos + normal * (np.clip(desvio, -2, 2) * validos)[:, None], esquerda, direita, validos


def _reta(p):
    c = p.mean(0)
    u = np.linalg.svd(p - c, full_matrices=False)[2][0]
    return c, u if u @ (p[-1] - p[0]) >= 0 else -u


def _retas(janelas):
    """Retas ajustadas a muitas janelas (n, k, 2) de uma vez: ((centro, direção), erro máximo)."""
    c = janelas.mean(1)
    d = janelas - c[:, None]
    xx, yy, xy = (d[..., 0] ** 2).sum(1), (d[..., 1] ** 2).sum(1), (d[..., 0] * d[..., 1]).sum(1)
    t = 0.5 * np.arctan2(2 * xy, xx - yy)
    u = np.column_stack([np.cos(t), np.sin(t)])
    u *= np.where((u * (janelas[:, -1] - janelas[:, 0])).sum(1) < 0, -1, 1)[:, None]
    erro = np.abs(d[..., 1] * u[:, None, 0] - d[..., 0] * u[:, None, 1]).max(1)
    return (c, u), erro


def _cruzar(r, s):
    (p, u), (q, v) = r, s
    det = u[0] * v[1] - u[1] * v[0]
    if abs(det) < 0.2:
        return None
    d = q - p
    return p + u * (d[0] * v[1] - d[1] * v[0]) / det


def _cantos(p, mm, fechado, angulo_min=38):
    """Índices e posições dos cantos vivos."""
    m, salto = max(int(0.36 * mm), 4), 2
    n = len(p)
    q = np.vstack([p[-m - 1:-1], p, p[1:m + 1]]) if fechado else p
    base = m if fechado else 0
    k = m - salto + 1  # pontos de cada lado; os do próprio canto não contam
    centros = np.arange(m, len(q) - m)
    if not len(centros):
        return {}
    ra, erro_a = _retas(q[centros[:, None] + np.arange(-m, -m + k)])
    rb, erro_b = _retas(q[centros[:, None] + np.arange(salto, salto + k)])
    angulos = np.degrees(np.arccos(np.clip((ra[1] * rb[1]).sum(1), -1, 1)))
    achados = []
    for j in np.nonzero(angulos >= angulo_min)[0]:
        i = centros[j]
        x = _cruzar((ra[0][j], ra[1][j]), (rb[0][j], rb[1][j]))
        if x is None:
            x = q[i]
        # Num canto vivo, as retas ajustam-se bem e cruzam-se em cima da linha.
        erro = max(erro_a[j], erro_b[j])
        achados.append((angulos[j] - 12 * erro - 8 * np.linalg.norm(x - q[i]), i - base, x))
    cantos = {}
    for nota, i, x in sorted(achados, key=lambda t: -t[0]):
        if nota < angulo_min * 0.6 or any(abs(i - j) < 0.7 * m or abs(abs(i - j) - n) < 0.7 * m for j in cantos):
            continue
        if np.linalg.norm(x - p[i % n]) < 0.12 * mm:
            cantos[i % n] = x
    return cantos


def _bezier(c, t):
    t = np.asarray(t)[:, None]
    return ((1 - t) ** 3 * c[0] + 3 * t * (1 - t) ** 2 * c[1] + 3 * t * t * (1 - t) * c[2] + t ** 3 * c[3])


def _uma_curva(p, t0, t1):
    """Curva cúbica de Bézier com extremos e tangentes fixos (Schneider)."""
    s = np.concatenate([[0], np.cumsum(np.linalg.norm(np.diff(p, axis=0), axis=1))])
    corda = np.linalg.norm(p[-1] - p[0])
    t = s / max(s[-1], 1e-9)
    c = None
    for _ in range(4):
        b0, b1, b2, b3 = (1 - t) ** 3, 3 * t * (1 - t) ** 2, 3 * t * t * (1 - t), t ** 3
        a0, a1 = b1[:, None] * t0, b2[:, None] * -t1
        resto = p - np.outer(b0 + b1, p[0]) - np.outer(b2 + b3, p[-1])
        m = np.array([[np.sum(a0 * a0), np.sum(a0 * a1)], [np.sum(a0 * a1), np.sum(a1 * a1)]])
        v = np.array([np.sum(a0 * resto), np.sum(a1 * resto)])
        try:
            x, y = np.linalg.solve(m, v)
        except np.linalg.LinAlgError:
            x = y = corda / 3
        if not (0.05 * corda < x < 1.5 * s[-1] and 0.05 * corda < y < 1.5 * s[-1]):
            x = y = corda / 3
        c = np.array([p[0], p[0] + t0 * x, p[-1] - t1 * y, p[-1]])
        finos = _bezier(c, np.linspace(0, 1, 60))
        d = np.linalg.norm(p[:, None] - finos[None], axis=2)
        novo = np.maximum.accumulate(d.argmin(1) / 59)
        novo[0], novo[-1] = 0, 1
        t = novo
    return c, d.min(1)


def _curvas(p, t0, t1, tolerancia, nivel=0):
    c, erro = _uma_curva(p, t0, t1)
    if erro.max() <= tolerancia or len(p) < 12 or nivel > 7:
        return [c]
    k = int(np.clip(erro.argmax(), 5, len(p) - 6))
    m = min(6, k, len(p) - 1 - k)
    centro, t = _reta(p[k - m:k + m + 1])
    p = p.copy()
    p[k] = centro + t * ((p[k] - centro) @ t)
    return _curvas(p[:k + 1], t0, t, tolerancia, nivel + 1) + _curvas(p[k:], t, t1, tolerancia, nivel + 1)


def _ponta(p, inicio, mm):
    m = max(min(int(0.3 * mm), len(p) // 2), 2)
    return _reta(p[:m + 1] if inicio else p[-m - 1:])


def _seccao(p, mm, tolerancia):
    """Um troço sem cantos: reta, arco com encostos retos ou curva livre. Sem o último ponto."""
    corda = p[-1] - p[0]
    comprido = np.linalg.norm(corda)
    if comprido > 1e-6:
        d = np.abs((p - p[0]) @ np.array([-corda[1], corda[0]])) / comprido
        if d.max() <= tolerancia * 1.3 or len(p) < 6:
            return [(*p[0], 0)]
    elif len(p) < 6:
        return [(*p[0], 0)]
    saida = []
    for c in _curvas(p, _ponta(p, True, mm)[1], _ponta(p, False, mm)[1], tolerancia):
        lado = c[3] - c[0]
        n = max(np.linalg.norm(lado), 1e-9)
        if max(abs((q - c[0]) @ np.array([-lado[1], lado[0]])) / n for q in c[1:3]) < 0.35:
            saida.append((*c[0], 0))
        else:
            saida += [(*c[0], CURVA), (*c[1], 0), (*c[2], 0)]
    return saida


def ajustar_linha(pontos, mm, validos=None, tolerancia_mm=0.03, fechado=False):
    """Converte pontos densos do eixo numa linha de retas e curvas (formato de `formas`)."""
    p = np.asarray(pontos, float)
    if validos is not None and validos.sum() > max(6, 0.4 * len(p)):
        ficam = validos.copy()
        ficam[0] = ficam[-1] = True
        p = p[ficam]
    if len(p) < 6:
        return [(*p[0], 0), (*p[-1], 0)]
    if fechado and np.linalg.norm(p[0] - p[-1]) > 1e-6:
        p = np.vstack([p, p[:1]])
    cantos = _cantos(p, mm, fechado)
    if fechado:
        inicio = min(cantos) if cantos else 0
        if inicio:
            p = np.vstack([p[inicio:-1], p[:inicio + 1]])
            n = len(p) - 1
            cantos = {(i - inicio) % n: x for i, x in cantos.items()}
        if 0 in cantos:
            cantos[len(p) - 1] = cantos[0]
    p = p.copy()
    cortes = sorted({0, len(p) - 1, *cantos})
    saida = []
    for a, b in zip(cortes, cortes[1:]):
        troco = p[a:b + 1].copy()
        if a in cantos:  # junto ao canto o eixo é incerto
            troco = np.vstack([cantos[a], troco[min(3, len(troco) - 1):]])
        if b in cantos:
            troco = np.vstack([troco[:-3] if len(troco) > 4 else troco[:1], cantos[b]])
        if len(troco) < 2:
            continue
        saida += _seccao(troco, mm, tolerancia_mm * mm)
    ultimo = cantos.get(len(p) - 1, p[-1])
    saida.append((*ultimo, 0))
    return saida
