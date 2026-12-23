"""Desenha um ficheiro .omap como imagem, para o comparar com o mapa de partida.

Lê as definições dos símbolos no próprio ficheiro: larguras, traços, cores e a ordem em
que as cores se sobrepõem. Não desenha textos.
"""

import argparse
import xml.etree.ElementTree as ET

import cv2
import numpy as np

from .ajuste import _traco_em_bico
from .cores import PALETA
from .formas import achatar
from .omap import NS, ler_coordenadas
from .significado import TRACO, posicoes

FINO = 4  # subdivisões de cada píxel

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
    def __init__(self, ficheiro, ppp, tamanho, padroes=True):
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
        self.camadas = {}  # prioridade da cor -> máscara

    def camada(self, cor):
        if cor not in self.camadas:
            self.camadas[cor] = np.zeros((self.altura * FINO, self.largura * FINO), np.uint8)
        return self.camadas[cor]

    def poligono(self, cor, aneis):
        if cor < 0 or not aneis:
            return
        tela = self.camada(cor)
        todos = [np.round((np.asarray(a, float) * self.k + (FINO - 1) / 2) * 16).astype(np.int32) for a in aneis]
        if len(todos) == 1:
            cv2.fillPoly(tela, todos, 255, shift=4)
            return
        # Os buracos não podem apagar o que outros objetos já desenharam na camada.
        tudo = np.vstack(todos) // 16
        x0, y0 = np.maximum(tudo.min(0) - 2, 0)
        x1, y1 = np.minimum(tudo.max(0) + 3, (tela.shape[1], tela.shape[0]))
        if x1 <= x0 or y1 <= y0:
            return
        local = np.zeros((y1 - y0, x1 - x0), np.uint8)
        cv2.fillPoly(local, [a - np.array([x0, y0]) * 16 for a in todos], 255, shift=4)
        tela[y0:y1, x0:x1] |= local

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
        pontos = pontos[np.concatenate([[True], np.linalg.norm(np.diff(pontos, axis=0), axis=1) > 0.5])]
        if len(pontos) < 2:
            return
        if fechado and np.linalg.norm(pontos[0] - pontos[-1]) < 1:
            pontos = pontos[:-1]
        lista = list(pontos)
        n = len(lista)
        for i in range(n if fechado else n - 1):
            a, b = lista[i], lista[(i + 1) % n]
            self.poligono(cor, _traco_em_bico(a, b, 2 * b - a, largura)[:1])
        for i in range(n) if fechado else range(1, n - 1):
            a, p, b = lista[i - 1], lista[i], lista[(i + 1) % n]
            if uniao == 2:
                self.circulo(cor, p, largura / 2)
            else:
                for q in _traco_em_bico(a, p, b, largura)[2:]:
                    self.poligono(cor, [q])
        if ponta == 1 and not fechado:
            for p in (lista[0], lista[-1]):
                self.circulo(cor, p, largura / 2)

    def circulo(self, cor, centro, raio):
        t = np.linspace(0, 2 * np.pi, 48, endpoint=False)
        self.poligono(cor, [np.column_stack([centro[0] + raio * np.cos(t), centro[1] + raio * np.sin(t)])])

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
        todos = [np.round((np.asarray(a, float) * self.k + (FINO - 1) / 2) * 16).astype(np.int32) for a in partes]
        tudo = np.vstack(todos) // 16
        tela = self.camada(cor)
        x0, y0 = np.maximum(tudo.min(0) - 2, 0)
        x1, y1 = np.minimum(tudo.max(0) + 3, tela.shape[::-1])
        if x1 <= x0 or y1 <= y0:
            return
        area = np.zeros((y1 - y0, x1 - x0), np.uint8)
        cv2.fillPoly(area, [a - np.array([x0, y0]) * 16 for a in todos], 255, shift=4)
        angulo = -float(padrao.get("angle", 0))
        yy, xx = np.mgrid[y0:y1, x0:x1].astype(np.float32) / self.k
        u = xx * np.cos(angulo) + yy * np.sin(angulo)
        v = -xx * np.sin(angulo) + yy * np.cos(angulo) - _num(padrao, "line_offset")
        dv = np.abs(np.mod(v + passo / 2, passo) - passo / 2)
        if s is None:
            tinta = dv <= _num(padrao, "line_width") / 2
        else:
            du = np.mod(u - _num(padrao, "offset_along_line") + entre / 2, entre) - entre / 2
            tinta = np.hypot(du, dv) <= _num(s, "inner_radius")
        tela[y0:y1, x0:x1] |= np.where(tinta, area, 0).astype(np.uint8)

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

    def imagem(self, fundo=(255, 255, 255)):
        for grupo in self.raiz.iter(_n("objects")):
            for o in grupo.findall(_n("object")):
                simbolo = self.simbolos.get(o.get("symbol"))
                if simbolo is None:
                    continue
                aneis = ler_coordenadas(o.find(_n("coords")).text, 1 | TRACO)
                partes = [np.array(achatar(p), float) for p in aneis]
                self.objeto(simbolo, partes, -float(o.get("rotation", 0)), _divisoes(aneis[0]))
        tela = np.empty((self.altura * FINO, self.largura * FINO, 3), np.uint8)
        tela[:] = fundo
        for cor in sorted(self.camadas, reverse=True):
            tela[self.camadas[cor] > 0] = self.cores[cor]
        return cv2.resize(tela, (self.largura, self.altura), interpolation=cv2.INTER_AREA)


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
