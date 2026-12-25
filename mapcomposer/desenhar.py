"""Desenha um ficheiro .omap como imagem, para o comparar com o mapa de partida.

Lê as definições dos símbolos no próprio ficheiro: larguras, traços, cores e a ordem em
que as cores se sobrepõem. Não desenha textos.
"""

import argparse
import xml.etree.ElementTree as ET

import cv2
import numpy as np

from .cores import PALETA
from .formas import achatar
from .omap import NS, ler_coordenadas
from .significado import TRACO, posicoes

FINO = 4  # subdivisões de cada píxel
# O preenchimento do OpenCV inclui a orla: alarga cada forma cerca de meia subdivisão para cada lado.
ORLA = 0.445
VAZIO = 255  # prioridade onde não há nada desenhado
CIRCULO = np.column_stack([f(np.linspace(0, 2 * np.pi, 48, endpoint=False)) for f in (np.cos, np.sin)])

# Cores do conjunto ISSprOM do Mapper que têm correspondência medida na imagem.
CORES = {
    "Black 100%": "preto", "Black 50%": "edificio", "Black 20%": "cobertura",
    "Green 100%": "verde", "Green 100% for area features": "verde", "Green 100% for undergrowth": "verde", "Blue 30%": "azul_30", "Green 60%": "verde_60", "Green 30%": "verde_30",
    "Blue 100%": "azul", "Blue 100% for area features": "azul", "Blue 70%": "azul_agua", "Black 30% for bare rock": "cinzento_35", "Brown 100%": "castanho",
    "Lower brown 50%": "pavimento_transito", "Lower brown 30%": "pavimento",
    "Green 50%/Yellow 100%": "area_interdita", "Yellow 100%": "terreno_aberto",
    "Yellow 50%": "terreno_aberto_irregular", "Purple 50%": "roxo",
    "Purple for course overprint": "roxo_escuro", "Purple for track symbols": "roxo_escuro",
    "Black for open land": "preto", "Black below lower light brown": "preto",
}


def _n(nome):
    return f"{{{NS}}}{nome}"


def _num(elemento, nome, omissao=0):
    return int(elemento.get(nome, omissao))


class Desenho:
    """Regista as formas de cada objeto, em subdivisões de píxel, e pinta-as por janelas.

    Uma forma é (prioridade da cor, conteúdo): uma matriz de polígonos convexos (n, lados, 2), uma
    lista de anéis em que os segundos são buracos, ou um `Padrao`.
    """

    def __init__(self, ficheiro, ppp, tamanho=(1, 1), padroes=True):
        self.padroes = padroes
        self.raiz = ET.parse(ficheiro).getroot()
        self.k = ppp / 25400 * FINO
        self.largura, self.altura = tamanho
        self.cores = {}
        for c in self.raiz.iter(_n("color")):
            nome = c.get("name")
            if nome in CORES:
                rgb = PALETA[CORES[nome]]
            else:
                tinta = [float(c.get(x, 0)) for x in "cmyk"]
                rgb = [round(255 * (1 - min(1, x + tinta[3]))) for x in tinta[:3]]
            self.cores[int(c.get("priority"))] = tuple(int(v) for v in rgb)
        self.simbolos = {s.get("id"): s for s in self.raiz.iter(_n("symbol")) if s.get("id") is not None}
        self.formas = []

    def _na_tela(self, aneis):
        """Passa os anéis para subdivisões, sem a orla que o preenchimento acrescenta."""
        aneis = [np.asarray(a, float) * self.k + (FINO - 1) / 2 for a in aneis]
        return [encolher(a, -ORLA if i else ORLA) for i, a in enumerate(aneis)]

    def poligono(self, cor, aneis):
        if cor >= 0 and aneis:
            self.formas.append((cor, self._na_tela(aneis)))

    def tracejar(self, pontos, simbolo):
        """Divide a linha nos traços do símbolo."""
        if simbolo.get("dashed") != "true":
            return [pontos]
        traco, falha = _num(simbolo, "dash_length", 4000), _num(simbolo, "break_length", 1000)
        lados = np.linalg.norm(np.diff(pontos, axis=0), axis=1)
        total = lados.sum()
        n = max(1, round((total + falha) / (traco + falha)))
        escala = total / (n * traco + (n - 1) * falha)
        acumulado = np.concatenate([[0], np.cumsum(lados)])

        def em(s):
            i = min(max(np.searchsorted(acumulado, s, "right") - 1, 0), len(lados) - 1)
            return pontos[i] + (pontos[i + 1] - pontos[i]) * (s - acumulado[i]) / max(lados[i], 1e-9)
        saida = []
        for j in range(n):
            a = j * (traco + falha) * escala
            b = a + traco * escala
            meio = [p for p, s in zip(pontos, acumulado) if a < s < b]
            saida.append(np.array([em(a), *meio, em(b)]))
        return saida

    def traco(self, cor, pontos, largura, fechado=False, ponta=0, uniao=1):
        if cor < 0 or largura <= 0:
            return
        pontos = np.asarray(pontos, float)
        pontos = pontos[np.concatenate([[True], np.linalg.norm(np.diff(pontos, axis=0), axis=1) > 0.5])].copy()
        if len(pontos) < 2:
            return
        if fechado and np.linalg.norm(pontos[0] - pontos[-1]) < 1:
            pontos = pontos[:-1]
        quadros = poligonos_do_traco(pontos, largura, fechado, ponta, uniao, ORLA / self.k)
        self.formas.append((cor, quadros * self.k + (FINO - 1) / 2))
        if uniao == 2:
            u = np.diff(np.vstack([pontos[-1:], pontos, pontos[:1]]) if fechado else pontos, axis=0)
            u /= np.maximum(np.linalg.norm(u, axis=1), 1e-9)[:, None]
            # Entre dois segmentos quase alinhados, a falha não chega a uma subdivisão.
            abre = np.linalg.norm(np.diff(u, axis=0), axis=1) * largura / 2 * self.k > 0.3
            self.circulo(cor, (pontos if fechado else pontos[1:-1])[abre], largura / 2)
        if ponta == 1 and not fechado:
            self.circulo(cor, pontos[[0, -1]], largura / 2)

    def circulo(self, cor, centros, raio):
        """Um ou mais círculos cheios, já sem a orla."""
        raio = raio * self.k - ORLA
        centros = np.atleast_2d(centros)
        if cor >= 0 and raio > 0 and len(centros):
            self.formas.append((cor, centros[:, None] * self.k + (FINO - 1) / 2 + raio * CIRCULO))

    def linha(self, simbolo, pontos, fechado, divisoes=()):
        s = simbolo.find(_n("line_symbol"))
        pontos = np.asarray(pontos, float)
        tracos = self.tracejar(pontos, s)
        fechado = fechado and len(tracos) == 1
        largura = _num(s, "line_width")
        for t in tracos:
            self.traco(_num(s, "color", -1), t, largura, fechado, _num(s, "cap_style"), _num(s, "join_style"))
        for i, borda in enumerate(s.iter(_n("border"))):
            desvio = (largura + _num(borda, "width")) / 2 + _num(borda, "shift")
            lados = (1, -1) if len(list(s.iter(_n("border")))) == 1 else ((1,) if i == 0 else (-1,))
            for lado in lados:
                for t in tracos:
                    self.traco(_num(borda, "color", -1), _deslocar(t, lado * desvio), _num(borda, "width"))
        meio = s.find(_n("mid_symbol"))
        if meio is not None and meio.find(_n("symbol")) is not None:
            passo = _num(s, "segment_length", 4000)
            fim = _num(s, "end_length")
            lados = np.linalg.norm(np.diff(pontos, axis=0), axis=1)
            total, acumulado = lados.sum(), np.concatenate([[0], np.cumsum(lados)])
            if fim and passo:
                limites = [0, *divisoes, total]
                sempre = s.get("show_at_least_one_symbol") == "true"
                lugares = [a + d for a, b in zip(limites, limites[1:]) for d in posicoes(b - a, fim, passo, sempre)]
            else:
                n = max(1, round(total / passo)) if passo else 1
                lugares = [total * j / n for j in range(n + 1)]
            for d in lugares:
                i = min(max(np.searchsorted(acumulado, d, "right") - 1, 0), len(lados) - 1)
                u = (pontos[i + 1] - pontos[i]) / max(lados[i], 1e-9)
                self.ponto(meio.find(_n("symbol")), pontos[i] + u * (d - acumulado[i]), np.arctan2(u[1], u[0]))

    def ponto(self, simbolo, centro, angulo=0.0):
        s = simbolo.find(_n("point_symbol"))
        if s is None:
            return
        raio, borda = _num(s, "inner_radius"), _num(s, "outer_width")
        self.circulo(_num(s, "inner_color", -1), centro, raio)
        if borda and _num(s, "outer_color", -1) >= 0:
            t = np.linspace(0, 2 * np.pi, 64, endpoint=False)
            aro = [np.column_stack([centro[0] + r * np.cos(t), centro[1] + r * np.sin(t)])
                   for r in (raio + borda, raio)]
            self.poligono(_num(s, "outer_color", -1), aro)
        c, sn = np.cos(angulo), np.sin(angulo)
        for e in s.findall(_n("element")):
            objeto = e.find(_n("object"))
            partes = ler_coordenadas(objeto.find(_n("coords")).text)
            partes = [np.array([(x * c - y * sn + centro[0], x * sn + y * c + centro[1])
                                for x, y in achatar(p)]) for p in partes]
            self.objeto(e.find(_n("symbol")), partes, angulo)

    def padrao(self, padrao, partes):
        """Linhas (tipo 1) ou pontos (tipo 2) repetidos, recortados pela área."""
        ponto = padrao.find(_n("symbol"))
        s = None if ponto is None else ponto.find(_n("point_symbol"))
        cor = _num(padrao, "color", -1) if s is None else _num(s, "inner_color", -1)
        passo, entre = _num(padrao, "line_spacing"), _num(padrao, "point_distance")
        if cor < 0 or not passo:
            return
        self.formas.append((cor, Padrao(
            self._na_tela(partes), self.k, -float(padrao.get("angle", 0)), passo, _num(padrao, "line_offset"),
            _num(padrao, "line_width") if s is None else 2 * _num(s, "inner_radius"),
            None if s is None else entre, _num(padrao, "offset_along_line"))))

    def objeto(self, simbolo, partes, angulo=0.0, divisoes=()):
        tipo = simbolo.get("type")
        if tipo == "1":
            self.ponto(simbolo, partes[0][0], angulo)
        elif tipo == "2":
            for p in partes:
                self.linha(simbolo, p, np.linalg.norm(p[0] - p[-1]) < 1 and len(p) > 3, divisoes)
        elif tipo == "4":
            self.poligono(_num(simbolo.find(_n("area_symbol")), "inner_color", -1), partes)
            for padrao in simbolo.find(_n("area_symbol")).findall(_n("pattern")) if self.padroes else ():
                self.padrao(padrao, partes)
        elif tipo == "16":
            for parte in simbolo.iter(_n("part")):
                sub = self.simbolos.get(parte.get("symbol")) if parte.get("symbol") else parte.find(_n("symbol"))
                if sub is not None:
                    self.objeto(sub, partes, angulo)

    def listar(self):
        """Regista as formas de todos os objetos do ficheiro."""
        self.formas = []
        for grupo in self.raiz.iter(_n("objects")):
            for o in grupo.findall(_n("object")):
                simbolo = self.simbolos.get(o.get("symbol"))
                if simbolo is None:
                    continue
                aneis = ler_coordenadas(o.find(_n("coords")).text, 1 | TRACO)
                partes = [np.array(achatar(p), float) for p in aneis]
                self.objeto(simbolo, partes, -float(o.get("rotation", 0)), _divisoes(aneis[0]))
        return self.formas

    def imagem(self, fundo=(255, 255, 255), lado=1024):
        """Desenha o mapa inteiro, por blocos."""
        formas = self.listar()
        caixas = [caixas_das_formas(f) for _, f in formas]
        cores = np.full((256, 3), fundo, np.uint8)
        for prioridade, cor in self.cores.items():
            cores[prioridade] = cor
        saida = np.empty((self.altura, self.largura, 3), np.uint8)
        for y in range(0, self.altura, lado):
            for x in range(0, self.largura, lado):
                janela = (x, y, min(x + lado, self.largura), min(y + lado, self.altura))
                tela = pintar(formas, janela, caixas)
                saida[y:janela[3], x:janela[2]] = cv2.resize(cores[tela], (janela[2] - x, janela[3] - y),
                                                             interpolation=cv2.INTER_AREA)
        return saida


class Padrao:
    """Riscas ou pontos repetidos dentro de uma área; medidas em milésimos de milímetro."""

    def __init__(self, aneis, k, angulo, passo, desvio, largura, entre=None, avanco=0):
        self.aneis, self.k, self.angulo, self.passo, self.desvio = aneis, k, angulo, passo, desvio
        self.largura, self.entre, self.avanco = largura, entre, avanco

    def pintar(self, tela, canto, cor):
        aneis = [np.round((a - canto) * 16).astype(np.int32) for a in self.aneis]
        tudo = np.vstack(aneis) // 16
        x0, y0 = np.maximum(tudo.min(0) - 2, 0)
        x1, y1 = np.minimum(tudo.max(0) + 3, tela.shape[::-1])
        if x1 <= x0 or y1 <= y0:
            return
        area = np.zeros((y1 - y0, x1 - x0), np.uint8)
        cv2.fillPoly(area, [a - np.array([x0, y0]) * 16 for a in aneis], 1, shift=4)
        yy, xx = np.mgrid[y0:y1, x0:x1].astype(np.float32)
        xx, yy = (xx + np.float32(canto[0])) / self.k, (yy + np.float32(canto[1])) / self.k
        u = xx * np.cos(self.angulo) + yy * np.sin(self.angulo)
        v = -xx * np.sin(self.angulo) + yy * np.cos(self.angulo) - self.desvio
        dv = np.abs(np.mod(v + self.passo / 2, self.passo) - self.passo / 2)
        if self.entre is not None:
            dv = np.hypot(np.mod(u - self.avanco + self.entre / 2, self.entre) - self.entre / 2, dv)
        tela[y0:y1, x0:x1][(dv <= self.largura / 2) & (area > 0)] = cor


def caixas_das_formas(f):
    """Caixa de cada polígono convexo, ou a do polígono inteiro: (n, 4)."""
    if isinstance(f, np.ndarray):
        return np.hstack([f.min(axis=1), f.max(axis=1)])
    anel = (f.aneis if isinstance(f, Padrao) else f)[0]
    return np.array([[*anel.min(axis=0), *anel.max(axis=0)]])


def pintar(formas, janela, caixas=None):
    """Prioridade da cor que fica por cima em cada subdivisão; janela em píxeis (x0, y0, x1, y1)."""
    x0, y0, x1, y1 = (v * FINO for v in janela)
    tela = np.full((y1 - y0, x1 - x0), VAZIO, np.uint8)
    canto = np.array([x0, y0], float)
    partes = []
    for i, (cor, f) in enumerate(formas):
        c = caixas[i] if caixas else caixas_das_formas(f)
        dentro = (c[:, 0] < x1) & (c[:, 1] < y1) & (c[:, 2] >= x0) & (c[:, 3] >= y0)
        if not dentro.any():
            continue
        if isinstance(f, np.ndarray):
            f = np.round((f[dentro] - canto) * 16).astype(np.int32)
        elif isinstance(f, list):  # os buracos longe da janela não contam
            f = [np.round((a - canto) * 16).astype(np.int32) for j, a in enumerate(f) if not j or len(f) < 4
                 or ((a.min(0) < (x1, y1)).all() and (a.max(0) >= (x0, y0)).all())]
        partes.append((cor, f))
    for cor, f in sorted(partes, key=lambda p: -p[0]):
        if isinstance(f, np.ndarray):
            for q in f:
                cv2.fillConvexPoly(tela, q, cor, shift=4)
        elif isinstance(f, list):
            cv2.fillPoly(tela, f, cor, shift=4)
        else:
            f.pintar(tela, canto, cor)
    return tela


def poligonos_do_traco(pontos, largura, fechado, ponta, uniao, orla=0.0):
    """Quadriláteros de um traço, já sem a orla: um por segmento e, nas uniões em bico, um por vértice."""
    pontos = np.asarray(pontos, float)
    meia = max(largura / 2 - orla, 0.1 * orla)
    if fechado:
        a, b = pontos, np.roll(pontos, -1, axis=0)
    else:
        a, b = pontos[:-1].copy(), pontos[1:].copy()
    v = b - a
    n = np.maximum(np.linalg.norm(v, axis=1), 1e-9)
    u = v / n[:, None]
    if not fechado and ponta != 1:  # a orla também alonga as pontas
        a[0] += u[0] * min(orla, 0.4 * n[0])
        b[-1] -= u[-1] * min(orla, 0.4 * n[-1])
    lado = np.column_stack([-u[:, 1], u[:, 0]]) * meia
    quadros = np.stack([a + lado, b + lado, b - lado, a - lado], axis=1)
    if uniao == 2 or len(u) < 2 and not fechado:
        return quadros
    # Bico entre cada segmento e o seguinte.
    u1, l1, p = (u, lado, b) if fechado else (u[:-1], lado[:-1], pontos[1:-1])
    u2, l2 = (np.roll(q, -1, axis=0) if fechado else q[1:] for q in (u, lado))
    cruz, ponto = u1[:, 0] * u2[:, 1] - u1[:, 1] * u2[:, 0], (u1 * u2).sum(1)
    certos = (ponto > -0.7) & (np.abs(cruz) > 1e-4)  # nos ângulos muito agudos, o bico é cortado
    p, l1, l2 = p[certos], l1[certos], l2[certos]
    fora = np.where(cruz[certos] > 0, -1, 1)[:, None]
    soma = l1 + l2
    bico = soma * (2 * meia ** 2 / np.maximum((soma ** 2).sum(1), 1e-9))[:, None]
    return np.concatenate([quadros, np.stack([p, p + fora * l1, p + fora * bico, p + fora * l2], axis=1)])


def encolher(anel, d):
    """Recua o contorno d para dentro da forma (para fora, se d for negativo)."""
    if len(anel) < 3:
        return anel
    lado = np.empty(anel.shape)
    lado[:-1], lado[-1] = anel[1:] - anel[:-1], anel[0] - anel[-1]
    n = np.sqrt(lado[:, 0] ** 2 + lado[:, 1] ** 2)
    certos = n > 1e-6
    if not certos.all():
        if certos.sum() < 3:
            return anel
        anel, lado, n = anel[certos], lado[certos], n[certos]
    x, y = (anel - anel[0]).T
    if (x * lado[:, 1] - lado[:, 0] * y).sum() < 0:
        d = -d
    normal = np.empty(anel.shape)
    normal[:, 0], normal[:, 1] = -lado[:, 1] / n, lado[:, 0] / n
    soma = normal.copy()
    soma[1:] += normal[:-1]
    soma[0] += normal[-1]
    # O vértice fica à distância d dos dois lados; nos bicos muito agudos, limita-se o recuo.
    return anel + soma * (2 * d / np.maximum((soma ** 2).sum(1), 0.5))[:, None]


def _divisoes(anel):
    """Distâncias, desde o início da linha, dos pontos de traço."""
    return [np.linalg.norm(np.diff(np.array(achatar([*anel[:i], (*p[:2], 0)]), float), axis=0), axis=1).sum()
            for i, p in enumerate(anel) if p[2] & TRACO]


def _deslocar(pontos, d):
    u = np.diff(pontos, axis=0)
    u = u / np.maximum(np.linalg.norm(u, axis=1), 1e-9)[:, None]
    n = np.column_stack([-u[:, 1], u[:, 0]])
    m = np.vstack([n[:1], n[:-1] + n[1:], n[-1:]])
    m = m / np.maximum(np.linalg.norm(m, axis=1), 1e-9)[:, None]
    corte = np.ones(len(pontos))
    corte[1:-1] = np.maximum((m[1:-1] * n[1:]).sum(1), 0.4)
    return pontos + m * (d / corte)[:, None]


def diferenca(a, b, limiar=48, folga=1):
    """Píxeis de cada imagem sem cor parecida na outra, a uma distância até à folga."""
    a, b = a.astype(np.int16), b.astype(np.int16)

    def falta(x, y):
        melhor = np.full(x.shape[:2], 999, np.int16)
        for dy in range(-folga, folga + 1):
            for dx in range(-folga, folga + 1):
                z = np.roll(y, (dy, dx), (0, 1))
                melhor = np.minimum(melhor, np.abs(x - z).max(2))
        return melhor > limiar
    return falta(a, b), falta(b, a)


def main():
    from .converter import abrir_imagem
    a = argparse.ArgumentParser(description=__doc__)
    a.add_argument("omap")
    a.add_argument("imagem", help="imagem de partida")
    a.add_argument("destino", help="PNG com o desenho do .omap")
    a.add_argument("--ppp", type=float, required=True)
    a.add_argument("--recorte", type=int, nargs=4)
    o = a.parse_args()
    original = abrir_imagem(o.imagem, o.recorte)
    desenho = Desenho(o.omap, o.ppp, original.shape[1::-1]).imagem()
    cv2.imwrite(o.destino, desenho[:, :, ::-1])
    x, y = diferenca(original, desenho)
    print(f"píxeis diferentes da imagem: {100 * (x | y).mean():.2f}%")


if __name__ == "__main__":
    main()
