"""Reconhecimento de linhas pretas grossas (muros intransponíveis)."""

import cv2
import numpy as np
from scipy.ndimage import distance_transform_edt
from skimage.morphology import skeletonize

from .cores import INDICE
from .formas import CURVA, regularizar

VIZINHOS = [(-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (-1, 1), (1, -1), (1, 1)]


def extrair_muros(classes, mm, largura_min_mm=0.3, comprimento_min_mm=0.8, tinta=None):
    """Devolve linhas (pontos em píxeis) no eixo dos traços pretos grossos."""
    preto = (classes == INDICE["preto"]).astype(np.uint8)
    lado = max(3, int(round(largura_min_mm * mm)))
    disco = cv2.getStructuringElement(cv2.MORPH_ELLIPSE, (lado, lado))
    grosso = cv2.morphologyEx(preto, cv2.MORPH_OPEN, disco)
    raio = distance_transform_edt(np.pad(grosso, 1))[1:-1, 1:-1]
    caminhos = tracar(skeletonize(grosso > 0))
    caminhos = juntar(podar(caminhos, raio), raio)

    # A abertura arredonda os bicos dos traços: devolve-se o preto encostado a eles.
    traco = cv2.dilate(grosso, np.ones((5, 5), np.uint8)) & preto
    # O que está escondido por outra cor sobreposta não conta.
    fundo = ~np.isin(classes, [INDICE[n] for n in ("preto", "verde", "castanho", "azul")])
    linhas = []
    for caminho in caminhos:
        pontos = np.array(caminho, np.float32)[:, ::-1]
        fechado = len(pontos) > 3 and np.abs(pontos[0] - pontos[-1]).max() <= 1
        if not fechado:
            pontos = prolongar(pontos, raio)
        comprimento = np.linalg.norm(np.diff(pontos, axis=0), axis=1).sum()
        if comprimento < comprimento_min_mm * mm:
            continue
        linha = regularizar(pontos, mm, fechado=False, tinta=tinta)
        linhas.append(encostar_quinas(linha, traco, fundo, mm))
    return linhas


def tracar(esqueleto):
    """Divide um esqueleto em caminhos entre extremos e cruzamentos."""
    pontos = set(zip(*(eixo.tolist() for eixo in np.nonzero(esqueleto))))

    def vizinhos(p):
        todos = [(p[0] + a, p[1] + b) for a, b in VIZINHOS]
        todos = [q for q in todos if q in pontos]
        retos = [q for q in todos if q[0] == p[0] or q[1] == p[1]]
        # Uma diagonal já ligada por um vizinho reto não é outro ramo.
        return retos + [q for q in todos if q not in retos and not any(
            abs(q[0] - r[0]) + abs(q[1] - r[1]) == 1 for r in retos)]

    grafo = {p: vizinhos(p) for p in pontos}
    nos = [p for p in sorted(pontos) if len(grafo[p]) != 2]
    vistos, caminhos = set(), []

    def seguir(a, b):
        caminho = [a, b]
        vistos.update({(a, b), (b, a)})
        while len(grafo[b]) == 2:
            seguinte = next((q for q in grafo[b] if q != a), None)
            if seguinte is None or (b, seguinte) in vistos:
                break
            a, b = b, seguinte
            vistos.update({(a, b), (b, a)})
            caminho.append(b)
        return caminho

    for no in nos + sorted(pontos):
        for q in grafo[no]:
            if (no, q) not in vistos:
                caminhos.append(seguir(no, q))
    return caminhos


def podar(caminhos, raio):
    """Retira os ramos curtos que o esqueleto cria nos cantos dos traços."""
    grau = {}
    for c in caminhos:
        for p in (c[0], c[-1]):
            grau[p] = grau.get(p, 0) + 1
    ficam = []
    for c in caminhos:
        a, b = grau[c[0]], grau[c[-1]]
        solto = (a == 1) != (b == 1)
        cruzamento = c[-1] if a == 1 else c[0]
        if not (solto and len(c) <= 1.6 * raio[cruzamento] + 1):
            ficam.append(c)
    return ficam


def juntar(caminhos, raio, alcance=8, angulo_max=50):
    """Une, em cada cruzamento, os pares de caminhos que melhor se continuam."""
    def direcao(c, inicio):
        d = np.subtract(c[min(alcance, len(c) - 1)], c[0]) if inicio else np.subtract(
            c[max(-1 - alcance, -len(c))], c[-1])
        return d / max(np.linalg.norm(d), 1e-9)

    # Um cruzamento largo dá vários nós ligados por troços mínimos: contam como um só.
    grau = {}
    for c in caminhos:
        for p in (c[0], c[-1]):
            grau[p] = grau.get(p, 0) + 1
    grupo = {}

    def no(p):
        while p in grupo:
            p = grupo[p]
        return p

    restantes = []
    for c in caminhos:
        if grau[c[0]] > 1 and grau[c[-1]] > 1 and len(c) <= 2 * raio[c[0]] + 1 and c[0] != c[-1]:
            if no(c[0]) != no(c[-1]):
                grupo[no(c[0])] = no(c[-1])
        else:
            restantes.append(c)
    caminhos = restantes

    pontas = {}
    for i, c in enumerate(caminhos):
        for inicio in (True, False):
            pontas.setdefault(no(c[0] if inicio else c[-1]), []).append((i, inicio))
    par = {}
    for lista in pontas.values():
        candidatos = []
        for m, x in enumerate(lista):
            for y in lista[m + 1:]:
                if x[0] == y[0]:
                    continue
                cosseno = np.dot(direcao(caminhos[x[0]], x[1]), direcao(caminhos[y[0]], y[1]))
                desvio = 180 - np.degrees(np.arccos(np.clip(cosseno, -1, 1)))
                # Só dois caminhos no nó: é um canto do mesmo muro.
                if len(lista) == 2 or desvio <= angulo_max:
                    candidatos.append((desvio, x, y))
        for _, x, y in sorted(candidatos):
            if x not in par and y not in par:
                par[x], par[y] = y, x

    usados, resultado = set(), []

    def percorrer(i, inicio):
        total = []
        while i not in usados:
            usados.add(i)
            total += (caminhos[i] if inicio else caminhos[i][::-1])[1 if total else 0:]
            seguinte = par.get((i, not inicio))
            if seguinte is None:
                break
            i, inicio = seguinte
        return total

    livres = [(i, s) for i in range(len(caminhos)) for s in (True, False) if (i, s) not in par]
    for i, s in livres + [(i, True) for i in range(len(caminhos))]:
        if i not in usados:
            resultado.append(percorrer(i, s))
    return resultado


def prolongar(pontos, raio, alcance=8):
    """O esqueleto encolhe nas pontas; repõe o comprimento até ao fim do traço."""
    def ponta(p):
        d = p[0] - p[min(alcance, len(p) - 1)]
        x, y = p[0].astype(int)
        return p[0] + d / max(np.linalg.norm(d), 1e-9) * raio[y, x]
    return np.vstack([ponta(pontos), pontos[1:-1], ponta(pontos[::-1])]).astype(np.float32)


def encostar_quinas(linha, traco, fundo, mm, largura_mm=0.4, alcance_mm=0.35):
    """Desloca cada quina para onde o muro desenhado melhor cobre o traço da imagem.

    O esqueleto corta as quinas, sobretudo nos degraus curtos, em que os lados não
    chegam para ajustar retas. Só se mexe em quinas entre dois lados retos.
    """
    linha = [tuple(p) for p in linha]
    vertices, i = [], 0
    while i < len(linha):
        vertices.append(i)
        i += 3 if linha[i][2] & CURVA else 1
    livres = [v for a, v, b in zip(vertices, vertices[1:], vertices[2:])
              if v == a + 1 and b == v + 1]
    partida = {v: np.array(linha[v][:2]) for v in livres}
    for passo in (2.0, 1.0, 0.5):
        for _ in range(3):
            mexeu = False
            for v in livres:
                antes, depois = (np.array(linha[k][:2]) for k in (v - 1, v + 1))
                aqui = np.array(linha[v][:2])
                custo = _custo_da_quina(antes, depois, partida[v], traco, fundo, largura_mm * mm, mm)
                melhor, menor = aqui, custo(aqui) - 0.5  # só se mexe se compensar
                for dx in (-passo, 0, passo):
                    for dy in (-passo, 0, passo):
                        p = aqui + (dx, dy)
                        if (dx or dy) and np.linalg.norm(p - partida[v]) <= alcance_mm * mm:
                            c = custo(p)
                            if c < menor:
                                melhor, menor = p, c
                if melhor is not aqui:
                    linha[v] = (melhor[0], melhor[1], linha[v][2])
                    mexeu = True
            if not mexeu:
                break
    return linha


def _custo_da_quina(antes, depois, centro, traco, fundo, largura, mm, fino=2):
    """Função que conta, à volta da quina, os píxeis mal cobertos pelo muro desenhado."""
    meio = int(np.ceil(1.0 * mm))
    x0, y0 = (np.round(centro).astype(int) - meio)
    alto, largo = traco.shape
    xa, ya, xb, yb = max(x0, 0), max(y0, 0), min(x0 + 2 * meio, largo), min(y0 + 2 * meio, alto)
    janela = (slice(ya, yb), slice(xa, xb))
    falta, sobra = traco[janela] > 0, fundo[janela]
    # Outros muros ao lado não devem atrair a quina.
    yy, xx = np.mgrid[ya:yb, xa:xb]
    perto = np.minimum(_distancia(xx, yy, antes, centro), _distancia(xx, yy, centro, depois))
    falta = falta & (perto < largura / 2 + 0.25 * mm)

    def custo(p):
        tela = np.zeros(((yb - ya) * fino, (xb - xa) * fino), np.uint8)
        for poligono in _traco_em_bico(antes, p, depois, largura):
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
        u = (n - m) / max(np.linalg.norm(n - m), 1e-9)
        return u, np.array([-u[1], u[0]]) * largura / 2
    (u, nu), (v, nv) = lado(a, p), lado(p, b)
    poligonos = [np.array([a + nu, p + nu, p - nu, a - nu]), np.array([p + nv, b + nv, b - nv, p - nv])]
    fora = -1 if u[0] * v[1] - u[1] * v[0] > 0 else 1
    soma = nu + nv
    if u @ v > -0.7:  # nos ângulos muito agudos, o bico é cortado
        ponta = soma * (largura ** 2 / 4) * 2 / max(soma @ soma, 1e-9)
        poligonos.append(np.array([p, p + fora * nu, p + fora * ponta, p + fora * nv]))
    return poligonos
