"""Procura de símbolos pontuais parcialmente tapados por linhas ou encostados a outros traços.

Cada símbolo é um conjunto de setores que têm de estar pintados. Os píxeis tapados por outra
cor não contam nem a favor nem contra: a decisão faz-se com o que está à vista.
"""

import cv2
import numpy as np

from .cores import PALETA

FINO = 4


def tinta_da_cor(rgb, nome, perto=25, longe=95):
    """1 na cor indicada, 0 a partir da distância `longe`."""
    d = np.abs(rgb.astype(np.int16) - np.array(PALETA[nome])).max(axis=2)
    return np.clip((longe - d) / (longe - perto), 0, 1).astype(np.float32)


def _tapado(rgb, *nomes):
    """Píxeis de outra tinta, com a orla de transição."""
    tela = np.zeros(rgb.shape[:2], bool)
    for nome in nomes:
        tela |= tinta_da_cor(rgb, nome, 25, 75) > 0.3 if nome != "preto" else rgb.max(axis=2) < 120
    return cv2.dilate(tela.astype(np.uint8), np.ones((3, 3), np.uint8)) > 0


def _janela(raio_mm, mm):
    meio = int(np.ceil(raio_mm * mm)) + 1
    eixo = (np.arange((2 * meio + 1) * FINO) + 0.5) / FINO - 0.5 - meio
    x, y = np.meshgrid(eixo / mm, eixo / mm)
    return meio, x, y


def _reduzir(m):
    n = m.shape[0] // FINO
    return m.reshape(n, FINO, n, FINO).mean((1, 3)).astype(np.float32)


class _Sitios:
    """Posições possíveis do centro de um símbolo, que cada condição vai reduzindo."""

    def __init__(self, candidatos, livre, meio):
        borda = np.zeros(candidatos.shape, bool)
        borda[meio:-meio, meio:-meio] = True  # o símbolo tem de caber na imagem
        self.y, self.x = np.nonzero(candidatos & borda)
        self.forma, self.meio = candidatos.shape, meio
        self.livre = livre.ravel()
        self.nota = np.zeros(len(self.y), np.float32)

    def media(self, tinta, peso):
        """(média da tinta à vista, fração à vista) sob o peso, em cada posição."""
        dy, dx = np.nonzero(peso > 0.02)
        w = peso[dy, dx] / peso[dy, dx].sum()
        passos = (dy - self.meio) * self.forma[1] + dx - self.meio
        centro = self.y * self.forma[1] + self.x
        tinta = tinta.ravel()
        soma, vista = np.zeros(len(centro), np.float32), np.zeros(len(centro), np.float32)
        for a in range(0, len(centro), 20000):
            onde = centro[a:a + 20000, None] + passos
            v = self.livre[onde]
            vista[a:a + 20000] = v @ w
            soma[a:a + 20000] = (tinta[onde] * v) @ w
        return soma / np.maximum(vista, 1e-3), vista

    def filtrar(self, ficam):
        self.y, self.x, self.nota = self.y[ficam], self.x[ficam], self.nota[ficam]

    def pintados(self, tinta, setores, minimo_a_vista, minimo_tinta, falhas=0):
        """Ficam as posições com os setores à vista pintados; a nota é a média deles.

        falhas: quantos podem não o estar. Devolve, por posição, (fração à vista, setores falhados).
        """
        soma, vistos, maus = np.zeros((3, len(self.y)), np.float32)
        for s in setores:
            m, v = self.media(tinta, s)
            serve = v > 0.35
            maus = maus + (serve & (m < minimo_tinta))
            ficam = maus <= falhas
            soma, vistos, maus = (soma + serve * m * v)[ficam], (vistos + serve * v)[ficam], maus[ficam]
            self.filtrar(ficam)
        self.nota = soma / np.maximum(vistos, 1e-3)
        ficam = vistos >= minimo_a_vista * len(setores)
        self.filtrar(ficam)
        return vistos[ficam] / len(setores), maus[ficam]

    def limpos(self, tinta, setores, limite, maximo, minimo_a_vista=0):
        """Ficam as posições com poucos setores à volta com tinta que não pertence ao símbolo.

        Devolve os setores sujos de cada uma e quais das posições recebidas ficaram.
        """
        sujos, vistos = np.zeros((2, len(self.y)), int)
        for s in setores:
            m, v = self.media(tinta, s)
            sujos += (v > 0.35) & (m > limite)
            vistos += v > 0.35
        ficam = (sujos <= maximo) & (vistos >= minimo_a_vista)
        self.filtrar(ficam)
        return sujos[ficam], ficam

    def mapa(self):
        nota = np.full(self.forma, -1, np.float32)
        nota[self.y, self.x] = self.nota
        return nota


def _picos(nota, minimo, raio):
    n = 2 * int(raio) + 1
    topo = (nota >= minimo) & (nota == cv2.dilate(nota, np.ones((n, n), np.uint8)))
    ys, xs = np.nonzero(topo)
    ordem = np.argsort(-nota[ys, xs])
    aceites = []
    for i in ordem:
        if all(np.hypot(xs[i] - x, ys[i] - y) > raio for _, x, y in aceites):
            aceites.append((float(nota[ys[i], xs[i]]), int(xs[i]), int(ys[i])))
    return aceites


def _centro(nota, x, y):
    """Máximo da nota com precisão inferior ao píxel."""
    z = np.zeros((5, 5), nota.dtype)
    recorte = nota[max(y - 2, 0):y + 3, max(x - 2, 0):x + 3]
    dy, dx = max(2 - y, 0), max(2 - x, 0)
    z[dy:dy + recorte.shape[0], dx:dx + recorte.shape[1]] = recorte
    p = np.maximum(z - (z.max() - 0.12), 0)
    if not p.any():
        return float(x), float(y)
    return float(x - 2 + (p.sum(0) @ np.arange(5)) / p.sum()), float(y - 2 + (p.sum(1) @ np.arange(5)) / p.sum())


def _setores_do_aro(x, y, r0, r1, n):
    r, giro = np.hypot(x, y), np.mod(np.arctan2(y, x), 2 * np.pi)
    aro = (r >= r0) & (r <= r1)
    return [_reduzir(aro & (giro // (2 * np.pi / n) == k)) for k in range(n)]


def _traco(x, y, x1, y1, x2, y2, largura):
    n = np.hypot(x2 - x1, y2 - y1)
    u = ((x - x1) * (x2 - x1) + (y - y1) * (y2 - y1)) / n
    w = np.abs((x - x1) * (y2 - y1) - (y - y1) * (x2 - x1)) / n
    return (u >= 0) & (u <= n) & (w <= largura / 2)


def _desfocar(tinta, raio):
    lado = 2 * int(round(raio)) + 1
    return cv2.blur(tinta, (lado, lado))


def procurar_vegetacao(rgb, mm):
    """Árvores (417), arbustos (418) e outros objetos de vegetação (419): [(símbolo, x, y, ângulo)]."""
    verde = tinta_da_cor(rgb, "verde", 30, 100)
    if min(rgb.shape[:2]) < 2 * mm or verde.max() < 0.9:
        return []
    livre = (~_tapado(rgb, "preto", "castanho", "azul")).astype(np.float32)
    livre[verde > 0.9] = 1
    branco = np.clip(1 - (255 - rgb.min(axis=2).astype(np.float32)) / 70, 0, 1)
    perto = _desfocar(verde, 0.45 * mm)
    achados = []
    # 417: aro verde com o centro branco.
    meio, x, y = _janela(0.75, mm)
    r = np.hypot(x, y)
    s = _Sitios((perto > 0.12) & (verde < 0.5), livre, meio)
    aro, maus = s.pintados(verde, _setores_do_aro(x, y, 0.29, 0.46, 12), 0.28, 0.5, falhas=1)
    centro, visto = s.media(branco, _reduzir(r < 0.18))
    # Com o centro branco todo à vista, basta ver uma parte menor do aro.
    certo = (centro > 0.85) & (visto > 0.7)
    # Entre as duas linhas de um passeio, vê-se só metade do aro, mas o que se vê está todo certo.
    entre_linhas = (centro > 0.95) & (visto > 0.9) & (maus == 0) & (aro > 0.42) & (s.nota > 0.7)
    s.filtrar((visto > 0.15) & (centro > 0.55) & np.where(certo, (aro > 0.6) & (s.nota > 0.66) | (s.nota > 0.8),
                                                          (aro > 0.45) & (maus == 0) & (s.nota > 0.72)) | entre_linhas)
    s.limpos(verde, _setores_do_aro(x, y, 0.60, 0.70, 8), 0.5, 3)
    nota = s.mapa()
    achados += [("417", *_centro(nota, a, b), 0.0) for _, a, b in _picos(nota, 0.66, 0.6 * mm)]
    # 419: um x verde com orla branca.
    a = 0.512
    lados = ((1, 1), (-1, 1), (-1, -1), (1, -1))
    vaos = ((1, 0), (0, 1), (-1, 0), (0, -1))
    s = _Sitios((perto > 0.12) & (perto < 0.8) & ((verde > 0.7) | (livre == 0)), livre, meio)
    s.pintados(verde, [_reduzir(_traco(x, y, 0, 0, a * p, a * q, 0.2)) for p, q in lados], 0.55, 0.6)
    s.limpos(verde, [_reduzir(_traco(x, y, 0.32 * p, 0.32 * q, 0.6 * p, 0.6 * q, 0.2)) for p, q in vaos], 0.3, 0)
    nota = s.mapa()
    achados += [("419", *_centro(nota, p, q), 0.0) for _, p, q in _picos(nota, 0.75, 0.6 * mm)]
    # 418: disco verde com um ponto branco, que em baixa resolução quase não se vê.
    s = _Sitios(perto > 0.1, livre, meio)
    aro, _ = s.pintados(verde, _setores_do_aro(x, y, 0.16, 0.34, 8), 0.2, 0.55)
    cheio, visto = s.media(verde, _reduzir(r < 0.07))
    # O ponto do meio é uma mistura de verde e branco, nunca a cor do terreno.
    frio = ((rgb[:, :, 2].astype(np.float32) - rgb[:, :, 0]) > -20).astype(np.float32)
    frio = s.media(frio, _reduzir(r < 0.07))[0]
    # Para que lado pende o que se vê do disco: 0 se o que o tapa o atravessa a meio.
    a_vista = np.array([v for _, v in (s.media(verde, k) for k in _setores_do_aro(x, y, 0.16, 0.34, 8))])
    pender = np.abs(np.exp(1j * np.pi / 4 * np.arange(8)) @ a_vista) / np.maximum(a_vista.sum(axis=0), 1e-3)
    normal = (aro >= 0.4) & (visto >= 0.3) & (cheio < 0.93) & (cheio < s.nota - 0.08) & (frio > 0.6) \
        & ((visto > 0.6) | (cheio < 0.5)) & ((cheio < 0.7) | (pender < 0.35))
    # Com o ponto branco à vista basta uma parte do disco; com o disco à vista, o ponto pode estar tapado.
    com_ponto = (visto > 0.7) & (cheio < 0.3) & ((frio > 0.9) & (s.nota > 0.9) | (frio > 0.6) & (s.nota > 0.94))
    sem_ponto = (visto < 0.1) & (pender < 0.22) & ((aro >= 0.6) & (s.nota > 0.86) | (aro >= 0.5) & (s.nota > 0.95))
    ficam = normal | com_ponto | sem_ponto
    s.filtrar(ficam)
    entalado = com_ponto[ficam] & (s.nota > 0.94)  # entre dois traços vê-se pouco do que está à volta
    sujos, limpas = s.limpos(verde, _setores_do_aro(x, y, 0.50, 0.58, 8), 0.45, 2, np.where(entalado, 1, 3))
    # Sem o ponto à vista pode ser uma área verde, que tem cantos.
    certos = (normal | com_ponto)[ficam][limpas]
    cantos = np.max([m * (v > 0.35) for m, v in (s.media(verde, k) for k in _setores_do_aro(x, y, 0.42, 0.48, 8))], axis=0)
    s.filtrar(certos | (sujos == 0) & (cantos < 0.3))
    nota = s.mapa()
    for _, p, q in _picos(nota, 0.75, 0.45 * mm):
        if all(np.hypot(p - u, q - v) > (0.75 if c != "418" else 0.4) * mm for c, u, v, _ in achados):
            achados.append(("418", *_centro(nota, p, q), 0.0))
    return achados


def procurar_cruzes(rgb, mm):
    """Cruzes pretas (531) encostadas ou sobrepostas a outros traços: [(x, y, ângulo)]."""
    if min(rgb.shape[:2]) < 2 * mm:
        return []
    preto = np.clip((150 - rgb.max(axis=2).astype(np.float32)) / 90, 0, 1)
    livre = (~_tapado(rgb, "azul", "verde")).astype(np.float32)
    livre[preto > 0.9] = 1
    meio, x, y = _janela(0.8, mm)
    perto = _desfocar(preto, 0.4 * mm)
    onde = (_desfocar(preto, 0.05 * mm) > 0.75) & (perto > 0.25) & (perto < 0.8)
    lados = ((1, 1), (-1, 1), (-1, -1), (1, -1))
    a, candidatos = 0.50, []
    for graus in range(0, 90, 10):
        c, s = np.cos(np.radians(graus)), np.sin(np.radians(graus))
        u, v = x * c + y * s, -x * s + y * c
        sitios = _Sitios(onde, livre, meio)
        sitios.pintados(preto, [_reduzir(_traco(u, v, 0, 0, a * p, a * q, 0.17)) for p, q in lados], 0.88, 0.72)
        sitios.filtrar(sitios.nota > 0.84)
        sitios.limpos(preto, [_reduzir(_traco(u, v, 0.27 * p, 0.27 * q, 0.42 * p, 0.42 * q, 0.16))
                              for p, q in ((1, 0), (0, 1), (-1, 0), (0, -1))], 0.35, 1)
        # Ao lado de cada braço não há preto: um muro é mais largo do que a cruz.
        sitios.limpos(preto, [_reduzir(_traco(u, v, 0.32 * p - k * q, 0.32 * q + k * p, 0.46 * p - k * q, 0.46 * q + k * p, 0.08))
                              for p, q in lados for k in (0.125, -0.125)], 0.6, 1)
        # Os braços acabam: um cruzamento de linhas continua a direito para lá deles.
        seguem = np.zeros(len(sitios.y), int)
        for p, q in lados:
            perto_, longe_ = (sitios.media(preto, _reduzir(_traco(u, v, r * p, r * q, (r + 0.07) * p, (r + 0.07) * q, 0.24)))[0] > 0.3
                              for r in (0.62, 0.80))
            seguem += perto_ & longe_
        sitios.filtrar(seguem <= 1)
        nota = sitios.mapa()
        candidatos += [(n, *_centro(nota, p, q), np.radians(graus)) for n, p, q in _picos(nota, 0.84, 0.5 * mm)]
    achados = []
    for _, p, q, giro in sorted(candidatos, reverse=True):
        if all(np.hypot(p - u, q - v) > 0.55 * mm for u, v, _ in achados):
            achados.append((p, q, giro))
    return achados


def procurar_agua(rgb, mm):
    """Asteriscos azuis (313) tapados em parte: [(x, y, ângulo)]."""
    azul = tinta_da_cor(rgb, "azul", 40, 110)
    # As áreas de água são mais largas do que os braços do símbolo e maiores do que o centro dele.
    disco = cv2.getStructuringElement(cv2.MORPH_ELLIPSE, (int(0.45 * mm) | 1,) * 2)
    largas = cv2.morphologyEx((azul > 0.5).astype(np.uint8), cv2.MORPH_OPEN, disco)
    _, etiquetas, medidas, _ = cv2.connectedComponentsWithStats(largas)
    grandes = medidas[:, 4] > mm * mm
    grandes[0] = False
    azul[cv2.dilate(grandes[etiquetas].astype(np.uint8), np.ones((7, 7), np.uint8)) > 0] = 0
    if min(rgb.shape[:2]) < 2 * mm or azul.max() < 0.9:
        return []
    livre = (~_tapado(rgb, "preto", "verde")).astype(np.float32)
    livre[azul > 0.9] = 1
    # Uma linha de norte que passe por cima não conta nem a favor nem contra.
    alto = 2 * int(0.8 * mm) + 1
    meridiano = cv2.morphologyEx((azul > 0.5).astype(np.uint8), cv2.MORPH_OPEN, np.ones((alto, 1), np.uint8))
    livre[cv2.dilate(meridiano, np.ones((1, 7), np.uint8)) > 0] = 0
    meio, x, y = _janela(0.75, mm)
    pontas = np.radians(-90 + 72 * np.arange(5))
    s = _Sitios(_desfocar(azul, 0.4 * mm) > 0.12, livre, meio)
    s.pintados(azul, [_reduzir(_traco(x, y, 0, 0, 0.57 * np.cos(t), 0.57 * np.sin(t), 0.18)) for t in pontas], 0.5, 0.6)
    sujos, _ = s.limpos(azul, [_reduzir(_traco(x, y, 0.36 * np.cos(t), 0.36 * np.sin(t), 0.55 * np.cos(t), 0.55 * np.sin(t), 0.16))
                    for t in pontas + np.radians(36)], 0.35, 1)
    s.filtrar((sujos == 0) | (s.nota > 0.85))
    nota = s.mapa()
    return [(*_centro(nota, p, q), 0.0) for _, p, q in _picos(nota, 0.8, 0.6 * mm)]
