"""Muros e vedações com o símbolo que a norma ISSprOM 2019-2 lhes dá.

O traço, os pontos e os riscos de um muro são um só símbolo com um significado:
513.1 muro transponível (pontos inteiros), 513.2 muro de suporte (meios pontos do lado mais
baixo), 516 vedação transponível, 518 vedação intransponível (riscos aos pares), 301.6 margem de
água intransponível. O símbolo desenha os pontos e os riscos a distâncias certas; quando na
imagem estão noutro sítio, a linha recebe pontos de traço (`TRACO`), que dividem essa contagem.
"""

from itertools import combinations

import cv2
import numpy as np
from scipy.ndimage import median_filter

from .cores import PALETA
from .formas import CURVA, achatar
from .omap import MEIO_PONTO_DE_MURO, MURO_LISO, PONTO_DE_MURO

TRACO = 32  # marca de ponto de traço no formato OMAP
# Distância da ponta ao primeiro símbolo, distância entre símbolos (mm) e se há sempre pelo menos um.
ESPACOS = {"513.1": (1.875, 3.75, False), "513.2": (0.85, 1.9, True),
           "516": (1.875, 3.75, True), "518": (2.325, 3.75, False),
           "201": (0.18, 0.75, False), "202.1": (0.18, 0.75, False)}
CURTO = 1.9  # muros mais curtos do que isto só levam um ponto, em mm
RAIO_DO_PONTO = 0.3  # dos meios pontos do 513.2, em mm
PAR = 0.9  # distância entre os dois riscos de um par do 518, em mm


def posicoes(comprimento, fim, passo, sempre):
    """Onde o Mapper põe os símbolos ao longo de um troço, na mesma unidade do comprimento."""
    if comprimento <= 0:
        return []
    cabem = max(0.0, comprimento - 2 * fim) / passo
    baixo, alto = int(np.floor(cabem)), int(np.ceil(cabem))
    n = min((alto, baixo), key=lambda k: abs(comprimento - k * passo - 2 * fim))
    if not (sempre or alto > 0 or comprimento > 2 * fim - passo / 2):
        return []
    escala = comprimento / (n * passo + 2 * fim)
    return [(fim + i * passo) * escala for i in range(n + 1)]


def dar_significado(objetos, rgb, mm):
    """Troca traços, pontos e riscos soltos pelos símbolos da norma."""
    escuro = np.clip(1 - rgb.max(axis=2).astype(np.float32) / 145, 0, 1)
    objetos = _margens_de_agua(_escarpas(objetos, mm), rgb, mm)
    return _muros_transponiveis(_vedacoes(objetos, mm), escuro, mm)


# Medidas ao longo de uma linha

class _Linha:
    def __init__(self, linha):
        self.linha = [(*p[:2], p[2] if len(p) > 2 else 0) for p in linha]
        self.pontos = np.array(achatar(self.linha), float)
        self.vetores = np.diff(self.pontos, axis=0)
        self.tamanhos = np.maximum(np.linalg.norm(self.vetores, axis=1), 1e-9)
        self.s = np.concatenate([[0], np.cumsum(self.tamanhos)])
        self.total = self.s[-1]

    def pe(self, p):
        """Ponto da linha mais próximo: (posição, distância com sinal; positiva à direita do sentido)."""
        d = np.asarray(p, float) - self.pontos[:-1]
        t = np.clip((d * self.vetores).sum(1) / self.tamanhos ** 2, 0, 1)
        r = d - self.vetores * t[:, None]
        i = int(np.linalg.norm(r, axis=1).argmin())
        cruz = self.vetores[i][0] * d[i][1] - self.vetores[i][1] * d[i][0]
        return self.s[i] + t[i] * self.tamanhos[i], np.linalg.norm(r[i]) * (1 if cruz >= 0 else -1)

    def em(self, s):
        i = int(np.clip(np.searchsorted(self.s, s, "right") - 1, 0, len(self.tamanhos) - 1))
        u = self.vetores[i] / self.tamanhos[i]
        return self.pontos[i] + u * (s - self.s[i]), u

    def trocos(self):
        """Lados e curvas: (posição inicial, posição final, pontos de controlo)."""
        i, k = 0, 0
        while i < len(self.linha) - 1:
            passo = 3 if self.linha[i][2] & CURVA else 1
            segmentos = 8 if passo == 3 else 1
            yield self.s[k], self.s[k + segmentos], [np.array(p[:2], float) for p in self.linha[i:i + passo + 1]]
            i, k = i + passo, k + segmentos

    def fatia(self, a, b):
        """A parte da linha entre duas posições."""
        saida = []
        for s0, s1, p in self.trocos():
            x, y = max(a, s0), min(b, s1)
            if y - x < 1e-3:
                continue
            t0, t1 = (0.0 if x <= s0 else self._t(s0, s1, x)), (1.0 if y >= s1 else self._t(s0, s1, y))
            if len(p) == 2:
                q = [p[0] + (p[1] - p[0]) * t for t in (t0, t1)]
            else:
                q = _parte_da_curva(p, t0, t1)
            saida += [(*q[0], CURVA if len(q) == 4 else 0)] + [(*c, 0) for c in q[1:-1]]
            fim = q[-1]
        return saida + [(*fim, 0)] if saida else []

    def _t(self, s0, s1, s):
        k = np.nonzero((self.s >= s0 - 1e-6) & (self.s <= s1 + 1e-6))[0]
        return float(np.interp(s, self.s[k], np.linspace(0, 1, len(k))))

    def cantos(self, minimo=35):
        """Posições das quinas."""
        lados = list(self.trocos())
        saida = []
        for (_, s, p), (_, _, q) in zip(lados, lados[1:]):
            u, v = p[-1] - p[-2], q[1] - q[0]
            if abs(np.degrees(np.arctan2(u[0] * v[1] - u[1] * v[0], u @ v))) > minimo:
                saida.append(s)
        return saida


def _parte_da_curva(p, a, b):
    """Curva de Bézier entre dois valores do parâmetro."""
    def dividir(q, t):
        niveis = [q]
        while len(niveis[-1]) > 1:
            n = niveis[-1]
            niveis.append([x + (y - x) * t for x, y in zip(n, n[1:])])
        return [n[0] for n in niveis], [n[-1] for n in niveis][::-1]
    if b < 1:
        p = dividir(p, b)[0]
    return dividir(p, a / b)[1] if a > 0 else p


def inverter(linha):
    """A mesma linha percorrida ao contrário, com as marcas de curva no novo início."""
    trocos, i = [], 0
    while i < len(linha) - 1:
        passo = 3 if linha[i][2] & CURVA else 1
        trocos.append(linha[i:i + passo + 1])
        i += passo
    saida = []
    for t in trocos[::-1]:
        t = t[::-1]
        saida += [(*t[0][:2], CURVA if len(t) == 4 else 0)] + [(*p[:2], 0) for p in t[1:-1]]
    return saida + [(*linha[0][:2], 0)]


# Posição dos pontos e dos riscos

def _divisoes(codigo, comprimento, vistos, grelha=0.1):
    """Pontos de traço com que o símbolo cai onde a imagem o mostra: (desvio, posições), em mm."""
    espacos = ESPACOS[codigo]

    def desvio(cortes):
        limites = [0, *cortes, comprimento]
        previstos = [a + p for a, b in zip(limites, limites[1:]) for p in posicoes(b - a, *espacos)]
        # Um símbolo previsto pode estar tapado na imagem; os que se veem têm de lá estar.
        longe = max((min((abs(p - v) for p in previstos), default=5.0) for v in vistos), default=0.0)
        return longe + 0.3 * max(len(previstos) - len(vistos), 0) + 5.0 * max(len(vistos) - len(previstos), 0)

    melhor = desvio(()), ()
    if melhor[0] < 0.15:
        return melhor
    lugares = np.arange(0.5, comprimento - 0.45, max(grelha, comprimento / 80)).tolist()
    for quantos in (1, 2):
        for cortes in combinations(lugares, quantos):
            d = desvio(cortes)
            if d < melhor[0] - (0.05 if len(cortes) > len(melhor[1]) else 0):
                melhor = d, cortes
        if melhor[0] < 0.15:
            break
    return melhor


def _com_divisoes(linha, cortes):
    limites = [0, *cortes, linha.total]
    saida = []
    for a, b in zip(limites, limites[1:]):
        parte = linha.fatia(a, b)
        if saida and parte:
            saida.pop()
            parte[0] = (*parte[0][:2], parte[0][2] | TRACO)
        saida += parte
    return saida


# Margens de água

def _margens_de_agua(objetos, rgb, mm):
    azul = np.abs(rgb.astype(np.int16) - np.array(PALETA["azul"])).max(axis=2) < 40

    def junto_a_agua(anel):
        linha = _Linha(anel)
        lados = np.zeros(2)
        lugares = np.arange(0.5, linha.total, 0.2 * mm)
        for s in lugares:
            p, u = linha.em(s)
            for i, sinal in enumerate((1, -1)):
                x, y = np.round(p + sinal * 0.24 * mm * np.array([-u[1], u[0]])).astype(int)
                lados[i] += 0 <= y < azul.shape[0] and 0 <= x < azul.shape[1] and azul[y, x]
        return len(lugares) and lados.max() > 0.6 * len(lugares)
    return [("301.6", t, a) if s == MURO_LISO and junto_a_agua(a[0]) else (s, t, a) for s, t, a in objetos]


# Muros transponíveis

def _muros_transponiveis(objetos, escuro, mm):
    pontos = [np.array(a[0][0][:2], float) for s, _, a in objetos if s in (PONTO_DE_MURO, MEIO_PONTO_DE_MURO)]
    medias = [a[0] for s, _, a in objetos if s in (MURO_LISO, "513.1", "513.2")]
    grossas = [a[0] for s, _, a in objetos if s == "515"]
    resto = [o for o in objetos if o[0] not in (MURO_LISO, PONTO_DE_MURO, MEIO_PONTO_DE_MURO, "513.1", "513.2", "515")]

    # Um muro grosso mais curto do que a norma permite (1 mm), ou grosso só no sítio de um ponto,
    # a continuar um transponível, é parte dele.
    ficam, cotos = [], []
    for g in grossas:
        curto = _Linha(g).total < 1.0 * mm
        com_ponto = _Linha(g).total < 2.6 * mm and any(abs(_Linha(g).pe(p)[1]) < 0.3 * mm for p in pontos)
        toca = any(np.hypot(p[0] - q[0], p[1] - q[1]) < 0.35 * mm
                   for m in medias for p in (m[0], m[-1]) for q in (g[0], g[-1]))
        engrossa = _Linha(g).total < 1.6 * mm and min(
            sum(_larguras(_Linha(g), s, escuro, mm)) for s in np.arange(0, _Linha(g).total, 0.5)) < 0.3
        if toca and (curto or engrossa):
            cotos.append(g)
        elif com_ponto:
            medias.append(g)
        else:
            ficam.append(g)
    inteiras, ficam, pequenos = ficam, [], []
    outros = [a[0] for s, t, a in resto if s in ("201", "202.1", "518")]
    for g in inteiras:
        for _ in range(2):  # as duas pontas
            g, fino = _ponta_fina(g, inteiras + outros, escuro, mm)
            pequenos += fino
            g = inverter(g)
        ficam.append(g)
    pontos = [p for p in pontos if all(abs(_Linha(c).pe(p)[1]) > 0.35 * mm for c in pequenos)]
    for c in cotos:
        medias.append(c)
        # Junto à ponta de um muro grosso, é ele que alarga o traço.
        pontos += [p for p in _pontos_no_coto(_Linha(c), escuro, mm, pontos)
                   if all(np.hypot(p[0] - q[0], p[1] - q[1]) > 0.45 * mm for g in ficam + outros for q in (g[0], g[-1]))]
    saida = [("515", "linha", [g]) for g in ficam]

    cadeias = [_Linha(c) for c in _emendar(medias, mm, pontos)]
    dos_pontos = [[] for _ in cadeias]
    for p in pontos:
        medidas = [c.pe(p) for c in cadeias]
        k = min(range(len(cadeias)), key=lambda i: abs(medidas[i][1]), default=None)
        if k is not None and abs(medidas[k][1]) < 0.32 * mm:
            if not _so_uma_quina(p, cadeias[k], medidas[k][0], escuro, mm):
                dos_pontos[k].append(medidas[k][0])
            continue
        linha = _seguir_do_ponto(p, escuro, mm)
        if linha is None:
            saida.append((PONTO_DE_MURO, "ponto", [[(*p, 0)]]))
        else:
            cadeias.append(linha)
            dos_pontos.append([linha.pe(p)[0]])
    for linha, vistos in zip(cadeias, dos_pontos):
        vistos.sort()  # o mesmo ponto pode ter sido visto nos dois lados de uma quina
        vistos = [s for i, s in enumerate(vistos) if not i or s - vistos[i - 1] > 0.6 * mm]
        muro = _muro(linha, sorted(vistos), escuro, mm)
        if 0.7 * mm < linha.total < CURTO * mm and muro[0] != "513.2":
            curto = _muro_curto(linha.pontos[0], linha.pontos[-1], ficam, escuro, mm)
            muro = ("513.2", "linha", [curto[1]]) if curto else muro
        saida.append(muro)
    saida += [("513.2", "linha", [c]) for c in pequenos]
    return resto + saida


def _so_uma_quina(p, linha, s, escuro, mm):
    """Numa quina viva o traço alarga sem haver ponto: à volta de um ponto, ou de meio, haveria mais preto."""
    if all(abs(c - s) > 0.3 * mm for c in linha.cantos(65)):
        return False
    volta = np.radians(np.arange(0, 360, 10))
    return np.mean([_tinta(escuro, p + 0.25 * mm * np.array([np.cos(a), np.sin(a)])) > 0.5 for a in volta]) < 0.58


def _ponta_fina(linha, grossas, escuro, mm):
    """Separa do fim de um muro grosso o último lado, se for um muro de suporte com um só ponto."""
    outras = [g for g in grossas if g is not linha and inverter(g) != linha]
    melhor = None
    for lados in (1, 2):  # a quina também pode ter ficado cortada
        if len(linha) < lados + 2 or any(p[2] & CURVA for p in linha[-lados - 3:]):
            break
        a, b = np.array(linha[-lados - 1][:2], float), np.array(linha[-1][:2], float)
        if 0.4 * mm < np.linalg.norm(b - a) < 1.3 * mm:
            curto = _muro_curto(a, b, outras + [linha[:-lados]], escuro, mm, linha[-lados - 1:])
            if curto and (melhor is None or curto[0] < melhor[0]):
                melhor = *curto, linha[:-lados]
    return (melhor[2], [melhor[1]]) if melhor else (linha, [])


def _muro_curto(a, b, grossas, escuro, mm, grosso=None):
    """Muro de suporte reto com um ponto ao meio, se for o que mais se parece com a imagem: (erro, linha).

    grosso: vértices do muro de 0,40 mm com que se compara; sem ele, compara-se com um traço sem ponto.
    """
    k, folga = 4, int(1.1 * mm)
    canto = np.maximum(np.floor(np.minimum(a, b)).astype(int) - folga, 0)
    fim = np.minimum(np.ceil(np.maximum(a, b)).astype(int) + folga, escuro.shape[::-1])
    largura, altura = fim - canto
    imagem = escuro[canto[1]:fim[1], canto[0]:fim[0]]

    def em(p):
        return np.round(((np.asarray(p, float) - canto + 0.5) * k - 0.5) * 16).astype(np.int32)

    def desenhar(p, q, espessura, lado=0):
        tela = np.zeros((altura * k, largura * k), np.uint8)
        u = (q - p) / max(np.linalg.norm(q - p), 1e-9)
        n = np.array([-u[1], u[0]])
        formas = [[p + n * espessura / 2, q + n * espessura / 2, q - n * espessura / 2, p - n * espessura / 2]]
        if lado:
            t = np.linspace(0, np.pi, 13)[:, None]
            formas.append((p + q) / 2 + RAIO_DO_PONTO * mm * (np.cos(t) * u + np.sin(t) * n * lado))
        for f in formas:
            cv2.fillPoly(tela, [em(f)], 255, shift=4)
        return cv2.resize(tela, (int(largura), int(altura)), interpolation=cv2.INTER_AREA) / 255

    conta = np.zeros((altura, largura), np.uint8)
    cv2.line(conta, *(tuple(int(v) for v in np.round(p - canto)) for p in (a, b)), 1, int(1.1 * mm))
    tudo = conta.sum()
    for g in grossas:  # o que os outros muros já tapam não conta
        cv2.polylines(conta, [np.round(np.array(achatar(g))[:, :2] - canto).astype(np.int32)], False, 0, int(0.45 * mm))
    if (conta > 0).sum() < 0.6 * tudo:
        return None
    conta = conta > 0

    def erro(*args):
        return float((np.abs(desenhar(*args) - imagem) * conta).sum())
    if grosso:
        v = np.array([p[:2] for p in grosso], float)
        inteiro = np.max([desenhar(p, q, 0.4 * mm) for p, q in zip(v, v[1:])], axis=0)
        referencia = float((np.abs(inteiro - imagem) * conta).sum())
    else:
        referencia = erro(a, b, 0.21 * mm)
    melhor = None
    for passo, alcance in ((2, 6), (0.75, 1.5)):
        centro = b if melhor is None else melhor[1]
        for dx in np.arange(-alcance, alcance + 0.1, passo):
            for dy in np.arange(-alcance, alcance + 0.1, passo):
                for lado in (1, -1):
                    q = centro + (dx, dy)
                    if np.linalg.norm(q - a) < 0.6 * mm:
                        continue
                    e = erro(a, q, 0.21 * mm, lado)
                    if melhor is None or e < melhor[0]:
                        melhor = e, q, lado
    if melhor is None or melhor[0] > 0.7 * referencia:
        return None
    e, q, lado = melhor
    linha = [(*a, 0), (*q, 0)]
    return e, linha if lado > 0 else linha[::-1]  # os meios pontos ficam à direita do sentido da linha


def _tinta(escuro, p):
    x, y = np.round(p).astype(int)
    return escuro[y, x] if 0 <= y < escuro.shape[0] and 0 <= x < escuro.shape[1] else 0.0


def _larguras(linha, s, escuro, mm, ate=0.5):
    """Preto contínuo para a direita e para a esquerda da linha, em mm."""
    p, u = linha.em(s)
    n = np.array([-u[1], u[0]])
    saida = []
    for sinal in (1, -1):
        d = 0.0
        while d < ate * mm and _tinta(escuro, p + sinal * d * n) > 0.5:
            d += 0.5
        saida.append(d / mm)
    return saida


def _pontos_no_coto(linha, escuro, mm, conhecidos):
    """O ponto que engrossou o traço, se ainda não for conhecido."""
    if any(abs(linha.pe(p)[1]) < 0.32 * mm for p in conhecidos):
        return []
    lugares = np.arange(0, linha.total + 0.1, 0.5)
    larguras = np.array([sum(_larguras(linha, s, escuro, mm)) for s in lugares])
    if len(larguras) > 6:  # um ponto não alarga o traço só num píxel
        larguras = median_filter(larguras, 7, mode="constant")
    k = np.nonzero(larguras > 0.9 * larguras.max())[0]
    if larguras.max() <= 0.34:
        return []
    p = linha.em(lugares[k].mean())[0]
    return [] if _bifurcacao(p, escuro, mm) else [p]


def _bifurcacao(p, escuro, mm, raio_mm=0.4):
    """Onde dois traços se separam o preto também alarga: à volta saem três traços, e um deles largo."""
    angulos = np.radians(np.arange(0, 360, 5))
    preto = np.array([_tinta(escuro, p + raio_mm * mm * np.array([np.cos(a), np.sin(a)])) > 0.5 for a in angulos])
    if preto.all() or not preto.any():
        return False
    preto = np.roll(preto, -int(np.argmin(preto)))  # começa num espaço claro
    inicios = np.nonzero(preto & ~np.roll(preto, 1))[0]
    larguras = [5 * int(np.argmin(np.append(preto[i:], False))) for i in inicios]
    return sum(w >= 15 for w in larguras) >= 3 and max(larguras) >= 45


def _emendar(linhas, mm, pontos=()):
    """Une as pontas que se tocam, com a quina onde os dois lados se cruzam.

    pontos: pontos de muro; um que fique na quina tapa-a, e as pontas param mais longe uma da outra.
    """
    linhas = [[(*p[:2], p[2] if len(p) > 2 else 0) for p in l] for l in linhas]

    def pontas():
        for i, a in enumerate(linhas):
            for j, b in enumerate(linhas):
                if i == j:
                    continue
                for x in (False, True):
                    for y in (False, True):
                        if i < j or (x, y) == (False, False):
                            p, q = a[0] if x else a[-1], b[-1] if y else b[0]
                            d = np.hypot(p[0] - q[0], p[1] - q[1])
                            if 0.35 * mm < d < 0.8 * mm and any(
                                    max(np.hypot(p[0] - c[0], p[1] - c[1]), np.hypot(q[0] - c[0], q[1] - c[1])) < 0.45 * mm
                                    for c in pontos):
                                d = 0.34 * mm
                            yield d, i, j, x, y
    while True:
        melhor = min(pontas(), default=None)
        if melhor is None or melhor[0] > 0.35 * mm:
            return linhas
        _, i, j, x, y = melhor
        a = inverter(linhas[i]) if x else linhas[i]
        b = inverter(linhas[j]) if y else linhas[j]
        p, q = np.array(a[-1][:2]), np.array(b[0][:2])
        u, v = p - np.array(a[-2][:2]), np.array(b[1][:2]) - q
        det = u[0] * v[1] - u[1] * v[0]
        meio = (p + q) / 2
        if abs(det) > 0.3 * np.linalg.norm(u) * np.linalg.norm(v):
            d = q - p
            quina = p + u * (d[0] * v[1] - d[1] * v[0]) / det
            if np.linalg.norm(quina - meio) < 0.4 * mm:
                meio = quina
        nova = a[:-1] + [(*meio, b[0][2])] + b[1:]
        linhas = [l for k, l in enumerate(linhas) if k not in (i, j)] + [nova]


def _seguir_do_ponto(p, escuro, mm):
    """Muro reto que passa por um ponto isolado, encostado a outra linha."""
    alcance = np.arange(0.36, 1.2, 0.05) * mm
    melhor = None
    for angulo in np.radians(np.arange(0, 180, 1.5)):
        u = np.array([np.cos(angulo), np.sin(angulo)])
        for desvio in np.arange(-0.15, 0.16, 0.05) * mm:
            c = p + desvio * np.array([-u[1], u[0]])
            tinta = np.mean([_tinta(escuro, c + s * d * u) for d in alcance for s in (1, -1)])
            valor = tinta - 0.2 * abs(desvio) / mm
            if melhor is None or valor > melhor[0]:
                melhor = valor, c, u
    _, c, u = melhor
    n = np.array([-u[1], u[0]])
    if melhor[0] < 0.85:
        return None

    def largura(q):
        return sum(_tinta(escuro, q + d * n) for d in np.arange(-0.5 * mm, 0.5 * mm, 0.5)) * 0.5 / mm
    pontas = []
    for sentido in (1, -1):
        d = 0.36 * mm
        while 0.14 < largura(c + sentido * d * u) < 0.32 and d < 12 * mm:
            d += 0.5
        pontas.append(c + sentido * d * u)
    linha = _Linha([(*pontas[1], 0), (*pontas[0], 0)])
    return linha if linha.total > 1.4 * mm else None


def _sob_o_preto(linha, ponta, escuro, mm, ate=1.6, passo=0.2):
    """Até onde se pode prolongar uma ponta sem sair do preto: (direção, [0, ...] em mm)."""
    p, u = linha.em(0 if ponta < 0 else linha.total)
    melhor = u, [0.0]
    for graus in (0, 10, -10, 20, -20, 30, -30, 45, -45, 60, -60):
        c, s = np.cos(np.radians(graus)), np.sin(np.radians(graus))
        v = np.array([c * u[0] - s * u[1], s * u[0] + c * u[1]])
        saida = [0.0]
        while saida[-1] < ate:
            d = saida[-1] + passo
            if min(_tinta(escuro, p + ponta * v * (d - k) * mm) for k in (0, passo / 3, 2 * passo / 3)) < 0.5:
                break
            saida.append(d)
        if len(saida) > len(melhor[1]):
            melhor = v, saida
    return melhor


def _prolongar(linha, antes, depois, direcoes=(None, None)):
    """Acrescenta comprimento às pontas, na direção que elas têm ou na indicada."""
    pontos = linha.linha
    if antes > 0:
        p, u = linha.em(0)
        reta = direcoes[0] is None and not pontos[0][2] & CURVA
        u = u if direcoes[0] is None else direcoes[0]
        pontos = [(*(p - u * antes), 0)] + pontos[1 if reta else 0:]
    if depois > 0:
        p, u = linha.em(linha.total)
        reta = direcoes[1] is None and len(list(linha.trocos())[-1][2]) == 2
        u = u if direcoes[1] is None else direcoes[1]
        pontos = (pontos[:-1] if reta else pontos) + [(*(p + u * depois), 0)]
    return _Linha(pontos)


def _tem_os_pontos(linha, codigo, cortes, escuro, mm):
    """O símbolo desenha pontos a espaços certos: a imagem tem de os mostrar na maior parte dos sítios."""
    limites = [0, *(c * mm for c in cortes), linha.total]
    lugares = [a + s * mm for a, b in zip(limites, limites[1:]) for s in posicoes((b - a) / mm, *ESPACOS[codigo])]
    if len(lugares) < 3:
        return True
    grossura = np.median([sum(_larguras(linha, s, escuro, mm)) for s in np.arange(0, linha.total, 0.15 * mm)])
    ha = [max(sum(_larguras(linha, s + d * mm, escuro, mm)) for d in (-0.2, -0.1, 0, 0.1, 0.2)) > grossura + 0.08
          for s in lugares]
    return 2 * sum(ha) >= len(ha)


def _muro(linha, vistos, escuro, mm):
    """Muro transponível (513.1) ou de suporte (513.2), conforme os pontos sejam inteiros ou meios."""
    lados = []
    for s in vistos:
        cheios = [np.median([_larguras(linha, s + d, escuro, mm)[i] for d in (-1.5, 0, 1.5)]) > 0.2 for i in (0, 1)]
        lados.append(int(cheios[0]) - int(cheios[1]))
    if vistos and 2 * abs(sum(lados)) > len(lados):
        codigo = "513.2"
        if sum(lados) < 0:  # os meios pontos ficam à direita do sentido da linha
            linha = _Linha(inverter(linha.linha))
            vistos = [linha.total - s for s in vistos][::-1]
    else:
        codigo = "513.1"
    cortes = ()
    if not vistos:
        codigo = MURO_LISO  # não se inventam pontos que a imagem não mostra
    if vistos:
        # O muro pode começar por baixo de outro traço preto: experimenta-se prolongá-lo.
        (u, antes), (v, depois) = _sob_o_preto(linha, -1, escuro, mm), _sob_o_preto(linha, 1, escuro, mm)
        melhor = None
        for a in antes:
            for b in depois:
                desvio, divisoes = _divisoes(codigo, linha.total / mm + a + b, [s / mm + a for s in vistos],
                                             0.1 if a == b == 0 else 0.3)
                valor = desvio + 0.06 * (a + b)
                if melhor is None or valor < melhor[0] - 1e-6:
                    melhor = valor, a, b, divisoes
        _, a, b, cortes = melhor
        inteira = _prolongar(linha, a * mm, b * mm, (u, v))
        if not _tem_os_pontos(inteira, codigo, cortes, escuro, mm):
            return MURO_LISO, "linha", [linha.linha]
        linha = inteira
    return codigo, "linha", [_com_divisoes(linha, [c * mm for c in cortes])]


# Escarpas

def _riscos_perpendiculares(linha, riscos, mm):
    """Riscos que saem da linha a direito: [(posição na linha, lado, índice)]."""
    achados = []
    for k, p, q in riscos:
        (_, a), (_, b) = linha.pe(p), linha.pe(q)
        if abs(a) > abs(b):
            p, q, a, b = q, p, b, a
        if abs(a) > 0.45 * mm or not 0.55 * mm < abs(b) < 0.95 * mm:
            continue
        s, _ = linha.pe(p)
        x, u = linha.em(s)
        d = q - p
        ao_longo = d @ u
        if abs(ao_longo) < 0.27 * np.linalg.norm(d):
            achados.append(((p - x) @ u + s, 1 if b > 0 else -1, k))
    return sorted(achados)


def _filas(achados, passo):
    """Riscos seguidos do mesmo lado, com a distância da norma ou os do meio tapados; pelo menos três."""
    filas = []
    for lado in (1, -1):
        atual = []
        for s, l, k in achados:
            if l != lado:
                continue
            saltos = (s - atual[-1][0]) / passo if atual else 0
            if atual and saltos < 0.4:  # o mesmo risco partido em dois
                continue
            # A última distância antes de uma quina pode ser outra.
            if atual and not (0.7 < saltos < 1.3 or saltos < 4.3 and abs(saltos - round(saltos)) < 0.22):
                filas.append((lado, atual))
                atual = []
            atual.append((s, k))
        filas.append((lado, atual))
    return sorted((f for f in filas if len(f[1]) >= 3), key=lambda f: f[1][0][0])


def _escarpas(objetos, mm):
    """Traços com riscos perpendiculares de um lado: 201 se forem grossos, 202.1 se forem médios."""
    riscos = list(_riscos(objetos, mm))
    if len(riscos) < 3:
        return objetos
    meios = np.array([(p + q) / 2 for _, p, q in riscos])
    retirar, novos = set(), []
    for k, (codigo, _, aneis) in enumerate(objetos):
        if codigo not in ("515", MURO_LISO):
            continue
        linha = _Linha(aneis[0])
        if linha.total < 1.6 * mm:
            continue
        baixo, alto = linha.pontos.min(axis=0) - mm, linha.pontos.max(axis=0) + mm
        perto = np.nonzero(((meios > baixo) & (meios < alto)).all(axis=1))[0]
        filas = _filas(_riscos_perpendiculares(linha, [riscos[i] for i in perto if riscos[i][0] != k], mm), 0.75 * mm)
        fim = 0.0
        partes = []
        for lado, fila in filas:
            a, b = fila[0][0] - 0.18 * mm, fila[-1][0] + 0.18 * mm
            a = fim if a - fim < 1.0 * mm else a
            b = linha.total if linha.total - b < 1.0 * mm else b
            if b - a < 1.6 * mm:
                continue
            partes.append((a, b, lado, fila))
            fim = b
        if not partes:
            continue
        retirar.add(k)
        fim = 0.0
        for a, b, lado, fila in partes:
            if a - fim > 0.3 * mm:
                novos.append((codigo, "linha", [linha.fatia(fim, a)]))
            parte = _Linha(linha.fatia(a, b))
            vistos = [s - a for s, _ in fila]
            if lado < 0:  # os riscos ficam à direita do sentido da linha
                parte = _Linha(inverter(parte.linha))
                vistos = [parte.total - s for s in vistos][::-1]
            novo = "201" if codigo == "515" else "202.1"
            novos.append((novo, "linha", [_com_divisoes(parte, _divisoes_nas_quinas(novo, parte, vistos, mm))]))
            retirar.update(i for _, i in fila)
            fim = b
        if linha.total - fim > 0.3 * mm:
            novos.append((codigo, "linha", [linha.fatia(fim, linha.total)]))
    return [o for k, o in enumerate(objetos) if k not in retirar] + novos


def _divisoes_nas_quinas(codigo, linha, vistos, mm):
    """As quinas em que a contagem dos riscos recomeça, se com isso ficarem mais perto dos que se veem."""
    def desvio(cortes):
        limites = [0, *cortes, linha.total]
        previstos = np.array([a + p * mm for a, b in zip(limites, limites[1:])
                              for p in posicoes((b - a) / mm, *ESPACOS[codigo])])
        return np.mean([np.abs(previstos - v).min() for v in vistos]) if len(previstos) else np.inf
    cortes = []
    melhor = desvio(cortes)
    for c in linha.cantos():
        if 0.4 * mm < c < linha.total - 0.4 * mm:
            d = desvio(sorted([*cortes, c]))
            if d < melhor - 0.02 * mm:
                cortes, melhor = sorted([*cortes, c]), d
    return cortes


# Vedações

def _riscos(objetos, mm):
    for k, (s, _, a) in enumerate(objetos):
        if s in ("501.1", MURO_LISO) and len(a[0]) <= 7 and 0.28 * mm < _Linha(a[0]).total < 0.95 * mm:
            yield k, np.array(a[0][0][:2], float), np.array(a[0][-1][:2], float)


def _riscos_da_linha(linha, riscos, mm):
    """Riscos que saem da linha com a inclinação da norma (60 graus): (posição na linha, lado, índice)."""
    achados = []
    for k, p, q in riscos:
        (_, a), (_, b) = linha.pe(p), linha.pe(q)
        if abs(a) > abs(b):
            p, q, a, b = q, p, b, a
        if abs(a) > 0.5 * mm or not 0.4 * mm < abs(b) < 0.85 * mm:
            continue
        s, _ = linha.pe(p)
        x, u = linha.em(s)
        lado = 1 if b > 0 else -1
        d = q - p
        ao_longo, afastar = d @ u, (d @ np.array([-u[1], u[0]])) * lado
        # O símbolo só existe com os riscos inclinados para a frente quando ficam à direita.
        if afastar <= 0 or not 0.2 < lado * ao_longo / afastar < 1.2:
            continue
        # Prolonga-se o risco até ao eixo.
        achados.append(((p - x) @ u + s - ao_longo / afastar * abs(a), lado, k))
    return sorted(achados)


def _vedacoes(objetos, mm):
    riscos = list(_riscos(objetos, mm))
    retirar, novos = set(), []
    for k, (codigo, _, aneis) in enumerate(objetos):
        if codigo not in ("515", MURO_LISO):
            continue
        linha = _Linha(aneis[0])
        achados = _riscos_da_linha(linha, riscos, mm)
        partes = []
        for lado in (1, -1):
            deste = [(s, r) for s, l, r in achados if l == lado]
            if codigo == MURO_LISO:  # riscos isolados numa linha média
                # Um só risco numa das pontas é um traço vizinho, não o risco de uma vedação.
                if len(deste) > 1 or deste and 0.2 < deste[0][0] / linha.total < 0.8:
                    partes.append((*_troco_da_vedacao("516", linha, [s for s, _ in deste], mm), lado, "516",
                                   [r for _, r in deste], [s for s, _ in deste]))
                continue
            pares = [((a + b) / 2, (i, j)) for (a, i), (b, j) in zip(deste, deste[1:])
                     if abs(b - a - PAR * mm) < 0.25 * mm]
            if pares:
                partes.append((*_troco_da_vedacao("518", linha, [s for s, _ in pares], mm), lado, "518",
                               [r for _, par in pares for r in par], [s for s, _ in pares]))
        if not partes:
            continue
        retirar.add(k)
        cantos = linha.cantos()
        fim = 0.0
        for a, b, lado, novo, usados, vistos in sorted(partes):
            a = max(a, fim)
            if b - a < 0.5 * mm:
                continue
            if a - fim > 0.3 * mm:
                novos.append((codigo, "linha", [linha.fatia(fim, a)]))
            # Na quina onde a linha se divide, o bico fica cheio se uma das partes o passar.
            antes, depois = (0.2 * mm * any(abs(c - x) < 1 for c in cantos) for x in (a, b))
            parte = _prolongar(_Linha(linha.fatia(a, b)), antes, depois)
            vistos = [s - a + antes for s in vistos]
            if lado < 0:
                parte = _Linha(inverter(parte.linha))
                vistos = [parte.total - s for s in vistos][::-1]
            _, cortes = _divisoes(novo, parte.total / mm, [s / mm for s in vistos])
            novos.append((novo, "linha", [_com_divisoes(parte, [c * mm for c in cortes])]))
            retirar.update(usados)
            fim = b
        if linha.total - fim > 0.3 * mm:
            novos.append((codigo, "linha", [linha.fatia(fim, linha.total)]))
    return [o for k, o in enumerate(objetos) if k not in retirar] + novos


def _troco_da_vedacao(codigo, linha, vistos, mm):
    """Parte da linha a que os riscos pertencem: entre quinas, a mais longa em que a contagem bate certo."""
    limites = sorted({0.0, linha.total, *linha.cantos()})
    antes = [s for s in limites if s < vistos[0] - 0.4 * mm] or [0.0]
    depois = [s for s in limites if s > vistos[-1] + 0.4 * mm] or [linha.total]
    opcoes = []
    for a in antes:
        for b in depois:
            previstos = posicoes((b - a) / mm, *ESPACOS[codigo])
            aqui = [(s - a) / mm for s in vistos]
            certo = len(previstos) == len(aqui) and max(abs(x - y) for x, y in zip(previstos, aqui)) < 0.45
            opcoes.append((not certo, a - b if certo else b - a, a, b))
    errado, _, a, b = min(opcoes)
    if errado:  # muda de símbolo a meio de um lado: fica com o comprimento que os riscos pedem
        folga = ESPACOS[codigo][0] * mm
        a, b = max(antes[-1], vistos[0] - folga), min(depois[0], vistos[-1] + folga)
    return a, b
