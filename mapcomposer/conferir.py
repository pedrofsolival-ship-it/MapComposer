"""Conferência do mapa obtido: retira, corrige e acrescenta objetos, comparando o desenho com a imagem.

Cada alteração é desenhada e só fica se aproximar claramente o desenho da imagem: objetos a mais,
pontas compridas de mais, símbolos trocados por outros da mesma família, vértices em falta e
manchas ou traços que nenhum objeto desenha.
"""

import cv2
import numpy as np
from skimage.measure import find_contours

from . import omap
from .cores import PALETA
from .desenhar import FINO, pintar
from .formas import CURVA
from .omap import e_escada
from .refino import MAXIMO, Refinador, _na_imagem, _Objeto, _pegas, _so_cor, _tamanho, _traco_simples, achatar

LIMITE = 96  # diferença de cor a partir da qual um píxel conta como errado por inteiro
GANHO = 3.0  # píxeis errados a menos que justificam uma alteração
ERRADO = 0.2  # erro de um píxel que conta para procurar objetos em falta
FAMILIAS = [("101", "102", "103"), ("305", "306"), ("515", omap.MURO_LISO, "501.1"),
            ("408.3", "406.2", "410.1"), ("417", "418", "419")]
LISOS = {"101", "102", "103", "305", "306", "601.5", "302.6"}  # linhas sem quinas
# Símbolos que desenham cada cor: área, linhas e pontos.
AREAS = {"preto": None, "edificio": "521.3", "cobertura": "522.3", "pavimento_transito": "501.11", "pavimento": "501.5",
         "azul_agua": "301.3", "azul": "301.1", "azul_30": "302.1", "cinzento_35": "214", "area_interdita": "520",
         "verde": "410", "verde_60": "408", "verde_30": "406", "terreno_aberto": "401",
         "terreno_aberto_irregular": "403", "branco": "405", "castanho": None}
LINHAS = {"preto": ("501.1", omap.MURO_LISO, "515"), "castanho": ("101", "102"), "azul": ("305",), "verde": ("410.1",),
          "verde_60": ("408.3",), "verde_30": ("406.2",)}
PONTOS = {"preto": (omap.PONTO_REDONDO, omap.PONTO_DE_MURO, "204", "205", "524"), "castanho": ("109",)}


class Conferente(Refinador):
    """Um `Refinador` que também altera os objetos, em vez de só os deslocar."""

    def conferir(self, processos=None, avisar=None):
        """Uma passagem por todo o mapa. Devolve quantos objetos mudou, tirou e acrescentou."""
        import os
        processos = processos or os.cpu_count() or 1
        self.mapa_do_resto(processos)
        self.medir_ruido()
        contas = {"mudados": 0, "tirados": 0, "novos": 0}
        mexidos = set()
        for lote in self._em_paralelo("_conferir_lote", self._zonas(range(len(self.objetos)), 0), processos):
            for i, codigo, aneis in lote:
                o = self.objetos[i]
                contas["mudados" if codigo else "tirados"] += 1
                o.aneis = aneis if codigo else []
                if codigo:
                    o.simbolo, o.codigo = self.codigos[codigo], codigo
                    mexidos.add(i)
                self._atualizar(i)
        self.mapa_do_resto(processos)
        novos = []
        for lote in self._em_paralelo("_procurar_faltas", self._manchas(), processos):
            novos += lote
        for codigo, tipo, aneis in novos:
            self.objetos.append(_Objeto(self.codigos[codigo], tipo, aneis, codigo))
            self.preparar(self.objetos[-1])
            mexidos.add(len(self.objetos) - 1)
        contas["novos"] = len(novos)
        ficam = [i for i, o in enumerate(self.objetos) if o.aneis]
        self.objetos = [self.objetos[i] for i in ficam]
        self.caixas = np.array([o.caixa for o in self.objetos])
        self.mexidos = {k for k, i in enumerate(ficam) if i in mexidos}
        if avisar:
            avisar(contas)
        return contas

    def _atualizar(self, i):
        o = self.objetos[i]
        if o.aneis:
            self.preparar(o)
        else:
            o.formas, o.caixas, o.caixa = [], [], np.array([0.0, 0, -1, -1])
        self.caixas[i] = o.caixa

    # Erro

    def mapa_do_resto(self, processos):
        """Erro de cada píxel do mapa inteiro, de 0 a 1, e a prioridade desenhada no meio dele."""
        altura, largura = self.alvo.shape[:2]
        self.resto = np.zeros((altura, largura), np.float32)
        self.vista = np.zeros((altura, largura), np.uint8)
        for (x0, y0, x1, y1), resto, vista in self._em_paralelo("_resto_da_zona", self.zonas_do_mapa(), processos):
            self.resto[y0:y1, x0:x1], self.vista[y0:y1, x0:x1] = resto, vista

    def medir_ruido(self):
        """Erro habitual ao longo de um lado certo, que vem da imagem: uma falha tem de se destacar dele."""
        self.minimo, self.falha = GANHO, -1  # todos os lados
        lados = [f[0] for o in self.objetos if o.tipo != "ponto" for f in self._lados_com_falha(o)]
        ruido = float(np.median(lados)) if lados else 0.0
        self.minimo, self.falha = max(GANHO, 0.7 * ruido), max(GANHO, 2 * ruido)

    def _resto_da_zona(self, zona):
        x0, y0, x1, y1 = zona
        cor, tela = self.desenhar(zona)
        resto = _erro(cor, self.alvo[y0:y1, x0:x1])
        resto[~self.conta[y0:y1, x0:x1]] = 0
        return zona, resto.astype(np.float32), tela[FINO // 2::FINO, FINO // 2::FINO]

    def ganho(self, i, novos, zona=None, lado=300):
        """Quanto desce o erro se o objeto i der lugar aos novos (nenhum: é retirado); zona em píxeis.

        Devolve também quantas subdivisões mudam de cor.
        """
        altura, largura = self.alvo.shape[:2]
        antigo = [self.objetos[i]] if i is not None else []
        caixas = [o.caixa for o in antigo + novos if o.formas]
        if not caixas:
            return 0.0, 0
        if zona is None:
            c = np.array(caixas)
            zona = (*(c[:, :2].min(0) / FINO - 1), *(c[:, 2:].max(0) / FINO + 2))
        zona = _na_imagem(zona, largura, altura)
        if zona is None:
            return 0.0, 0
        total, mudam = 0.0, 0
        lados = np.vstack([c for o in antigo + novos for c in o.caixas]) / FINO
        for y in range(zona[1], zona[3], lado):
            for x in range(zona[0], zona[2], lado):
                j = (x, y, min(x + lado, zona[2]), min(y + lado, zona[3]))
                if not ((lados[:, 0] < j[2]) & (lados[:, 1] < j[3]) & (lados[:, 2] >= j[0]) & (lados[:, 3] >= j[1])).any():
                    continue
                antes = pintar([f for o in antigo for f in o.formas], j, [c for o in antigo for c in o.caixas])
                depois = pintar([f for o in novos for f in o.formas], j, [c for o in novos for c in o.caixas])
                if (antes == depois).all():
                    continue
                formas, caixas = self.vizinhos(j, () if i is None else (i,))
                volta = pintar(formas, j, caixas)
                antes, depois = cv2.min(volta, antes), cv2.min(volta, depois)
                n = int((antes != depois).sum())
                if not n:
                    continue
                mudam += n
                alvo, conta = self.alvo[j[1]:j[3], j[0]:j[2]], self.conta[j[1]:j[3], j[0]:j[2]]
                total += float((_erro(self.cor(antes), alvo) - _erro(self.cor(depois), alvo))[conta].sum())
        return total, mudam

    def _comparador(self, i, zona):
        """Função que dá o erro numa zona com um objeto no lugar do objeto i; os outros só se pintam uma vez."""
        zona = _na_imagem(zona, *self.alvo.shape[1::-1])
        if zona is None:
            return None
        formas, caixas = self.vizinhos(zona, (i,))
        volta = pintar(formas, zona, caixas)
        alvo, conta = (m[zona[1]:zona[3], zona[0]:zona[2]] for m in (self.alvo, self.conta))
        return lambda o: float(_erro(self.cor(cv2.min(volta, pintar(o.formas, zona, o.caixas))), alvo)[conta].sum())

    def _novo(self, codigo, tipo, aneis):
        o = _Objeto(self.codigos[codigo], tipo, [], codigo)
        o.aneis = aneis
        self.preparar(o)
        return o

    def _cor_proxima(self, cor, limite=60):
        """Nome da cor da paleta que, na imagem, mais se parece com a dada."""
        d = {n: np.abs(np.subtract(self.paleta.get(PALETA[n], PALETA[n]), cor)).max() for n in AREAS}
        nome = min(d, key=d.get)
        return nome if d[nome] < limite else None

    # Objetos existentes

    def _conferir_lote(self, lote):
        saida = {}
        for i in lote:
            o = self.objetos[i]
            if not o.formas:
                continue
            if self._esta_a_mais(i, o):
                o.aneis = []
                self._atualizar(i)
                saida[i] = (i, None, None)
                continue
            mudou = self._trocar_simbolo(i, o)
            if o.tipo == "linha" and not e_escada(o.codigo):
                mudou |= self._cortar_pontas(i, o)
            if o.tipo != "ponto" and not e_escada(o.codigo):
                mudou |= self._acrescentar_vertices(i, o)
            if mudou:
                saida[i] = (i, o.codigo, o.aneis)
        return list(saida.values())

    def _esta_a_mais(self, i, o):
        if o.tipo == "area" and _tamanho(o) / 16 > 1.5e5:
            return False
        ganho, mudam = self.ganho(i, [])
        return ganho > self.minimo or not mudam

    def _aceitar(self, i, novo):
        o = self.objetos[i]
        o.simbolo, o.codigo, o.aneis = novo.simbolo, novo.codigo, novo.aneis
        self._atualizar(i)
        return True

    def _trocar_simbolo(self, i, o):
        if o.tipo == "area":
            return self._trocar_cor(i, o)
        familia = next((f for f in FAMILIAS if o.codigo in f), ())
        melhor = self.minimo, None
        for codigo in familia:
            if codigo != o.codigo and codigo in self.codigos:
                novo = self._novo(codigo, o.tipo, o.aneis)
                ganho = self.ganho(i, [novo])[0]
                if ganho > melhor[0]:
                    melhor = ganho, novo
        return melhor[1] is not None and self._aceitar(i, melhor[1])

    def _trocar_cor(self, i, o):
        """Uma área cheia fica com a cor que a imagem mostra na parte dela que está à vista."""
        prioridade = _so_cor(o.simbolo)
        if prioridade is None or prioridade < 0 or o.codigo not in AREAS.values():
            return False
        zona = _na_imagem((*(o.caixa[:2] / 4), *(o.caixa[2:] / 4 + 1)), *self.alvo.shape[1::-1])
        if zona is None:
            return False
        x0, y0, x1, y1 = zona
        dentro = np.zeros((y1 - y0, x1 - x0), np.uint8)
        cv2.fillPoly(dentro, [np.round((achatar(a) - (x0, y0)) * 16).astype(np.int32) for a in o.aneis], 1, shift=4)
        dentro = (dentro > 0) & (self.vista[y0:y1, x0:x1] == prioridade) & self.conta[y0:y1, x0:x1]
        if dentro.sum() < 6 or self.resto[y0:y1, x0:x1][dentro].mean() < 0.15:
            return False
        nome = self._cor_proxima(np.median(self.alvo[y0:y1, x0:x1][dentro], axis=0))
        if nome is None or AREAS.get(nome) in (None, o.codigo):
            return False
        novo = self._novo(AREAS[nome], "area", o.aneis)
        return self.ganho(i, [novo])[0] > self.minimo and self._aceitar(i, novo)

    def _cortar_pontas(self, i, o):
        mudou = False
        for fim in (True, False):
            while True:
                anel = o.aneis[0]
                vertices = _lados(anel, False)
                if len(vertices) < 2 or np.abs(anel[0, :2] - anel[-1, :2]).max() < 1e-3:
                    break
                resto = anel[:vertices[-1] + 1].copy() if fim else anel[vertices[1]:].copy()
                resto[-1, 2] = int(resto[-1, 2]) & ~CURVA
                novo = self._novo(o.codigo, "linha", [resto])
                if self.ganho(i, [novo])[0] < self.minimo:
                    break
                mudou = self._aceitar(i, novo)
        return mudou

    # Vértices em falta

    def _acrescentar_vertices(self, i, o, tentativas=30):
        mudou, rejeitados = False, set()
        while tentativas:
            faltas = sorted(self._lados_com_falha(o), reverse=True)
            faltas = [f for f in faltas if _chave(o.aneis[f[1]], f[2]) not in rejeitados]
            if not faltas:
                break
            for _, r, v, s, t in faltas[:tentativas]:
                tentativas -= 1
                if self._dividir_lado(i, o, r, v, s, t):
                    mudou = True
                    break  # os índices mudaram
                rejeitados.add(_chave(o.aneis[r], v))
        return mudou

    def _lados_com_falha(self, o, alcance=5):
        """Lados com erro ao longo deles: (erro, anel, vértice, lado seguinte, parâmetro do sítio pior)."""
        altura, largura = self.resto.shape
        saida = []
        for r, anel in enumerate(o.aneis):
            n = len(anel)
            for v in _lados(anel, o.tipo == "area"):
                p, t = _pontos_do_lado(anel, v)
                if len(p) < 6:
                    continue
                u = np.gradient(p, axis=0)
                u /= np.maximum(np.linalg.norm(u, axis=1), 1e-9)[:, None]
                d = np.arange(-alcance, alcance + 1)
                x = np.round(p[:, 0:1] - u[:, 1:2] * d).astype(int)
                y = np.round(p[:, 1:2] + u[:, 0:1] * d).astype(int)
                certos = (x >= 0) & (y >= 0) & (x < largura) & (y < altura)
                perfil = np.where(certos, self.resto[np.clip(y, 0, altura - 1), np.clip(x, 0, largura - 1)], 0).sum(1)
                soma = np.convolve(perfil, np.ones(9), "same")
                soma[:2] = soma[-2:] = 0
                k = int(soma.argmax())
                if soma[k] > self.falha:
                    saida.append((float(soma[k]), r, v, (v + 3) % n if int(anel[v, 2]) & CURVA else (v + 1) % n, float(t[k])))
        return saida

    def _dividir_lado(self, i, o, r, v, seguinte, t):
        anel = o.aneis[r]
        p, _ = _pontos_do_lado(anel, v)
        zona = (*(p.min(0) - 12), *(p.max(0) + 13))
        if (zona[2] - zona[0]) * (zona[3] - zona[1]) > 6e5:
            return False
        antes, codigo = list(o.aneis), o.codigo
        inteira = o.tipo == "linha" and not _traco_simples(o.simbolo)  # os riscos mudam em toda a linha
        curvo = bool(int(anel[v, 2]) & CURVA)
        modos = ["curva"] if curvo else ["arco", "curva"] if codigo in LISOS else ["quina", "arco"]
        original = _Objeto(o.simbolo, o.tipo, [], codigo)
        original.aneis = antes
        self.preparar(original)
        if inteira:
            zona = (*(o.caixa[:2] / FINO - 9), *(o.caixa[2:] / FINO + 10))
        erro = self._comparador(i, zona)
        if erro is None:
            return False
        ensaios = []
        for modo in modos:
            for d in (-5.5, -3.5, -2, -1, 1, 2, 3.5, 5.5):
                novo, meio = _com_vertice(anel, v, t, d, modo)
                candidato = self._novo(codigo, o.tipo, [*antes[:r], novo, *antes[r + 1:]])
                ensaios.append((-erro(candidato), modo, meio, candidato))
        inicial = erro(original)
        melhor = self.minimo, None
        for modo in modos:
            valor, _, meio, candidato = max((e for e in ensaios if e[1] == modo), key=lambda e: e[0])
            if -valor > 1.1 * inicial:  # nem perto: o erro é de outro objeto
                continue
            self._aceitar(i, candidato)
            # Acerta-se o vértice novo com os dois do lado que dividiu.
            fim = len(candidato.aneis[r]) - len(anel) + seguinte if seguinte > v else seguinte
            pegas = [q for q in _pegas(o) if q[1] == r and q[2] in (v, meio, fim)]
            for _ in range(2):
                if not any([self._ajustar_grupo(i, o, pegas[k:k + MAXIMO], list(o.aneis), False, 0.3 * self.mm)
                            for k in range(0, len(pegas), MAXIMO)]):
                    break
            final = _Objeto(o.simbolo, o.tipo, [], codigo)
            final.aneis = list(o.aneis)
            self.preparar(final)
            self._aceitar(i, original)
            ganho = inicial - erro(final)
            if ganho > melhor[0]:
                melhor = ganho, final
        return melhor[1] is not None and self._aceitar(i, melhor[1])

    # O que falta desenhar

    def _manchas(self, minimo_mm2=0.012, lado=1000):
        """Manchas do erro que restam, em grupos: caixas (x0, y0, x1, y1)."""
        errado = cv2.morphologyEx((self.resto > ERRADO).astype(np.uint8), cv2.MORPH_OPEN, np.ones((2, 2), np.uint8))
        n, _, medidas, _ = cv2.connectedComponentsWithStats(errado, connectivity=8)
        grupos = {}
        for x, y, w, h, area in medidas[1:]:
            if area >= max(minimo_mm2 * self.mm ** 2, 5):
                grupos.setdefault((x // lado, y // lado), []).append((int(area), int(x), int(y), int(x + w), int(y + h)))
        return [sorted(g, reverse=True) for g in grupos.values()]

    def _procurar_faltas(self, manchas):
        novos = []
        for _, x0, y0, x1, y1 in manchas:
            achado = self._o_que_falta((x0, y0, x1, y1))
            if achado is not None:  # os seguintes já contam com este
                self.objetos.append(achado)
                self.caixas = np.vstack([self.caixas, achado.caixa])
                novos.append((achado.codigo, achado.tipo, achado.aneis))
        return novos

    def _o_que_falta(self, caixa, folga=6):
        x0, y0, x1, y1 = caixa
        zona = _na_imagem((x0 - folga, y0 - folga, x1 + folga, y1 + folga), *self.alvo.shape[1::-1])
        if zona is None or (zona[2] - zona[0]) * (zona[3] - zona[1]) > 4e5:
            return None
        x0, y0, x1, y1 = zona
        alvo, errado = self.alvo[y0:y1, x0:x1], self.resto[y0:y1, x0:x1] > ERRADO
        nome = self._cor_proxima(np.median(alvo[errado], axis=0), 40)
        if nome is None:
            return None
        parecido = (np.abs(alvo.astype(int) - self.paleta.get(PALETA[nome], PALETA[nome])).max(2) < 60).astype(np.uint8)
        n, etiquetas = cv2.connectedComponents(parecido, connectivity=4)
        conta = np.bincount(etiquetas[errado], minlength=n)
        conta[0] = 0
        forma = etiquetas == conta.argmax()
        falta = forma & errado
        if falta.sum() < 5:
            return None
        candidatos = []
        # Só a parte que falta, até um píxel para lá dela.
        parte = forma & (cv2.dilate(falta.astype(np.uint8), np.ones((5, 5), np.uint8)) > 0)
        ys, xs = np.nonzero(parte)
        centro = np.array([xs.mean() + x0, ys.mean() + y0])
        for codigo in PONTOS.get(nome, ()):
            if codigo in self.codigos:
                candidatos.append(self._novo(codigo, "ponto", [np.array([[*centro, 0.0]])]))
        for eixo in _eixos(xs, ys):
            linha = np.array([[*(q + (x0, y0)), 0.0] for q in eixo])
            for codigo in LINHAS.get(nome, ()):
                if codigo in self.codigos:
                    candidatos.append(self._novo(codigo, "linha", [linha]))
        if AREAS.get(nome):
            contorno = max(find_contours(np.pad(parte, 2).astype(float), 0.5), key=len)
            pontos = cv2.approxPolyDP(contorno[:-1, ::-1].astype(np.float32), 0.7, True)[:, 0]
            if len(pontos) >= 3:
                anel = np.array([[a + x0 - 2, b + y0 - 2, 0.0] for a, b in pontos])
                candidatos.append(self._novo(AREAS[nome], "area", [anel]))
        melhor = 1.5 * self.minimo, None
        for c in candidatos:
            if self.ganho(None, [c])[0] > 0:
                ganho = self._acertar(c)
                # Entre um ponto e uma linha quase tão certa, a linha: os pontos têm significado próprio.
                if ganho > melhor[0] * (1.0 if melhor[1] is None or melhor[1].tipo == c.tipo else 0.9):
                    melhor = ganho, c
        return melhor[1]

    def _acertar(self, candidato):
        """Ajusta à imagem um objeto que ainda não está no mapa; devolve o ganho que traz."""
        self.objetos.append(candidato)
        self.caixas = np.vstack([self.caixas, candidato.caixa])
        self.ajustar(len(self.objetos) - 1, 0.3)
        self.objetos.pop()
        self.caixas = self.caixas[:-1]
        return self.ganho(None, [candidato])[0]


def _erro(cor, alvo):
    """Erro de cada píxel: 0 se a cor for a mesma, 1 se for claramente outra."""
    return (np.minimum(np.abs(cor - alvo).max(2), LIMITE) / LIMITE) ** 2


def _chave(anel, v):
    return tuple(np.round(anel[[v, (v + (3 if int(anel[v, 2]) & CURVA else 1)) % len(anel)], :2].ravel(), 1))


def _lados(anel, fechado):
    """Índice do vértice onde começa cada lado."""
    saida, i, n = [], 0, len(anel)
    while i < n - (0 if fechado else 1):
        saida.append(i)
        i += 3 if int(anel[i, 2]) & CURVA else 1
    return saida


def _pontos_do_lado(anel, v):
    """Pontos ao longo do lado, a cerca de um píxel, e o parâmetro de cada um."""
    n = len(anel)
    if int(anel[v, 2]) & CURVA:
        p = anel[np.arange(v, v + 4) % n, :2]
        m = max(int(np.linalg.norm(np.diff(p, axis=0), axis=1).sum()), 2)
        t = np.linspace(0, 1, m + 1)[:, None]
        return (1 - t) ** 3 * p[0] + 3 * t * (1 - t) ** 2 * p[1] + 3 * t * t * (1 - t) * p[2] + t ** 3 * p[3], t[:, 0]
    a, b = anel[v, :2], anel[(v + 1) % n, :2]
    t = np.linspace(0, 1, max(int(np.linalg.norm(b - a)), 2) + 1)[:, None]
    return a + t * (b - a), t[:, 0]


def _com_vertice(anel, v, t, d, modo):
    """O anel com o lado que começa em v dividido em t, e o vértice novo afastado d do lado.

    quina: dois lados retos; arco: uma só curva; curva: duas curvas com um vértice liso.
    Devolve o anel e o índice do vértice novo.
    """
    n = len(anel)
    marca = int(anel[v, 2])
    curvo = marca & CURVA
    p0, p3 = anel[v, :2], anel[(v + (3 if curvo else 1)) % n, :2]
    p1, p2 = (anel[v + 1, :2], anel[v + 2, :2]) if curvo else (p0 + (p3 - p0) / 3, p3 - (p3 - p0) / 3)
    corda = p3 - p0
    normal = np.array([-corda[1], corda[0]]) / max(np.linalg.norm(corda), 1e-9)
    inicio = [*p0, float(marca | CURVA)]
    if modo == "quina":
        meio = [[*p0, float(marca)], [*(p0 + t * corda + d * normal), 0.0]]
        novo = v + 1
    elif modo == "arco":
        w = d * 4 / 3 * normal
        meio, novo = [inicio, [*(p1 + w), 0.0], [*(p2 + w), 0.0]], v
    else:
        a, b, c = p0 + t * (p1 - p0), p1 + t * (p2 - p1), p2 + t * (p3 - p2)
        e, f = a + t * (b - a), b + t * (c - b)
        w = d * normal
        meio = [inicio, [*(a + w / 2), 0.0], [*(e + w), 0.0], [*(e + t * (f - e) + w), 1.0],
                [*(f + w), 0.0], [*(c + w / 2), 0.0]]
        novo = v + 3
    return np.vstack([anel[:v], np.array(meio), anel[v + (3 if curvo else 1):]]), novo


def _eixos(xs, ys):
    """Extremos dos eixos de uma mancha: o mais comprido e, se ela não for estreita, também o outro."""
    p = np.column_stack([xs, ys]).astype(float)
    if len(p) < 6:
        return []
    centro = p.mean(0)
    valores, vetores = np.linalg.eigh(np.cov((p - centro).T) + 1e-6 * np.eye(2))
    saida = []
    for k in (1, 0) if valores[1] < 4 * valores[0] else (1,):
        s = (p - centro) @ vetores[:, k]
        saida.append([centro + vetores[:, k] * v for v in (s.min() - 0.5, s.max() + 0.5)])
    return saida
