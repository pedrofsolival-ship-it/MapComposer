import cv2
import numpy as np

from mapcomposer.converter import reconhecer
from mapcomposer.cores import PALETA
from mapcomposer.desenhar import diferenca
from mapcomposer.formas import CURVA, achatar
from mapcomposer.omap import TRIANGULO

PPP = 495.3
FINO = 4  # o desenho é feito quatro vezes maior e reduzido, para ter meios-tons como a imagem


def tela(fundo="pavimento", lado=400):
    return np.full((lado * FINO, lado * FINO, 3), PALETA[fundo], np.uint8)


def reduzir(img):
    return cv2.resize(img, None, fx=1 / FINO, fy=1 / FINO, interpolation=cv2.INTER_AREA)


def traco(img, pontos, cor, largura):
    cv2.polylines(img, [np.round(np.array(pontos) * FINO).astype(np.int32)], False, PALETA[cor],
                  int(round(largura * FINO)))


def codigos(objetos):
    return [c for c, _, _ in objetos]


def test_linha_fina_curva_de_nivel_e_linha_norte():
    img = tela()
    traco(img, [(40, 60), (360, 90)], "preto", 2.0)
    traco(img, [(40, 200), (360, 260)], "castanho", 2.7)
    traco(img, [(40, 330), (360, 330)], "castanho", 4.9)
    r = reconhecer(reduzir(img), PPP)
    assert codigos(r).count("501.1") == 1
    assert sum(c in ("101", "102", "103") for c in codigos(r)) == 2
    linha = np.array(achatar(next(a for c, _, a in r if c == "501.1")[0]))
    assert np.abs(linha[[0, -1]] - [(40, 60), (360, 90)]).max() < 3


def test_areas_de_cores_diferentes_encaixam():
    img = tela()
    img[:, 200 * FINO:] = PALETA["area_interdita"]
    r = reconhecer(reduzir(img), PPP)
    assert {"501.5", "520"} <= set(codigos(r))


def test_triangulo_de_passagem_inferior():
    img = tela()
    cantos = np.array([(100, 100), (113, 100), (106.5, 111.3)])
    cv2.fillPoly(img, [np.round(cantos * FINO).astype(np.int32)], (0, 0, 0))
    r = [a[0] for c, _, a in reconhecer(reduzir(img), PPP) if c == TRIANGULO]
    assert len(r) == 1
    achados = np.array([p[:2] for p in r[0]])
    assert max(np.linalg.norm(achados - c, axis=1).min() for c in cantos) < 1.5


def test_meio_ponto_de_muro_nao_e_triangulo():
    img = tela()
    traco(img, [(60, 200), (340, 200)], "preto", 4)
    cv2.circle(img, (200 * FINO, 203 * FINO), int(4.9 * FINO), (0, 0, 0), -1)
    assert TRIANGULO not in codigos(reconhecer(reduzir(img), PPP))


def test_arco_de_muro_fica_curvo_e_quina_fica_viva():
    img = tela()
    t = np.linspace(np.pi, 0, 60)
    arco = [(200 + 14 * np.cos(a), 150 - 14 * np.sin(a)) for a in t]
    traco(img, [(186, 300), *arco, (214, 300), (330, 300)], "preto", 7.8)
    muros = [a[0] for c, _, a in reconhecer(reduzir(img), PPP) if c == "515"]
    assert len(muros) == 1
    assert any(p[2] & CURVA for p in muros[0])
    vertices = np.array([p[:2] for p in muros[0]])
    assert np.linalg.norm(vertices - (214, 300), axis=1).min() < 1.5
    pontos = np.array(achatar(muros[0]))
    no_arco = pontos[pontos[:, 1] < 145]
    assert np.abs(np.hypot(no_arco[:, 0] - 200, no_arco[:, 1] - 150) - 14).max() < 1.5


def test_diferenca_ignora_um_pixel_de_desvio():
    a = np.full((50, 50, 3), 255, np.uint8)
    b = a.copy()
    a[:, 20:23], b[:, 21:24] = 0, 0
    assert not any(m.any() for m in diferenca(a, b))
    b[:, 40:43] = 0
    assert any(m.any() for m in diferenca(a, b))
