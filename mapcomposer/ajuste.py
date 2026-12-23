"""Ajuste fino das formas ao traço preto da imagem."""

import cv2
import numpy as np

from .cores import INDICE
from .formas import CURVA, achatar


def fundo_visivel(classes):
    """Onde não há traço de certeza: o que outra cor sobreposta esconde não conta."""
    return ~np.isin(classes, [INDICE[n] for n in ("preto", "verde", "castanho", "azul")])


def encostar_quinas(linha, traco, fundo, mm, largura_mm=0.4, alcance_mm=0.35, fechado=False,
                    coberto_min=0.0):
    """Desloca cada quina para onde o traço desenhado melhor cobre o da imagem.

    Os píxeis cortam as quinas, sobretudo nos recortes e degraus curtos, em que os lados
    não chegam para ajustar retas. Só se mexe em quinas entre dois lados retos.
    fechado: contorno de uma área. coberto_min: só se mexe onde o contorno já segue um
    traço nesta proporção; uma área sem contorno desenhado fica como está.
    """
    linha = [tuple(p) for p in linha]
    vertices, i = [], 0
    while i < len(linha):
        vertices.append(i)
        i += 3 if linha[i][2] & CURVA else 1
    n = len(vertices)
    livres, vizinhos = [], {}
    for k in range(n) if fechado else range(1, n - 1):
        a, v, b = vertices[k - 1], vertices[k], vertices[(k + 1) % n]
        if not linha[a][2] & CURVA and not linha[v][2] & CURVA:
            livres.append(v)
            vizinhos[v] = (a, b)
    partida = {v: np.array(linha[v][:2]) for v in livres}
    if coberto_min:
        livres = [v for v in livres if _coberto(
            [np.array(linha[k][:2]) for k in (vizinhos[v][0], v, vizinhos[v][1])], fundo, mm) >= coberto_min]
    for passo in (2.0, 1.0, 0.5):
        por_ver = set(livres)
        for _ in range(3):
            mexidas = set()
            for v in [v for v in livres if v in por_ver]:
                antes, depois = (np.array(linha[k][:2]) for k in vizinhos[v])
                aqui = np.array(linha[v][:2])
                custo = _custo_do_traco([antes, partida[v], depois], partida[v], traco, fundo, largura_mm * mm, mm)

                def preso(p, inicio=partida[v]):
                    """Entre posições equivalentes, prefere a mais próxima da inicial."""
                    return 0.3 * np.linalg.norm(p - inicio)

                melhor, menor = aqui, custo([antes, aqui, depois]) + preso(aqui) - 0.5
                for dx in (-passo, 0, passo):
                    for dy in (-passo, 0, passo):
                        p = aqui + (dx, dy)
                        if (dx or dy) and np.linalg.norm(p - partida[v]) <= alcance_mm * mm:
                            c = custo([antes, p, depois]) + preso(p)
                            if c < menor:
                                melhor, menor = p, c
                if melhor is not aqui:
                    linha[v] = (melhor[0], melhor[1], linha[v][2])
                    mexidas |= {v, *vizinhos[v]}
            por_ver = mexidas  # as outras quinas dariam o mesmo resultado
            if not por_ver:
                break
    return linha


def preferir(candidatos, contorno, escuridao, ignorar, mm, largura_mm, fechado):
    """Dos vários ajustes da mesma linha, o que desenhado mais se parece com a imagem.

    contorno: pontos densos de partida. escuridao: 0 a 1 por píxel. ignorar: píxeis que
    pertencem a outros símbolos.
    """
    folga = int(largura_mm * mm) + 4
    a = np.maximum(np.floor(contorno.min(0)).astype(int) - folga, 0)
    b = np.minimum(np.ceil(contorno.max(0)).astype(int) + folga + 1, escuridao.shape[::-1])
    janela = (slice(a[1], b[1]), slice(a[0], b[0]))
    pista = np.zeros((b[1] - a[1], b[0] - a[0]), np.uint8)
    cv2.polylines(pista, [np.round(contorno - a).astype(np.int32)], fechado, 1, int(largura_mm * mm + 0.3 * mm))
    conta = (pista > 0) & ~ignorar[janela]

    def erro(linha):
        # Uma quina escondida por outro símbolo não conta no erro, mas não se pode cortar.
        ida, volta = _afastamento(np.array(achatar(linha), float), contorno, fechado)
        if volta > 0.25 * mm or ida > 0.5 * mm:  # os píxeis comem as pontas agudas: mais folga
            return 1e9
        tela = np.zeros((pista.shape[0] * 4, pista.shape[1] * 4), np.uint8)
        p = np.array(achatar(linha), float)
        p = np.vstack([p[-1:], p, p[:2]]) if fechado else np.vstack([p[:1], p, p[-1:]])
        for q, r, t in zip(p, p[1:], p[2:]):
            if np.linalg.norm(r - q) < 1e-6 or np.linalg.norm(t - r) < 1e-6:
                r = r + 1e-3
            for poligono in _traco_em_bico(q, r, t, largura_mm * mm):
                cv2.fillPoly(tela, [np.round(((poligono - a + 0.5) * 4 - 0.5) * 16).astype(np.int32)], 255, shift=4)
        cheio = cv2.resize(tela, pista.shape[::-1], interpolation=cv2.INTER_AREA) / 255
        return float(np.abs(cheio - escuridao[janela])[conta].sum())
    def lados(linha):
        return len(linha) - 2 * sum(bool(p[2] & CURVA) for p in linha)
    # Um ajuste com mais lados tem de compensar essa complicação.
    simples = lados(candidatos[0])
    erros = [erro(c) * (1 + 0.02 * max(lados(c) - simples, 0)) for c in candidatos]
    # O primeiro só cede a uma melhoria clara.
    melhor = int(np.argmin(erros))
    return candidatos[melhor if erros[melhor] < 0.96 * erros[0] else 0]


def _afastamento(linha, contorno, fechado):
    """Maior distância da linha aos pontos densos do contorno, e destes à linha."""
    if fechado:
        linha = np.vstack([linha, linha[:1]])
    vetores = np.diff(linha, axis=0)
    tamanhos = np.maximum((vetores ** 2).sum(1), 1e-9)
    pior = 0.0
    for k in range(0, len(contorno), 400):
        d = contorno[k:k + 400, None] - linha[None, :-1]
        t = np.clip((d * vetores).sum(2) / tamanhos, 0, 1)
        pior = max(pior, float(((d - t[..., None] * vetores) ** 2).sum(2).min(1).max()))
    ida = max(float(((contorno - p) ** 2).sum(1).min()) for p in linha)
    return ida ** 0.5, pior ** 0.5


def _coberto(pontos, fundo, mm):
    """Parte dos dois lados, perto da quina, que assenta sobre um traço."""
    a, p, b = pontos
    certos = []
    for q in (a, b):
        comprido = np.linalg.norm(q - p)
        for d in np.arange(0.1 * mm, min(comprido, 0.8 * mm), 1.0):
            x, y = np.round(p + (q - p) * d / comprido).astype(int)
            if 0 <= y < fundo.shape[0] and 0 <= x < fundo.shape[1]:
                certos.append(not fundo[y, x])
    return np.mean(certos) if certos else 0.0


def retirar_quinas_a_mais(anel, traco, fundo, mm, largura_mm, curto_mm=0.35, alcance_mm=0.4):
    """Num contorno fechado, desfaz os cantos cortados que ainda restem em pontas estreitas.

    Uma quina junto a um lado curto sai se, sem ela e com as vizinhas ajustadas, o
    contorno cobrir o traço da imagem pelo menos tão bem.
    """
    anel = [tuple(p) for p in anel]
    i = 0
    while i < len(anel) and len(anel) > 4:
        n = len(anel)
        volta = [(i + k) % n for k in (-2, -1, 0, 1, 2)]
        pontos = [np.array(anel[k][:2], float) for k in volta]
        curto = min(np.linalg.norm(pontos[2] - pontos[1]), np.linalg.norm(pontos[3] - pontos[2]))
        if (curto > curto_mm * mm or any(anel[(i + k) % n][2] & CURVA for k in (-4, -3, -2, -1, 0, 1))
                or _coberto(pontos[1:4], fundo, mm) < 0.7):
            i += 1
            continue
        custo = _custo_do_traco(pontos, pontos[2], traco, fundo, largura_mm * mm, mm)
        sem = pontos[:2] + pontos[3:]
        inicio, menor = list(sem), custo(sem)
        for passo in (2.0, 1.0, 0.5):
            for _ in range(4):
                antes = menor
                for k in (1, 2):
                    for dx in (-passo, 0, passo):
                        for dy in (-passo, 0, passo):
                            tentativa = list(sem)
                            tentativa[k] = p = sem[k] + (dx, dy)
                            if np.linalg.norm(p - inicio[k]) > alcance_mm * mm:
                                continue
                            c = custo(tentativa)
                            if c < menor - 0.1:
                                melhor, menor = tentativa, c
                    if menor < antes:
                        sem = melhor
                if menor == antes:
                    break
        if menor <= custo(pontos) + 0.5:
            for k, p in ((volta[1], sem[1]), (volta[3], sem[2])):
                anel[k] = (p[0], p[1], anel[k][2])
            del anel[i]
            i = max(i - 1, 0)
        else:
            i += 1
    return anel


def _custo_do_traco(referencia, centro, traco, fundo, largura, mm, fino=2):
    """Função que conta, à volta do centro, os píxeis mal cobertos por uma linha desenhada."""
    meio = int(np.ceil(1.0 * mm))
    x0, y0 = (np.round(centro).astype(int) - meio)
    alto, largo = traco.shape
    xa, ya, xb, yb = max(x0, 0), max(y0, 0), min(x0 + 2 * meio, largo), min(y0 + 2 * meio, alto)
    janela = (slice(ya, yb), slice(xa, xb))
    falta, sobra = traco[janela] > 0, fundo[janela]
    # Outros muros ao lado não devem atrair a quina.
    yy, xx = np.mgrid[ya:yb, xa:xb]
    perto = np.min([_distancia(xx, yy, a, b) for a, b in zip(referencia, referencia[1:])], axis=0)
    falta = falta & (perto < largura / 2 + 0.25 * mm)

    def custo(linha):
        tela = np.zeros(((yb - ya) * fino, (xb - xa) * fino), np.uint8)
        for a, p, b in zip(linha, linha[1:], linha[2:]):
            for poligono in _traco_em_bico(a, p, b, largura):
                q = (poligono - (xa, ya) + 0.5) * fino - 0.5
                cv2.fillPoly(tela, [np.round(q * 16).astype(np.int32)], 255, shift=4)
        cheio = cv2.resize(tela, (xb - xa, yb - ya), interpolation=cv2.INTER_AREA) / 255
        return float((1 - cheio)[falta].sum() + cheio[sobra].sum())
    return custo


def _distancia(xx, yy, a, b):
    d = b - a
    t = np.clip(((xx - a[0]) * d[0] + (yy - a[1]) * d[1]) / max(d @ d, 1e-9), 0, 1)
    return np.hypot(xx - a[0] - t * d[0], yy - a[1] - t * d[1])


def _traco_em_bico(a, p, b, largura):
    """Polígonos dos dois lados do traço e do bico que os une em p."""
    def lado(m, n):
        dx, dy = n[0] - m[0], n[1] - m[1]
        norma = max((dx * dx + dy * dy) ** 0.5, 1e-9)
        dx, dy = dx / norma, dy / norma
        return np.array([dx, dy]), np.array([-dy * largura / 2, dx * largura / 2])
    (u, nu), (v, nv) = lado(a, p), lado(p, b)
    poligonos = [np.array([a + nu, p + nu, p - nu, a - nu]), np.array([p + nv, b + nv, b - nv, p - nv])]
    fora = -1 if u[0] * v[1] - u[1] * v[0] > 0 else 1
    soma = nu + nv
    if u @ v > -0.7:  # nos ângulos muito agudos, o bico é cortado
        ponta = soma * (largura ** 2 / 4) * 2 / max(soma @ soma, 1e-9)
        poligonos.append(np.array([p, p + fora * nu, p + fora * ponta, p + fora * nv]))
    return poligonos
