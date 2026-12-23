"""Reconhecimento de linhas pretas grossas (muros intransponíveis)."""

import cv2
import numpy as np
from scipy.ndimage import distance_transform_edt
from skimage.morphology import skeletonize

from .cores import INDICE
from .ajuste import Comparador, encostar_quinas, fundo_visivel
from .curvas import ajustar_linha, centrar, quinas_vivas, tinta_no_ponto
from .formas import regularizar

VIZINHOS = [(-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (-1, 1), (1, -1), (1, 1)]


def extrair_muros(classes, mm, largura_min_mm=0.3, comprimento_min_mm=0.8, tinta=None, rgb=None):
    """Devolve linhas (pontos em píxeis) no eixo dos traços pretos grossos."""
    preto = (classes == INDICE["preto"]).astype(np.uint8)
    if rgb is not None:  # a classificação junta dois traços vizinhos; os meios-tons separam-nos
        preto &= rgb.max(axis=2) < 165
    lado = max(3, int(round(largura_min_mm * mm)))
    disco = cv2.getStructuringElement(cv2.MORPH_ELLIPSE, (lado, lado))
    grosso = cv2.morphologyEx(preto, cv2.MORPH_OPEN, disco)
    raio = distance_transform_edt(np.pad(grosso, 1))[1:-1, 1:-1]
    caminhos = tracar(skeletonize(grosso > 0))
    caminhos = juntar(podar(caminhos, raio), raio)

    # A abertura arredonda os bicos dos traços: devolve-se o preto encostado a eles.
    traco = cv2.dilate(grosso, np.ones((5, 5), np.uint8)) & preto
    fundo = fundo_visivel(classes)
    if rgb is not None:
        escuridao = np.clip(1 - rgb.max(axis=2).astype(np.float32) / 145, 0, 1)
        no_bico = tinta_no_ponto(rgb, (0, 0, 0), 0.2 * mm)
        alheio = ~fundo & (preto == 0)
    linhas = []
    for caminho in caminhos:
        pontos = np.array(caminho, np.float32)[:, ::-1]
        fechado = len(pontos) > 3 and np.abs(pontos[0] - pontos[-1]).max() <= 1
        if not fechado:
            pontos = prolongar(pontos, raio)
        comprimento = np.linalg.norm(np.diff(pontos, axis=0), axis=1).sum()
        if comprimento < comprimento_min_mm * mm:
            continue
        # Um ponto de muro é mais largo do que um muro e quase tão comprido como largo.
        if comprimento < 1.3 * mm and max(raio[int(y), int(x)] for y, x in caminho) > 0.26 * mm:
            continue
        linha = regularizar(pontos, mm, fechado=False, tinta=tinta)
        linha = encostar_quinas(linha, traco, fundo, mm)
        if rgb is not None and len(pontos) > 12:
            centrados, _, _, validos = centrar(pontos, rgb, (0, 0, 0))
            outra = ajustar_linha(centrados, mm, validos, fechado=fechado, tinta=no_bico,
                                  sugeridos=quinas_vivas(linha, False))
            comparador = Comparador(pontos, escuridao, alheio, mm, 0.4, False)
            linha = comparador.arredondar(comparador.preferir([linha, outra]), centrados)
        linhas.append(linha)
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
        x, y = np.clip(p[0], 0, (raio.shape[1] - 1, raio.shape[0] - 1)).astype(int)
        return p[0] + d / max(np.linalg.norm(d), 1e-9) * raio[y, x]
    return np.vstack([ponta(pontos), pontos[1:-1], ponta(pontos[::-1])]).astype(np.float32)
