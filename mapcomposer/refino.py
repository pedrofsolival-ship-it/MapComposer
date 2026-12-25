"""Acerto final: desenha o mapa obtido e desloca os vértices até o desenho coincidir com a imagem.

Cada objeto é ajustado com os vizinhos desenhados em volta. As incógnitas são as posições dos
vértices, a direção e o tamanho das pegas das curvas; o ajuste é de mínimos quadrados sobre as
cores dos píxeis, com as derivadas medidas no próprio desenho. Não se criam nem se apagam
vértices: as retas continuam retas e as quinas continuam vivas.
"""

import multiprocessing
import os

import cv2
import numpy as np

from .desenhar import FINO, ORLA, Desenho, _divisoes, caixas_das_formas, diferenca, encolher, pintar
from .formas import CURVA
from .omap import e_escada
from .significado import TRACO

_EM_CURSO = None
PASSO = 0.5  # píxeis, para medir as derivadas
MAXIMO = 14  # incógnitas ajustadas de cada vez
_T = np.arange(1, 8) / 8
_BEZIER = np.column_stack([(1 - _T) ** 3, 3 * _T * (1 - _T) ** 2, 3 * _T * _T * (1 - _T), _T ** 3])


def achatar(anel):
    """O mesmo que `formas.achatar`, para uma matriz (n, 3), sem ciclos em Python."""
    marca = anel[:, 2].astype(int)
    if not (marca & CURVA).any():
        return anel[:, :2]
    n, saida, i = len(anel), [], 0
    while i < n:
        if marca[i] & CURVA:
            saida += [anel[i:i + 1, :2], _BEZIER @ anel[np.arange(i, i + 4) % n, :2]]
            i += 3
        else:
            saida.append(anel[i:i + 1, :2])
            i += 1
    return np.vstack(saida)


class _Objeto:
    """Um objeto com as suas formas prontas a desenhar."""

    def __init__(self, simbolo, tipo, aneis, codigo):
        self.simbolo, self.tipo, self.codigo = simbolo, tipo, codigo
        self.aneis = [np.array([(*p[:2], p[2] if len(p) > 2 else 0) for p in a], float) for a in aneis]
        self.formas, self.caixas, self.caixa = [], [], None


class Refinador:
    def __init__(self, modelo, objetos, alvo, ppp, conta=None):
        """modelo: .omap com os símbolos usados. alvo: imagem, sem tramas. conta: píxeis que contam."""
        self.base = Desenho(modelo, ppp, padroes=False)
        self.alvo = alvo
        self.conta = np.ones(alvo.shape[:2], bool) if conta is None else conta
        self.mm = ppp / 25.4
        self.um = 25400 / ppp
        self.cores = np.full((256, 3), 255, np.uint8)
        for prioridade, cor in self.base.cores.items():
            self.cores[prioridade] = cor
        self.cores_f = self.cores.astype(np.float32)
        self.paleta = {}  # cor da paleta: cor medida na imagem
        self.recuados = {}  # anéis já sem a orla, para não os refazer quando só muda um deles
        self.codigos = {s.get("code"): s for s in self.base.simbolos.values() if s.get("code")}
        self.objetos = [_Objeto(self.codigos[c], t, a, c) for c, t, a in objetos]
        for o in self.objetos:
            self.preparar(o)
        self.caixas = np.array([o.caixa for o in self.objetos])

    # Desenho

    def listar(self, simbolo, tipo, aneis):
        """Formas de um objeto: [(cor, quadriláteros ou anéis)], em subdivisões de píxel."""
        lista = self.base
        lista.formas = []
        if tipo == "ponto":
            x, y, angulo = aneis[0][0]
            lista.objeto(simbolo, [np.array([[x, y]]) * self.um], angulo)
            return lista.formas
        if tipo == "area" and len(aneis) > 3 and _so_cor(simbolo) is not None:
            return self._listar_area(_so_cor(simbolo), aneis)
        partes = [achatar(a) * self.um for a in aneis]
        divisoes = ()
        if tipo == "area":
            partes = [np.vstack([p, p[:1]]) for p in partes]
        elif (aneis[0][:, 2].astype(int) & TRACO).any():
            divisoes = _divisoes([(x * self.um, y * self.um, int(m)) for x, y, m in aneis[0]])
        lista.objeto(simbolo, partes, 0.0, divisoes)
        return lista.formas

    def _listar_area(self, cor, aneis):
        saida = []
        for i, a in enumerate(aneis):
            guardado = self.recuados.get(id(a))
            if guardado is None or guardado[0] is not a:
                if len(self.recuados) > 20000:
                    self.recuados.clear()
                guardado = a, encolher(achatar(a) * FINO + (FINO - 1) / 2, -ORLA if i else ORLA)
                self.recuados[id(a)] = guardado
            saida.append(guardado[1])
        return [(cor, saida)] if cor >= 0 else []

    def preparar(self, o):
        o.formas = self.listar(o.simbolo, o.tipo, o.aneis)
        o.caixas = [caixas_das_formas(f) for _, f in o.formas]
        if o.caixas:
            todas = np.vstack(o.caixas)
            o.caixa = np.concatenate([todas[:, :2].min(0), todas[:, 2:].max(0)])
        else:
            o.caixa = np.array([0.0, 0, -1, -1])

    def vizinhos(self, janela, fora=()):
        x0, y0, x1, y1 = (v * FINO for v in janela)
        c = self.caixas
        perto = np.nonzero((c[:, 0] < x1) & (c[:, 1] < y1) & (c[:, 2] >= x0) & (c[:, 3] >= y0))[0]
        formas, caixas = [], []
        for i in perto:
            if i not in fora:
                formas += self.objetos[i].formas
                caixas += self.objetos[i].caixas
        return formas, caixas

    def cor(self, tela):
        """Passa das prioridades às cores, com os meios-tons das orlas."""
        h, w = tela.shape
        return cv2.resize(self.cores[tela], (w // FINO, h // FINO), interpolation=cv2.INTER_AREA).astype(np.float32)

    def desenhar(self, zona):
        """O mapa desenhado numa zona, com as cores da imagem; e as prioridades das cores."""
        formas, caixas = self.vizinhos(zona)
        tela = pintar(formas, zona, caixas)
        return self.cor(tela), tela

    def zonas_do_mapa(self, lado=1000):
        altura, largura = self.alvo.shape[:2]
        return [(x, y, min(x + lado, largura), min(y + lado, altura))
                for y in range(0, altura, lado) for x in range(0, largura, lado)]

    # Cores e medida

    def aprender_cores(self, processos=None):
        """Dá a cada cor do mapa a cor que ela tem na imagem, medida onde o desenho a põe lisa."""
        lisas, quase = {}, {}
        for zona in self._em_paralelo("_amostras_de_cor", self.zonas_do_mapa(), processos or os.cpu_count() or 1):
            for prioridade, (a, b) in zona.items():
                lisas.setdefault(prioridade, []).append(a)
                quase.setdefault(prioridade, []).append(b)
        medidas, grupos = {}, {}
        for prioridade in lisas:
            a, b = np.vstack(lisas[prioridade]), np.vstack(quase[prioridade])
            amostra = a if len(a) >= 30 else b
            grupos.setdefault(tuple(self.base.cores.get(prioridade, (255, 255, 255))), []).append(amostra)
            if len(a) >= 200:
                medidas[prioridade] = np.median(a, axis=0)
        for prioridade in self.base.cores:
            if prioridade not in medidas and tuple(self.base.cores[prioridade]) in grupos:
                amostra = np.vstack(grupos[tuple(self.base.cores[prioridade])])
                if len(amostra) >= 12:
                    medidas[prioridade] = np.median(amostra, axis=0)
        for prioridade, cor in medidas.items():
            self.cores[prioridade] = np.round(cor)
            self.paleta[tuple(self.base.cores.get(prioridade, (255, 255, 255)))] = tuple(np.round(cor))
        self.cores_f = self.cores.astype(np.float32)

    def _amostras_de_cor(self, zona, maximo=3000):
        cor, tela = self.desenhar(zona)
        alvo = self.alvo[zona[1]:zona[3], zona[0]:zona[2]]
        conta = self.conta[zona[1]:zona[3], zona[0]:zona[2]]
        saida = {}
        for prioridade in np.unique(tela):
            parte = cv2.resize((tela == prioridade).astype(np.float32), alvo.shape[1::-1], interpolation=cv2.INTER_AREA)
            quase = parte > 0.95
            lisa = cv2.erode(quase.astype(np.uint8), np.ones((3, 3), np.uint8)) > 0
            saida[int(prioridade)] = [alvo[m & conta][::max(1, int(m.sum()) // maximo)] for m in (lisa, quase)]
        return saida

    def medir(self, processos=None):
        """Percentagem dos píxeis do mapa em que o desenho e a imagem diferem, com um píxel de folga.

        Os píxeis com tramas não contam. Devolve (total, só na imagem, só no desenho, sem folga).
        """
        soma = np.zeros(5)
        for parte in self._em_paralelo("_medir_zona", self.zonas_do_mapa(), processos or os.cpu_count() or 1):
            soma += parte
        return tuple(100 * soma[:4] / max(soma[4], 1))

    def _medir_zona(self, zona, margem=2):
        altura, largura = self.alvo.shape[:2]
        x0, y0, x1, y1 = zona
        maior = (max(x0 - margem, 0), max(y0 - margem, 0), min(x1 + margem, largura), min(y1 + margem, altura))
        obtido = np.round(self.desenhar(maior)[0]).astype(np.uint8)
        alvo = self.alvo[maior[1]:maior[3], maior[0]:maior[2]]
        falta, sobra = diferenca(alvo, obtido)
        seca = np.abs(alvo.astype(int) - obtido).max(2) > 48
        dentro = np.zeros(falta.shape, bool)
        dentro[y0 - maior[1]:y1 - maior[1], x0 - maior[0]:x1 - maior[0]] = True
        dentro &= self.conta[maior[1]:maior[3], maior[0]:maior[2]]
        papel = (alvo.min(2) > 250) & (obtido.min(2) > 250)
        return np.array([(m & dentro).sum() for m in (falta | sobra, falta, sobra, seca, ~papel)], float)

    # Ajuste

    def ajustar(self, i, alcance_mm=0.2):
        """Ajusta um objeto; devolve se mudou."""
        o = self.objetos[i]
        if not o.formas:
            return False
        pegas = _pegas(o)
        if not pegas:
            return False
        inicio = list(o.aneis)
        mudou = False
        simples = o.tipo == "linha" and _traco_simples(o.simbolo)
        for k in range(0, len(pegas), MAXIMO):
            mudou |= self._ajustar_grupo(i, o, pegas[k:k + MAXIMO], inicio, simples, alcance_mm * self.mm)
        return mudou

    def _ajustar_grupo(self, i, o, grupo, inicio, simples, alcance):
        altura, largura = self.alvo.shape[:2]
        zonas = [_zona(o, p, self._folga(o)) for p in grupo]
        z = np.array(zonas)
        janela = _na_imagem((*z[:, :2].min(0), *z[:, 2:].max(0)), largura, altura)
        if janela is None:
            return False
        if (janela[2] - janela[0]) * (janela[3] - janela[1]) > 4e5 and len(grupo) > 2:  # lados compridos: menos de cada vez
            meio = len(grupo) // 2
            return any([self._ajustar_grupo(i, o, g, inicio, simples, alcance) for g in (grupo[:meio], grupo[meio:])])
        outros, caixas = self.vizinhos(janela, (i,))
        corte = None
        if simples and len(o.aneis[0]) > 24:  # numa linha comprida só se redesenha a parte que muda
            corte = _corte(o, grupo)
            for r in (o.aneis[0][:corte[0] + 1], o.aneis[0][corte[1]:]):
                if len(r) > 1:
                    formas = self.listar(o.simbolo, "linha", [r])
                    outros, caixas = outros + formas, caixas + [caixas_das_formas(f) for _, f in formas]
        em_volta = pintar(outros, janela, caixas)
        zonas = [_na_imagem(z, largura, altura) for z in zonas]

        def desenhar(aneis, zona):
            if corte:
                aneis = [aneis[0][corte[0]:corte[1] + 1]]
            tela = pintar(self.listar(o.simbolo, o.tipo, aneis), zona)
            return cv2.min(tela, _dentro(em_volta, zona, janela))
        atual = desenhar(o.aneis, janela)
        x0, y0, x1, y1 = janela
        resto = self.cor(atual) - self.alvo[y0:y1, x0:x1]
        resto[~self.conta[y0:y1, x0:x1]] = 0
        if (resto ** 2).sum() < 200:
            return False
        colunas = x1 - x0
        resto = resto.reshape(-1, 3)
        conta = self.conta[y0:y1, x0:x1].ravel()

        def mudanca(antes, depois, zona):
            """Píxeis cuja cor muda entre dois desenhos, e quanto: (índices na janela, diferença)."""
            onde = cv2.findNonZero(cv2.compare(antes, depois, cv2.CMP_NE))
            if onde is None:
                return np.empty(0, int), np.empty((0, 3), np.float32)
            x, y = onde.reshape(-1, 2).T
            cor = self.cores_f[depois[y, x]] - self.cores_f[antes[y, x]]
            indice = (y // FINO + zona[1] - y0) * colunas + x // FINO + zona[0] - x0
            unicos, inverso = np.unique(indice, return_inverse=True)
            soma = np.column_stack([np.bincount(inverso, cor[:, c], len(unicos)) for c in range(3)]) / FINO ** 2
            certos = conta[unicos]
            return unicos[certos], soma[certos]

        n, mudou = len(grupo), False
        for _ in range(3):
            derivadas = []
            for p, z in zip(grupo, zonas):
                if z is None:
                    derivadas.append((np.empty(0, int), np.empty((0, 3))))
                    continue
                menos, mais = (desenhar(_mover(o.aneis, [p], [d * PASSO]), z) for d in (-1, 1))
                pixeis, dif = mudanca(menos, mais, z)
                derivadas.append((pixeis, dif / (2 * PASSO)))
            linhas = np.unique(np.concatenate([d[0] for d in derivadas]))
            if not len(linhas):
                break
            jacobiano = np.zeros((n, len(linhas), 3))
            for j, (pixeis, dif) in enumerate(derivadas):
                jacobiano[j, np.searchsorted(linhas, pixeis)] = dif
            jacobiano = jacobiano.reshape(n, -1)
            a, b = jacobiano @ jacobiano.T, -jacobiano @ resto[linhas].ravel()
            # O que a imagem não mostra (lados tapados, deslizar ao longo de uma reta) fica quieto.
            delta = np.clip(np.linalg.solve(a + np.diag(0.02 * np.diag(a) + 3e4), b), -1.5, 1.5)
            ganho = 0
            for fracao in (1.0, 0.5, 0.2):
                novos = _mover(o.aneis, grupo, delta * fracao)
                if max(np.abs(x[:, :2] - y[:, :2]).max() for x, y in zip(novos, inicio) if x is not y) > alcance:
                    continue
                tela = desenhar(novos, janela)
                pixeis, dif = mudanca(atual, tela, janela)
                antes, depois = resto[pixeis], resto[pixeis] + dif
                ganho = float((np.minimum(np.abs(antes), 160) ** 2).sum() - (np.minimum(np.abs(depois), 160) ** 2).sum())
                if ganho > 50:
                    break
            if ganho <= 50:
                break
            o.aneis, atual, mudou = novos, tela, True
            resto[pixeis] = depois
            if ganho < 0.02 * float((resto[linhas] ** 2).sum()):
                break
        if mudou:
            self.preparar(o)
            self.caixas[i] = o.caixa
        return mudou

    def _folga(self, o):
        return 2 + (0.7 * self.mm if o.tipo == "linha" else 0.15 * self.mm)

    def refinar(self, voltas=2, avisar=None, processos=None, quais=None):
        """Ajusta os objetos (todos, ou só os indicados), com os vizinhos onde estavam no início de cada volta."""
        processos = processos or os.cpu_count() or 1
        mexer = set(range(len(self.objetos))) if quais is None else set(quais)
        for volta in range(voltas):
            mudados, repetir = set(), set()
            for lote in self._em_paralelo("_ajustar_lote", self._zonas(mexer, volta), processos):
                for i, aneis in lote:
                    if max(np.abs(a[:, :2] - b[:, :2]).max() for a, b in zip(aneis, self.objetos[i].aneis)) > 0.12:
                        repetir.add(i)
                    self.objetos[i].aneis = aneis
                    self.preparar(self.objetos[i])
                    self.caixas[i] = self.objetos[i].caixa
                    mudados.add(i)
            if avisar:
                avisar(volta, len(mudados))
            mexer = repetir  # os que quase não se mexeram já estão no lugar
        return self.resultado()

    def _zonas(self, quais, volta, lado=900):
        """Grupos de objetos vizinhos; as fronteiras mudam de volta para volta."""
        grupos = {}
        for i in quais:
            o = self.objetos[i]
            centro = (o.caixa[:2] + o.caixa[2:]) / 2 / FINO + volta * lado // 2
            grupos.setdefault(tuple((centro // lado).astype(int)), []).append(i)
        lotes = [sorted(g, key=lambda i: (self.objetos[i].tipo != "area", -_tamanho(self.objetos[i]), i))
                 for g in grupos.values()]
        return sorted(lotes, key=lambda g: -sum(len(a) for i in g for a in self.objetos[i].aneis))

    def _ajustar_lote(self, lote):
        return [(i, self.objetos[i].aneis) for i in lote if self.ajustar(i)]

    def _em_paralelo(self, metodo, lotes, processos):
        if processos < 2 or len(lotes) < 2 or "fork" not in multiprocessing.get_all_start_methods():
            yield from map(getattr(self, metodo), lotes)
            return
        global _EM_CURSO
        _EM_CURSO = self  # os processos filhos herdam-no, sem cópias
        with multiprocessing.get_context("fork").Pool(processos) as grupo:
            yield from grupo.imap_unordered(_chamar, [(metodo, l) for l in lotes])
        _EM_CURSO = None

    def resultado(self):
        saida = []
        for o in self.objetos:
            if o.tipo == "ponto":
                saida.append((o.codigo, o.tipo, [[tuple(map(float, o.aneis[0][0]))]]))
            else:
                saida.append((o.codigo, o.tipo, [[(float(x), float(y), int(m)) for x, y, m in a] for a in o.aneis]))
        return saida


def _chamar(pedido):
    cv2.setNumThreads(1)
    metodo, lote = pedido
    return getattr(_EM_CURSO, metodo)(lote)


def _so_cor(simbolo):
    """Prioridade da cor, se o símbolo for uma área cheia e mais nada."""
    area = next((e for e in simbolo if e.tag.endswith("area_symbol")), None)
    return int(area.get("inner_color", -1)) if area is not None and simbolo.get("type") == "4" else None


def _dentro(tela, zona, janela):
    a, b = zona[1] - janela[1], zona[0] - janela[0]
    return tela[a * FINO:(zona[3] - janela[1]) * FINO, b * FINO:(zona[2] - janela[0]) * FINO]


def _tamanho(o):
    return float(np.prod(np.maximum(o.caixa[2:] - o.caixa[:2], 0)))


def _traco_simples(simbolo):
    """Linha contínua sem bordos nem símbolos ao longo dela: pode desenhar-se por partes."""
    linha = next((e for e in simbolo if e.tag.endswith("line_symbol")), None)
    if linha is None or linha.get("dashed") == "true":
        return False
    return not any(e.tag.endswith(("mid_symbol", "border", "borders", "start_symbol")) and len(e) for e in linha)


def _vertices(anel):
    """Índices dos vértices, sem os pontos de controlo das curvas."""
    saida, i = [], 0
    while i < len(anel):
        saida.append(i)
        i += 3 if int(anel[i, 2]) & CURVA else 1
    return saida


def _pegas(o):
    """Incógnitas do objeto: (tipo, anel, índice do vértice, índices que se movem com ele, eixo)."""
    if o.tipo == "ponto":
        return [("xy", 0, 0, (0,), e) for e in (0, 1)]
    if e_escada(o.codigo) and len(o.aneis[0]) > 2:
        return []
    saida = []
    for r, anel in enumerate(o.aneis):
        n = len(anel)
        vertices = _vertices(anel)
        repetido = o.tipo == "linha" and n > 3 and np.abs(anel[0, :2] - anel[-1, :2]).max() < 1e-3
        fechado = o.tipo == "area" or repetido
        for pos, v in enumerate(vertices):
            if repetido and pos == len(vertices) - 1:
                continue
            juntos = [v] + ([n - 1] if repetido and v == 0 else [])
            sai = v + 1 if int(anel[v, 2]) & CURVA else None
            antes = vertices[pos - 1] if pos else (vertices[-2] if repetido else vertices[-1]) if fechado else None
            entra = antes + 2 if antes is not None and int(anel[antes, 2]) & CURVA else None
            pegas = [p % n for p in (sai, entra) if p is not None]
            for e in (0, 1):
                saida.append(("xy", r, v, tuple(juntos + pegas), e))
            if len(pegas) == 2 and _liso(anel, v, pegas):
                saida.append(("roda", r, v, tuple(pegas), 0))
                for p in pegas:
                    saida.append(("estica", r, v, (p,), 0))
            else:
                saida += [("xy", r, v, (p,), e) for p in pegas for e in (0, 1)]
    return saida


def _liso(anel, v, pegas):
    """A curva passa pelo vértice sem quina."""
    a, b = (anel[p, :2] - anel[v, :2] for p in pegas)
    na, nb = np.linalg.norm(a), np.linalg.norm(b)
    return min(na, nb) > 0.5 and a @ b < -0.985 * na * nb


def _mover(aneis, pegas, deltas):
    mexidos = {p[1] for p in pegas}
    novos = [a.copy() if r in mexidos else a for r, a in enumerate(aneis)]
    for (tipo, r, v, indices, eixo), d in zip(pegas, deltas):
        a = novos[r]
        if tipo == "xy":
            for j in indices:
                a[j, eixo] += d
            continue
        for j in indices:
            u = a[j, :2] - a[v, :2]
            n = max(np.linalg.norm(u), 0.5)
            if tipo == "estica":
                a[j, :2] = a[v, :2] + u * max((n + d) / n, 0.2)
            else:  # d: deslocamento da pega mais comprida
                maior = max(np.linalg.norm(a[k, :2] - a[v, :2]) for k in indices)
                t = d / max(maior, 1.0)
                c, s = np.cos(t), np.sin(t)
                a[j, :2] = a[v, :2] + (c * u[0] - s * u[1], s * u[0] + c * u[1])
    return novos


def _zona(o, pega, folga):
    """Caixa, em píxeis, do que muda quando a pega se move."""
    _, r, v, _, _ = pega
    if o.tipo == "ponto":
        a, b = o.caixa[:2] / FINO, o.caixa[2:] / FINO
        return (*(a - 2), *(b + 3))
    anel = o.aneis[r]
    n = len(anel)
    if o.tipo == "linha" and not _traco_simples(o.simbolo):  # os traços e os símbolos mudam em toda a linha
        p = anel[:, :2]
    else:
        vertices = _vertices(anel)
        pos = vertices.index(v)
        fechado = o.tipo == "area" or np.abs(anel[0, :2] - anel[-1, :2]).max() < 1e-3
        m = len(vertices)
        lista = [vertices[(pos + d) % m] for d in (-2, -1, 0, 1, 2)] if fechado else [
            vertices[pos + d] for d in (-1, 0, 1) if 0 <= pos + d < m]
        if fechado and o.tipo == "area":
            lista = lista[1:4]
        indices = [q for w in lista for q in range(w, min(w + (3 if int(anel[w, 2]) & CURVA else 1), n))]
        p = anel[indices, :2]
    return (*(p.min(0) - folga), *(p.max(0) + folga + 1))


def _na_imagem(zona, largura, altura):
    x0, y0 = max(int(np.floor(zona[0])), 0), max(int(np.floor(zona[1])), 0)
    x1, y1 = min(int(np.ceil(zona[2])), largura), min(int(np.ceil(zona[3])), altura)
    return (x0, y0, x1, y1) if x1 - x0 > 1 and y1 - y0 > 1 else None


def _corte(o, grupo):
    """Primeiro e último índice da parte da linha que as pegas do grupo alteram, com folga."""
    vertices = _vertices(o.aneis[0])
    posicoes = [vertices.index(p[2]) for p in grupo]
    n = len(vertices)
    if any(len(o.aneis[0]) - 1 in p[3] and p[2] == 0 for p in grupo):  # a volta fecha aqui
        return 0, len(o.aneis[0]) - 1
    return vertices[max(min(posicoes) - 2, 0)], vertices[min(max(posicoes) + 2, n - 1)]
