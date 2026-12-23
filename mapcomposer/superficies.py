"""Divisão do mapa em superfícies coloridas que encaixam umas nas outras.

Cada píxel fica com uma só cor de área, incluindo os que estão por baixo de traços. As
cores de baixo prolongam-se um pouco sob as de cima, na ordem em que o mapa é impresso,
para que não fiquem frestas entre polígonos ajustados em separado.
"""

import cv2
import numpy as np
from scipy.ndimage import binary_fill_holes, find_objects, gaussian_filter1d
from skimage.measure import find_contours, label, regionprops

from .cores import INDICE, preencher
from .curvas import ajustar_linha
from .formas import area, regularizar

# Da cor impressa por cima para a de baixo, com o símbolo da área.
ORDEM = [
    ("roxo", "714"), ("edificio", None), ("cobertura", None), ("pavimento_transito", "501.11"),
    ("pavimento", "501.5"), ("azul_agua", "301.3"), ("azul", "301.1"), ("azul_30", "302.1"), ("cinzento_35", "214"),
    ("area_interdita", "520"), ("verde", "410"), ("verde_60", "408"),
    ("verde_30", "406"), ("terreno_aberto", "401"), ("terreno_aberto_irregular", "403"),
    ("branco", "405"),
]


def dividir(base, mm, minimo_mm2=0.12):
    """Reparte todos os píxeis pelas cores de área. base: classes sem sobrepostos."""
    nucleo = np.ones((3, 3), np.uint8)
    minimo = minimo_mm2 * mm * mm
    mapa = np.full(base.shape, 255, np.uint8)
    for nome, _ in ORDEM:
        mancha = (base == INDICE[nome]).astype(np.uint8)
        if nome == "cinzento_35":  # também é a cor da transição entre o cinzento e o branco
            largo = cv2.morphologyEx(mancha, cv2.MORPH_OPEN, np.ones((9, 9), np.uint8))
            mancha &= cv2.dilate(largo, np.ones((5, 5), np.uint8))
        mancha = cv2.morphologyEx(mancha, cv2.MORPH_OPEN, nucleo)
        etiquetas = label(mancha, connectivity=1)
        grandes = np.bincount(etiquetas.ravel()) >= minimo * {"branco": 0.6, "cinzento_35": 4}.get(nome, 1)
        grandes[0] = False
        mapa[grandes[etiquetas]] = INDICE[nome]
    return preencher(mapa, mapa == 255)


def extrair_superficies(mapa, mm, sobreposicao_mm=0.15, tolerancia_mm=0.045, tinta=None, classes=None):
    """Devolve [(símbolo, polígono)] de baixo para cima. classes: as cores que se veem, sem nada retirado."""
    objetos = []
    raio = int(round(sobreposicao_mm * mm))
    disco = cv2.getStructuringElement(cv2.MORPH_ELLIPSE, (2 * raio + 1,) * 2)
    acima = np.zeros(mapa.shape, bool)
    for nome, simbolo in ORDEM:
        propria = mapa == INDICE[nome]
        if simbolo and propria.any():
            # O branco imprime-se por cima das outras cores: não pode passar dos seus limites.
            mascara = propria if nome == "branco" else propria | ((cv2.dilate(propria.astype(np.uint8), disco) > 0) & acima)
            if nome == "cinzento_35":  # a curva lisa não segue ao píxel o recorte da cor de baixo
                mascara = cv2.dilate(mascara.astype(np.uint8), np.ones((3, 3), np.uint8)) > 0
            objetos += [(simbolo, p) for p in _poligonos(mascara, mm, tolerancia_mm, tinta,
                                                        vista=None if classes is None or nome == "branco" else classes == INDICE[nome],
                                                        lisa=nome == "cinzento_35")]
        acima |= propria
    return objetos[::-1]


def _poligonos(mascara, mm, tolerancia_mm, tinta, minimo_mm2=0.1, vista=None, lisa=False):
    etiquetas = label(mascara, connectivity=1)
    poligonos = []
    for i, janela in enumerate(find_objects(etiquetas), 1):
        forma = etiquetas[janela] == i
        if forma.sum() < minimo_mm2 * mm * mm:
            continue
        forma = np.pad(forma, 1)
        cheia = binary_fill_holes(forma)
        buracos = label(cheia & ~forma, connectivity=1)
        tamanhos = np.bincount(buracos.ravel())
        forma |= (tamanhos < 0.05 * mm * mm)[buracos] & (buracos > 0)
        y0, x0 = janela[0].start - 1, janela[1].start - 1
        aneis = []
        quadrado = None
        if vista is not None and forma.sum() < 1.5 * mm * mm:
            quadrado = _quadrado(_parte_a_vista(vista[janela] & forma[1:-1, 1:-1], forma.sum()), mm)
        if quadrado:
            poligonos.append([[(x + x0 + 1, y + y0 + 1, 0) for x, y in quadrado]])
            continue
        for contorno in find_contours(forma.astype(float), 0.5):
            pontos = contorno[:-1, ::-1] + (x0, y0)
            if lisa:
                anel = ajustar_linha(_alisar(pontos, 0.12 * mm), mm, fechado=True, lisa=True)[:-1]
            else:
                anel = regularizar(pontos, mm, tolerancia_mm=tolerancia_mm, tinta=tinta)
            if len(anel) >= 3 and area(anel) > 0.03 * mm * mm:
                aneis.append(anel)
        if aneis:
            aneis.sort(key=area, reverse=True)
            poligonos.append(aneis)
    return poligonos


def _alisar(pontos, desvio):
    """Contorno fechado sem os degraus dos píxeis."""
    return gaussian_filter1d(np.asarray(pontos, float), desvio, axis=0, mode="wrap")


def _parte_a_vista(vista, dimensao):
    """Contorno da parte de uma mancha que nada tapa, se for a maior parte dela; senão None."""
    # Os meios-tons à volta das linhas deixam restos finos, que não são da mancha.
    vista = cv2.morphologyEx(np.pad(vista, 1).astype(np.uint8), cv2.MORPH_OPEN, np.ones((3, 3), np.uint8))
    etiquetas = label(vista, connectivity=1)
    tamanhos = np.bincount(etiquetas.ravel())
    tamanhos[0] = 0
    if tamanhos.max() < 0.35 * dimensao:
        return None
    contornos = find_contours((etiquetas == tamanhos.argmax()).astype(float), 0.5)
    return max(contornos, key=len)[:-1, ::-1] - 1


def _quadrado(pontos, mm, comum_min=0.82):
    """O retângulo com a mesma dimensão, se a mancha for quase retangular; senão None.

    Uma linha que lhe passe por cima come-lhe um canto, que o contorno mostraria cortado.
    """
    if pontos is None or min(np.ptp(pontos, axis=0)) < 0.25 * mm:
        return None
    dimensao = area([(*p, 0) for p in pontos])
    if dimensao < 0.68 * np.prod(cv2.minAreaRect(pontos.astype(np.float32))[1]):
        return None
    k, canto = 4, pontos.min(axis=0) - 3
    forma = tuple(int(v) for v in np.ceil(np.ptp(pontos, axis=0)[::-1] + 6) * k)

    def tela(p):
        return cv2.fillPoly(np.zeros(forma, np.uint8), [np.round((p - canto) * k * 16).astype(np.int32)], 1, shift=4) > 0
    mancha = tela(pontos)
    melhor = None
    for graus in range(0, 90, 5):
        c, s = np.cos(np.radians(graus)), np.sin(np.radians(graus))
        eixos = np.array([[c, s], [-s, c]])
        p = pontos @ eixos.T
        menor, maior = p.min(axis=0), p.max(axis=0)
        meio, metade = (menor + maior) / 2, (maior - menor) / 2
        metade = metade * np.sqrt(dimensao / (4 * metade.prod()))
        cantos = (meio + metade * [(-1, -1), (1, -1), (1, 1), (-1, 1)]) @ eixos
        r = tela(cantos)
        comum = (r & mancha).sum() / (r | mancha).sum()
        if melhor is None or comum > melhor[0]:
            melhor = comum, cantos
    disco = np.zeros(forma, np.uint8)
    x, y = (pontos.mean(axis=0) - canto) * k
    cv2.circle(disco, (int(x), int(y)), int(round(np.sqrt(dimensao / np.pi) * k)), 1, -1)
    redondo = ((disco > 0) & mancha).sum() / ((disco > 0) | mancha).sum()
    return [(float(x), float(y)) for x, y in melhor[1]] if melhor[0] > max(comum_min, redondo) else None


def extrair_faixas(classes, discos, mm, nome="verde", representado=None, compridas=True):
    """Faixas estreitas e compridas de uma cor (sebes, canteiros), que não são árvores nem estão já representadas.

    compridas: só aceita as que têm pelo menos o triplo da largura. Devolve (polígonos, máscara).
    """
    nomes = (nome, "cinzento_35") if nome == "cobertura" else (nome,)
    verde = np.isin(classes, [INDICE[n] for n in nomes]) & ~discos
    # As cinzentas e as interditas encostam-se aos edifícios e podem ser muito pequenas.
    minimo_mm2 = 0.05 if nome in ("cobertura", "area_interdita") else 0.12
    disco = cv2.getStructuringElement(cv2.MORPH_ELLIPSE, (int(0.5 * mm) | 1,) * 2)
    largas = cv2.dilate(cv2.morphologyEx(verde.astype(np.uint8), cv2.MORPH_OPEN, disco), np.ones((5, 5), np.uint8)) > 0
    etiquetas = label(verde & ~largas, connectivity=2)
    mascara = np.zeros(classes.shape, bool)
    for r in regionprops(etiquetas):
        if r.area > max(minimo_mm2 * mm * mm, 1.7 * r.axis_major_length) and (
                not compridas or r.axis_major_length > max(0.9 * mm, 3 * r.axis_minor_length)):
            esta = etiquetas == r.label
            if representado is None or representado[esta].mean() < 0.6:
                mascara[esta] = True
    # Um traço preto por cima não a parte, e a faixa prolonga-se até meio do contorno.
    escuro = classes == INDICE["preto"]
    alargada = cv2.dilate(mascara.astype(np.uint8), np.ones((3, 3), np.uint8)) > 0
    mascara |= alargada & escuro
    return (_poligonos(mascara, mm, 0.045, None, 0.05) if mascara.any() else []), mascara
