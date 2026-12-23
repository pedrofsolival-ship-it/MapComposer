"""Reconhecimento de pilares: blocos pretos numa cobertura cinzenta ou isolados.

Um bloco preto com cobertura a toda a volta não é um muro. Os quadrados são pilares
(522.1); os alongados não cabem nesse símbolo pontual, de tamanho fixo, e ficam num
símbolo linear próprio (ver `omap.PILAR_ALONGADO`).
"""

import cv2
import numpy as np
from scipy.optimize import minimize
from skimage.measure import label, regionprops

from .cores import INDICE, PALETA

LADO_MM = 0.5  # lado do símbolo 522.1
LARGURA_MM = 0.4  # largura do pilar alongado


def extrair_pilares(rgb, classes, mm, lado_max_mm=0.75, comprimento_max_mm=2.0):
    """Devolve (quadrados, alongados, máscara dos píxeis ocupados).

    quadrados: (x, y, ângulo em radianos). alongados: pares de pontos do eixo.
    """
    preto = (classes == INDICE["preto"]).astype(np.uint8)
    # Separa os blocos do contorno fino da cobertura em que assentam.
    lado = int(round(0.24 * mm))
    disco = cv2.getStructuringElement(cv2.MORPH_ELLIPSE, (lado, lado))
    grosso = cv2.morphologyEx(preto, cv2.MORPH_OPEN, disco)
    # Junto ao preto há píxeis de transição com o tom dos edifícios: só contam manchas.
    edificios = cv2.morphologyEx((classes == INDICE["edificio"]).astype(np.uint8),
                                 cv2.MORPH_OPEN, np.ones((5, 5), np.uint8)) > 0
    escuro = np.clip(1 - rgb.max(axis=2) / max(PALETA["cobertura"]), 0, 1).astype(np.float32)
    quadrados, alongados = [], []
    ocupado = np.zeros(classes.shape, bool)
    margem = int(round(0.3 * mm))
    for regiao in regionprops(label(grosso, connectivity=2)):
        y0, x0, y1, x1 = regiao.bbox
        if max(y1 - y0, x1 - x0) > comprimento_max_mm * mm or regiao.area < 0.1 * mm * mm:
            continue
        if min(y0, x0) == 0 or y1 == classes.shape[0] or x1 == classes.shape[1]:
            continue  # cortado pela margem da imagem
        yy, xx = np.nonzero(regiao.image)
        pontos = np.column_stack([xx + x0, yy + y0]).astype(np.float32)
        (cx, cy), medidas, angulo = cv2.minAreaRect(pontos)
        a, b = (m + 1 for m in medidas)
        # A abertura come os cantos, daí a folga na área.
        if regiao.area < 0.65 * a * b or min(a, b) < 0.28 * mm:
            continue

        janela = (slice(max(y0 - margem, 0), y1 + margem), slice(max(x0 - margem, 0), x1 + margem))
        bloco = np.zeros(classes[janela].shape, np.uint8)
        dy, dx = y0 - janela[0].start, x0 - janela[1].start
        bloco[dy:dy + y1 - y0, dx:dx + x1 - x0] = regiao.image
        # Salta os píxeis de transição junto ao bloco.
        dentro = cv2.dilate(bloco, np.ones((5, 5), np.uint8))
        orla = (cv2.dilate(dentro, np.ones((5, 5), np.uint8)) > dentro) & (preto[janela] == 0)
        volta = classes[janela][orla]
        if not len(volta) or edificios[janela][orla].mean() > 0.05:
            continue
        # Os tons de transição (edifício fora de manchas) não dizem o que há em volta.
        volta = volta[volta != INDICE["edificio"]]
        coberto = (volta == INDICE["cobertura"]).mean() if len(volta) else 0
        quadrado = max(a, b) < 1.6 * min(a, b)
        # Um bloco quadrado sem traço nenhum a tocar-lhe também é um pilar, seja qual for o chão.
        solto = not preto[janela][(cv2.dilate(dentro, np.ones((5, 5), np.uint8)) > 0) & (dentro == 0)].any()
        if quadrado and max(a, b) <= lado_max_mm * mm and (coberto > 0.35 or solto):
            ajuste = _ajustar_quadrado(escuro, cx, cy, LADO_MM * mm)
            if ajuste is None:
                continue  # redondo ou de outro tamanho: não é um pilar
            quadrados.append(ajuste)
        elif not quadrado and coberto > 0.9:
            if a < b:
                a, b, angulo = b, a, angulo + 90
            x, y, angulo, comprido = _ajustar_retangulo(
                escuro, cx, cy, np.radians(angulo), a, LARGURA_MM * mm, livre=True)
            meio = np.array([np.cos(angulo), np.sin(angulo)]) * comprido / 2
            alongados.append([(x - meio[0], y - meio[1]), (x + meio[0], y + meio[1])])
        else:
            continue
        ocupado[janela] |= dentro > 0
    return quadrados, alongados, ocupado


def completar_coberturas(classes, ocupado, mm):
    """Classes em que a cobertura continua por baixo dos pilares e muros que tem em cima."""
    raio = int(np.ceil(0.36 * mm))  # tapa os pilares e os muros, dos dois lados
    disco = cv2.getStructuringElement(cv2.MORPH_ELLIPSE, (2 * raio + 1,) * 2)

    def fechar(mascara):
        return cv2.morphologyEx(np.pad(mascara, raio), cv2.MORPH_CLOSE, disco)[raio:-raio, raio:-raio] > 0

    # Primeiro os pilares, que podem deixar só uma nesga de cobertura até ao contorno.
    pilares = ocupado & fechar((classes == INDICE["cobertura"]).astype(np.uint8))
    classes = np.where(pilares, INDICE["cobertura"], classes)
    saida = classes.copy()
    nucleo = np.ones((3, 3), np.uint8)
    cobertura = (classes == INDICE["cobertura"]).astype(np.uint8)
    limpa = cv2.morphologyEx(cobertura, cv2.MORPH_OPEN, nucleo)
    # Entre a cobertura e um traço preto há meios-tons com a cor de outros cinzentos:
    # do lado da cobertura contam como traço; do lado de fora, não lhe pertencem.
    junto = cv2.dilate(limpa, nucleo) > 0
    meios_tons = cobertura > limpa
    for nome in ("edificio", "cinzento_35"):
        cor = (classes == INDICE[nome]).astype(np.uint8)
        meios_tons |= cor > cv2.morphologyEx(cor, cv2.MORPH_OPEN, nucleo)
    saida[meios_tons & junto] = INDICE["preto"]
    saida[(cobertura > limpa) & ~junto] = INDICE["area_interdita"]

    # Só por baixo de traços grossos: os finos são os contornos e separam as coberturas.
    preto = (saida == INDICE["preto"]).astype(np.uint8)
    lado = int(round(0.3 * mm))
    grosso = cv2.morphologyEx(preto, cv2.MORPH_OPEN, cv2.getStructuringElement(cv2.MORPH_ELLIPSE, (lado, lado)))
    grosso = cv2.dilate(grosso, np.ones((5, 5), np.uint8)) & preto
    saida[fechar(limpa) & (grosso > 0)] = INDICE["cobertura"]

    # Uma linha fina com cobertura dos dois lados (degraus) está em cima dela: não a divide.
    cobertura = (saida == INDICE["cobertura"]).astype(np.uint8)
    lado = int(round(0.21 * mm)) | 1
    unida = cv2.morphologyEx(np.pad(cobertura, lado), cv2.MORPH_CLOSE,
                             cv2.getStructuringElement(cv2.MORPH_ELLIPSE, (lado, lado)))[lado:-lado, lado:-lado]
    saida[(unida > 0) & ((saida == INDICE["preto"]) | meios_tons) & (grosso == 0)] = INDICE["cobertura"]
    return saida


def coberturas_pequenas(classes, desenhadas, mm, minimo_mm2=0.05, maximo_mm2=0.3, contorno_min=0.7):
    """Coberturas de entrada de edifício, de meio milímetro, que a deteção de áreas não apanha.

    A linha da fachada divide-as muitas vezes ao meio. Ajusta-se um retângulo às duas partes
    e só se aceita se tiver o contorno preto à volta. desenhadas: máscara das já reconhecidas.
    """
    clara = np.isin(classes, [INDICE["cobertura"], INDICE["cinzento_35"]]).astype(np.uint8)
    clara = cv2.morphologyEx(clara, cv2.MORPH_CLOSE, np.ones((max(3, int(0.26 * mm)),) * 2, np.uint8))
    total, etiquetas, medidas, _ = cv2.connectedComponentsWithStats(clara, connectivity=4)
    preto = (classes == INDICE["preto"]).astype(np.uint8)
    aneis, folga = [], int(0.3 * mm)
    for i in range(1, total):
        x, y, w, h, area = medidas[i]
        if not minimo_mm2 * mm * mm < area < maximo_mm2 * mm * mm or min(w, h) < 0.2 * mm:
            continue
        x0, y0 = max(x - folga, 0), max(y - folga, 0)
        janela = np.s_[y0:y + h + folga, x0:x + w + folga]
        mancha = etiquetas[janela] == i
        if (desenhadas[janela] & mancha).sum() > 0.3 * area:
            continue
        if not (classes[janela] == INDICE["edificio"])[cv2.dilate(mancha.astype(np.uint8), np.ones((9, 9))) > 0].any():
            continue
        (cx, cy), (a, b), angulo = cv2.minAreaRect(np.argwhere(mancha)[:, ::-1].astype(np.float32))
        if area < 0.6 * (a + 1) * (b + 1):
            continue
        # O eixo do contorno passa a meia espessura (0,05 mm) da orla da mancha.
        cantos = cv2.boxPoints(((cx, cy), (a + 1 + 0.1 * mm, b + 1 + 0.1 * mm), angulo))
        volta = np.zeros(mancha.shape, np.uint8)
        cv2.polylines(volta, [np.round(cantos).astype(np.int32)], True, 1, 1)
        if preto[janela][volta > 0].mean() >= contorno_min:
            aneis.append([(float(u) + x0, float(v) + y0, 0) for u, v in cantos])
    return aneis


def _ajustar_quadrado(escuro, cx, cy, lado):
    """Posição e rotação do quadrado que melhor cobre o bloco, ou None se não for quadrado."""
    meio, fino = int(lado) + 3, 8
    x0, y0 = int(round(cx)) - meio, int(round(cy)) - meio
    if min(x0, y0) < 0:
        return None
    janela = escuro[y0:y0 + 2 * meio, x0:x0 + 2 * meio]
    if janela.shape != (2 * meio, 2 * meio):
        return None

    def cheio(x, y, angulo, l):
        cantos = cv2.boxPoints(((x - x0 + 0.5, y - y0 + 0.5), (l, l), angulo)) * fino
        tela = np.zeros((2 * meio * fino,) * 2, np.uint8)
        cv2.fillPoly(tela, [cantos.round().astype(np.int32)], 255)
        peso = cv2.resize(tela, janela.shape, interpolation=cv2.INTER_AREA).astype(np.float32)
        return float((peso * janela).sum() / peso.sum())

    passos = (-1, -0.5, 0, 0.5, 1)
    por_angulo = [max((cheio(cx + dx, cy + dy, a, lado), cx + dx, cy + dy, a)
                      for dx in passos for dy in passos) for a in range(0, 90, 5)]
    melhor, x, y, angulo = max(por_angulo)
    contraste = melhor - min(por_angulo)[0]  # um círculo é igual em todos os ângulos
    if melhor < 0.8 or contraste < 0.06 or cheio(x, y, angulo, 1.35 * lado) > 0.75:
        return None
    x, y, angulo, _ = _ajustar_retangulo(escuro, x, y, np.radians(angulo), lado, lado)
    return x, y, angulo


def _ajustar_retangulo(escuro, cx, cy, angulo, comprido, largo, livre=False):
    """Acerta posição e ângulo (e comprimento, se livre) pelos tons da imagem.

    Compara a parte de cada píxel que o retângulo cobre com o escuro desse píxel, o que
    dá uma precisão melhor do que um píxel.
    """
    meio = int(np.ceil(comprido / 2)) + 4
    x0, y0 = int(round(cx)) - meio, int(round(cy)) - meio
    ya, yb = max(y0, 0), min(y0 + 2 * meio + 1, escuro.shape[0])
    xa, xb = max(x0, 0), min(x0 + 2 * meio + 1, escuro.shape[1])
    janela = escuro[ya:yb, xa:xb]
    yy, xx = np.mgrid[ya:yb, xa:xb].astype(float)

    def coberto(v):
        c, s = np.cos(v[2] / 20), np.sin(v[2] / 20)
        dx, dy = xx - v[0], yy - v[1]
        rampa = [np.clip(lado / 2 - np.abs(d) + 0.5, 0, 1)
                 for d, lado in ((dx * c + dy * s, v[3] if livre else comprido), (dy * c - dx * s, largo))]
        return rampa[0] * rampa[1]

    inicio = [cx, cy, angulo * 20] + ([comprido] if livre else [])
    # Só conta a vizinhança do bloco: o contorno da cobertura pode passar perto.
    peso = cv2.dilate((coberto(inicio) > 0).astype(np.uint8), np.ones((3, 3), np.uint8))

    def erro(v):
        return float((peso * np.abs(coberto(v) - janela)).sum())
    v = minimize(erro, inicio, method="Nelder-Mead",
                 options={"xatol": 0.02, "fatol": 0.01, "initial_simplex": [inicio] + [
                     [q + (0.7 if i == j else 0) for i, q in enumerate(inicio)]
                     for j in range(len(inicio))]}).x
    return float(v[0]), float(v[1]), float(v[2] / 20), float(v[3]) if livre else comprido
