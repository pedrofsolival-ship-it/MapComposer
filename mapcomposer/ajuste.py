"""Ajuste fino das formas ao traço preto da imagem."""

from itertools import product

import cv2
import numpy as np
from scipy.optimize import minimize

from .cores import INDICE
from .curvas import _curvas, _ponta
from .formas import CURVA, achatar

RECUOS = (0.35, 0.8)  # mm, do princípio de uma curva à quina que ela substitui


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


class Comparador:
    """Mede quanto uma linha, desenhada com a sua espessura, difere da imagem.

    contorno: pontos densos de partida. escuridao: 0 a 1 por píxel. ignorar: píxeis que
    pertencem a outros símbolos.
    """

    def __init__(self, contorno, escuridao, ignorar, mm, largura_mm, fechado):
        self.contorno, self.mm, self.largura, self.fechado = contorno, mm, largura_mm * mm, fechado
        folga = int(self.largura) + 4
        self.canto = a = np.maximum(np.floor(contorno.min(0)).astype(int) - folga, 0)
        b = np.minimum(np.ceil(contorno.max(0)).astype(int) + folga + 1, escuridao.shape[::-1])
        janela = (slice(a[1], b[1]), slice(a[0], b[0]))
        pista = np.zeros((b[1] - a[1], b[0] - a[0]), np.uint8)
        cv2.polylines(pista, [np.round(contorno - a).astype(np.int32)], fechado, 1,
                      int(self.largura + 0.3 * mm))
        self.conta = (pista > 0) & ~ignorar[janela]
        self.escuridao = escuridao[janela]

    def diferencas(self, linha, zona=None):
        """Diferença por píxel, só na faixa em redor da linha. zona: (x0, y0, x1, y1), relativa ao canto."""
        x0, y0, x1, y1 = zona or (0, 0, *self.conta.shape[::-1])
        altura, largura, canto = y1 - y0, x1 - x0, self.canto + (x0, y0)
        tela = np.zeros((altura * 4, largura * 4), np.uint8)
        p = np.array(achatar(linha), float)
        if self.fechado:
            p = np.vstack([p[-1:], p, p[:2]])
        else:  # as pontas prolongam-se um nada na sua direção, para não ganharem um bico
            p = np.vstack([p[:1] - 1e-3 * (p[1] - p[0]), p, p[-1:] + 1e-3 * (p[-1] - p[-2])])
        vistos = range(len(p) - 2)
        if zona:
            folga = 1.5 * self.largura + 2
            menor, maior = np.minimum(p[:-1], p[1:]) - folga, np.maximum(p[:-1], p[1:]) + folga
            perto = ((maior >= canto) & (menor <= canto + (largura, altura))).all(1)
            vistos = np.nonzero(perto[:-1] | perto[1:])[0]
        for k in vistos:
            q, r, t = p[k:k + 3]
            if np.linalg.norm(r - q) < 1e-6 or np.linalg.norm(t - r) < 1e-6:
                r = r + 1e-3
            for poligono in _traco_em_bico(q, r, t, self.largura):
                cv2.fillPoly(tela, [np.round(((poligono - canto + 0.5) * 4 - 0.5) * 16).astype(np.int32)],
                             255, shift=4)
        cheio = cv2.resize(tela, (largura, altura), interpolation=cv2.INTER_AREA) / 255
        corte = (slice(y0, y1), slice(x0, x1))
        return np.abs(cheio - self.escuridao[corte]) * self.conta[corte]

    def _desvios(self, linha):
        return _afastamento(np.array(achatar(linha), float), self.contorno, self.fechado)

    def _aceitavel(self, desvios):
        # Uma quina escondida por outro símbolo não conta no erro, mas não se pode cortar.
        ida, volta = desvios
        return volta <= 0.25 * self.mm and ida <= 0.5 * self.mm  # os píxeis comem as pontas agudas: mais folga

    def preferir(self, candidatos):
        """Dos vários ajustes da mesma linha, o que desenhado mais se parece com a imagem."""
        def lados(linha):
            return len(linha) - 2 * sum(bool(p[2] & CURVA) for p in linha)
        # Um ajuste com mais lados tem de compensar essa complicação.
        simples = lados(candidatos[0])
        desvios = [self._desvios(c) for c in candidatos]
        # E cortar um recorte do contorno também custa, mesmo que o resto fique melhor.
        erros = [float(self.diferencas(c).sum()) * (1 + 0.02 * max(lados(c) - simples, 0))
                 * (1 + 2 * max(d[1] / self.mm - 0.12, 0))
                 if self._aceitavel(d) else 1e9 * (1 + max(d)) for c, d in zip(candidatos, desvios)]
        melhor = int(np.argmin(erros))
        if not self._aceitavel(desvios[0]):
            return candidatos[melhor]  # o menos mau, se nenhum servir
        # O primeiro só cede a uma melhoria clara.
        return candidatos[melhor if erros[melhor] < 0.96 * erros[0] else 0]

    def retangulo(self):
        """O retângulo que, desenhado, mais se parece com a imagem; None se o contorno não o for."""
        contorno = self.contorno.astype(np.float32)
        (cx, cy), (a, b), angulo = cv2.minAreaRect(contorno)
        if min(a, b) < 2 or cv2.contourArea(contorno) < 0.78 * a * b:
            return None

        def cantos(v):
            u = np.array([np.cos(v[2] / 10), np.sin(v[2] / 10)])
            w = np.array([-u[1], u[0]])
            return [(v[0] + s * u[0] * v[3] / 2 + t * w[0] * v[4] / 2, v[1] + s * u[1] * v[3] / 2 + t * w[1] * v[4] / 2, 0)
                    for s, t in ((-1, -1), (1, -1), (1, 1), (-1, 1))]
        inicio = np.array([cx, cy, np.radians(angulo) * 10, a, b])
        arranque = [inicio] + [inicio + 0.8 * np.eye(5)[i] for i in range(5)]
        return cantos(minimize(lambda v: float(self.diferencas(cantos(v)).sum()), inicio, method="Nelder-Mead",
                               options={"maxfev": 160, "xatol": 0.05, "fatol": 0.2, "initial_simplex": arranque}).x)

    def detalhar(self, linha, eixo, desvio_min, ganho_min=8.0):
        """Repõe degraus e recortes do traço que o ajuste alisou, se o desenho ficar mais parecido.

        eixo: pontos no meio do traço. Só mexe em lados retos.
        """
        eixo = np.asarray(eixo, float)
        if self.fechado and np.linalg.norm(eixo[0] - eixo[-1]) < 1.5:
            eixo = eixo[:-1]
        if len(eixo) < 12 or len(linha) < 3:
            return linha
        linha = [(float(p[0]), float(p[1]), p[2]) for p in linha]
        for _ in range(12):
            nova = self._detalhar(linha, eixo, desvio_min, ganho_min)
            if nova is None:
                break
            linha = nova
        return linha

    def _detalhar(self, linha, eixo, desvio_min, ganho_min):
        n, m = len(linha), len(eixo)
        curvo = [False] * n
        for i, p in enumerate(linha):
            if p[2] & CURVA:
                for k in range(3):
                    curvo[(i + k) % n] = True
        p = np.array([q[:2] for q in linha])
        q = np.roll(p, -1, axis=0)
        if not self.fechado:
            curvo[-1] = True
        v = q - p
        t = np.clip(((eixo[:, None] - p) * v).sum(2) / np.maximum((v ** 2).sum(1), 1e-9), 0, 1)
        d = np.linalg.norm(eixo[:, None] - p - t[..., None] * v, axis=2)
        lado, longe = d.argmin(1), d.min(1)
        fora = longe > desvio_min
        if self.fechado and not fora.any() or fora.all() or not fora.any():
            return None
        inicios = np.nonzero(fora & ~np.roll(fora, 1))[0]
        for i in sorted(inicios, key=lambda i: -longe[i:i + 40].max()):
            a, b = int(i), int(i)
            while fora[b % m] and b < i + m:
                b += 1
            if b - a < 0.15 * self.mm:
                continue
            while longe[a % m] > 0.35 * desvio_min and a > i - m // 3:
                a -= 1
            while longe[b % m] > 0.35 * desvio_min and b < i + m // 2:
                b += 1
            if not self.fechado and (a < 0 or b >= m) or b - a > 0.6 * m:
                continue
            la, lb = int(lado[a % m]), int(lado[b % m])
            entre = [(la + k) % n for k in range((lb - la) % n + 1)]
            if any(curvo[k] for k in entre) or len(entre) > n - 1 and n > 3:
                continue
            if la == lb and t[a % m, la] > t[b % m, lb]:
                continue
            pe = [p[k] + t[j % m, k] * v[k] for j, k in ((a, la), (b, lb))]
            troco = np.vstack([pe[0], eixo[np.arange(a + 1, b) % m], pe[1]]).astype(np.float32)
            troco = cv2.approxPolyDP(troco[:, None], max(0.5 * desvio_min, 0.7), False)[:, 0]
            novos = [(float(x), float(y), 0) for x, y in troco]
            tirar = set(entre[1:])
            nova = []
            for k in range(n):
                if k not in tirar:
                    nova.append(linha[k])
                if k == la:
                    nova += novos
            nova = [z for k, z in enumerate(nova) if k == 0 or z[2] or nova[k - 1][2] or
                    np.hypot(z[0] - nova[k - 1][0], z[1] - nova[k - 1][1]) > 0.8]
            antes, depois = (self.diferencas(l).sum() for l in (linha, nova))
            if antes - depois > ganho_min + 1.0 * max(len(nova) - n, 0):
                return nova
        return None

    def arredondar(self, linha, eixo, ganho_min=12.0):
        """Troca quinas seguidas (uma a quatro) por curvas, onde o desenho fica mais parecido com a imagem.

        eixo: pontos no meio do traço, pelos quais passam as curvas novas.
        """
        linha = [(float(p[0]), float(p[1]), p[2]) for p in linha]
        linha = self._arredondar(linha, eixo, ganho_min)
        if self.fechado:
            # As quinas repartidas entre o fim e o princípio do anel veem-se noutra ordem.
            meio = len(linha) // 2
            while meio and any(p[2] & CURVA for p in linha[max(meio - 2, 0):meio]):
                meio -= 1
            linha = self._arredondar(linha[meio:] + linha[:meio], eixo, ganho_min)
        return linha

    def _arredondar(self, linha, eixo, ganho_min):
        i = 0 if self.fechado else 1
        while i < len(linha):
            melhor = None
            for quantas in (1, 2, 3, 4):
                cheio = self._bico_cheio(linha, i) if quantas == 1 else None
                if cheio:
                    continue
                trocas = _curvar(linha, eixo, i, quantas, self.fechado, self.mm)
                if not trocas:
                    continue
                # Quinas seguidas para o mesmo lado são um arco mal cortado: basta não ficar pior.
                minimo = 0.5 if trocas[0].em_arco else ganho_min
                if cheio is False:
                    minimo = ganho_min / 2
                zona = self._zona(trocas)
                antes = np.maximum(self.diferencas(linha, zona) - 0.2, 0).sum()
                for nova in trocas:
                    ganho = antes - np.maximum(self.diferencas(nova, zona) - 0.2, 0).sum() - 1.5 * (nova.curvas - 1)
                    if ganho > minimo and (melhor is None or ganho > melhor[0]):
                        melhor = ganho, nova
            if melhor:
                linha = melhor[1]
            i += 1
        return linha

    def _bico_cheio(self, linha, i):
        """Se o traço da imagem chega ao bico da quina i; None se o ângulo for pequeno para o saber."""
        a, b, c = (np.array(linha[k % len(linha)][:2]) for k in (i - 1, i, i + 1))
        u, w = ((q - p) / max(np.linalg.norm(q - p), 1e-9) for p, q in ((a, b), (b, c)))
        fora = u - w
        bico = self.largura / 2 / np.sqrt(max((1 + u @ w) / 2, 0.1))
        if bico < 0.6 * self.largura:
            return None
        x, y = np.round(b + fora / max(np.linalg.norm(fora), 1e-9) * max(0.75 * bico - 0.5, 0) - self.canto).astype(int)
        altura, largura = self.escuridao.shape
        return not (0 <= x < largura and 0 <= y < altura) or self.escuridao[y, x] > 0.5

    def _zona(self, trocas):
        """Retângulo que contém tudo o que muda."""
        pontos = np.array([p[:2] for t in trocas for p in t.mexidos])
        a = np.maximum(np.floor(pontos.min(0) - self.canto - self.largura).astype(int) - 2, 0)
        b = np.minimum(np.ceil(pontos.max(0) - self.canto + self.largura).astype(int) + 3, self.conta.shape[::-1])
        b = np.maximum(b, a + 1)
        return int(a[0]), int(a[1]), int(b[0]), int(b[1])


class _Troca(list):
    """Linha com curvas novas; `mexidos` são os pontos antigos e novos dessa parte."""


def _curvar(linha, eixo, i, quantas, fechado, mm):
    """Linhas em que as `quantas` quinas a partir de i dão lugar a uma curva pelo eixo do traço."""
    n = len(linha)
    if i + quantas > n or fechado and n < quantas + 2 or not fechado and i + quantas >= n:
        return []
    indices = [(i + k) % n for k in range(-1, quantas + 1)]
    def curva_em(k):
        return (fechado or 0 <= k < n) and bool(linha[k % n][2] & CURVA)
    fim = i + quantas - 1
    # As quinas têm de ser vértices, ligados entre si por lados retos.
    if any(curva_em(i - 1 - k) for k in range(2)) or any(curva_em(k) for k in range(i, fim)):
        return []
    reto_antes, reto_depois = not curva_em(i - 3), not curva_em(fim)
    if quantas == 1 and not (reto_antes and reto_depois):
        return []
    a, b, c, d = (np.array(linha[k][:2]) for k in (indices[0], indices[1], indices[-2], indices[-1]))
    antes, depois = np.linalg.norm(b - a), np.linalg.norm(d - c)
    if quantas > 1 and np.linalg.norm(c - b) > 2.5 * mm or min(antes, depois) < 1:
        return []
    u, w = (b - a) / antes, (d - c) / depois
    cantos = np.array([linha[k][:2] for k in indices])
    lados = np.diff(cantos, axis=0)
    voltas = np.degrees([np.arctan2(m[0] * v[1] - m[1] * v[0], m @ v) for m, v in zip(lados, lados[1:])])
    if np.abs(voltas).min() < 10:
        return []
    em_arco = quantas > 1 and (np.sign(voltas) == np.sign(voltas[0])).all() and \
        10 < np.abs(voltas).min() and np.abs(voltas).max() < 65 and \
        np.linalg.norm(lados[1:-1], axis=1).max() < 0.9 * mm
    if quantas > 1 and not em_arco:
        return []
    linhas = []
    # Cada ponta da curva fica num ponto do lado reto ou, com direção livre, na quina seguinte.
    if reto_antes:
        inicios = [(b - u * min(r * mm, 0.9 * antes), u) for r in RECUOS if r == RECUOS[0] or r * mm < antes]
        inicios += [(a, None)] if i > 0 and antes < 1.2 * mm else []
    else:
        inicios = [(b, u)]
    if reto_depois:
        fins = [(c + w * min(r * mm, 0.9 * depois), w) for r in RECUOS if r == RECUOS[0] or r * mm < depois]
        fins += [(d, None)] if i + quantas < n and depois < 1.2 * mm else []
    else:
        fins = [(c, w)]
    for (p, t0), (q, t1) in product(inicios, fins):
        ia, ib = (int(((eixo - x) ** 2).sum(1).argmin()) for x in (p, q))
        troco = np.vstack([eixo[ia:], eixo[:ib + 1]]) if fechado and ib < ia else eixo[ia:ib + 1]
        if len(troco) < 6:
            continue
        comprido = np.linalg.norm(np.diff(troco, axis=0), axis=1).sum()
        if comprido > 1.6 * (np.linalg.norm(p - b) + np.linalg.norm(b - c) + np.linalg.norm(c - q)):
            continue
        if _distancias(troco, cantos).max() < 0.7:
            continue  # as quinas já passam pelo eixo do traço
        troco = np.vstack([p, troco[1:-1], q])
        curvas = _curvas(troco, _ponta(troco, True, mm)[1] if t0 is None else t0,
                         _ponta(troco, False, mm)[1] if t1 is None else t1, 0.04 * mm, 6)
        if len(curvas) > 3:
            continue
        novos = []
        for z in curvas:
            novos += [(*z[0], CURVA), (*z[1], 0), (*z[2], 0)]
        antigos = linha[:i]
        novos[0] = (*p, linha[i][2] | CURVA)
        if t0 is None:
            novos[0] = (*a, linha[i - 1][2] | CURVA)
            antigos = linha[:i - 1]
        if t1 is not None:
            novos.append((*q, 0 if reto_depois else linha[fim][2]))
        nova = _Troca(antigos + novos + linha[i + quantas:])
        nova.mexidos = [a, b, c, d, *(linha[k][:2] for k in indices), *(z[:2] for z in novos)]
        nova.curvas, nova.em_arco = len(curvas), em_arco
        linhas.append(nova)
    return linhas


def _distancias(pontos, linha):
    """Distância de cada ponto à linha de segmentos."""
    vetores = np.diff(linha, axis=0)
    tamanhos = np.maximum((vetores ** 2).sum(1), 1e-9)
    saida = []
    for k in range(0, len(pontos), 400):
        d = pontos[k:k + 400, None] - linha[None, :-1]
        t = np.clip((d * vetores).sum(2) / tamanhos, 0, 1)
        saida.append(((d - t[..., None] * vetores) ** 2).sum(2).min(1) ** 0.5)
    return np.concatenate(saida)


def _afastamento(linha, contorno, fechado):
    """Maior distância da linha aos pontos densos do contorno, e destes à linha."""
    if fechado:
        linha = np.vstack([linha, linha[:1]])
    ida = max(float(((contorno - p) ** 2).sum(1).min()) for p in linha)
    return ida ** 0.5, float(_distancias(contorno, linha).max())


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
