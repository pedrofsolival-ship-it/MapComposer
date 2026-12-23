"""Escarpas com riscos, remates de muros e escadas, quadrados pequenos e rocha."""

import cv2
import numpy as np
import pytest
from test_simbolos import FINO, PPP, codigos, reduzir, tela, traco

from mapcomposer import omap
from mapcomposer.converter import reconhecer
from mapcomposer.cores import PALETA
from mapcomposer.escadas import extrair_escadas
from mapcomposer.formas import achatar

MM = PPP / 25.4
MUROS = {"515", "513.1", "513.2", omap.MURO_LISO, omap.PONTO_DE_MURO, omap.MEIO_PONTO_DE_MURO}


def rodado(p, graus, centro=(200, 200)):
    c, s = np.cos(np.radians(graus)), np.sin(np.radians(graus))
    return tuple((np.array([[c, -s], [s, c]]) @ (np.array(p, float) - centro) + centro).tolist())


@pytest.mark.parametrize("largura,simbolo", [(0.30, "202.1"), (0.50, "201")])
def test_escarpa_com_riscos_e_um_so_objeto_com_a_sua_espessura(largura, simbolo):
    img = tela("terreno_aberto")
    traco(img, [rodado((100, 200), 14), rodado((300, 200), 14)], "preto", largura * MM)
    for x in np.arange(100 + 0.2 * MM, 300, 0.75 * MM):
        traco(img, [rodado((x, 200), 14), rodado((x, 200 + 0.72 * MM), 14)], "preto", 0.18 * MM)
    r = codigos(reconhecer(reduzir(img), PPP))
    assert r.count(simbolo) == 1 and not MUROS & set(r) and "501.1" not in r


def test_o_fim_de_um_muro_nao_encurva_para_o_traco_fino_que_dele_sai():
    img = tela("pavimento")
    traco(img, [(80, 260), (220, 170)], "preto", 0.40 * MM)
    traco(img, [(220, 168), (262, 178)], "preto", 0.10 * MM)
    traco(img, [(262, 100), (262, 300)], "preto", 0.40 * MM)
    objetos = reconhecer(reduzir(img), PPP)
    muro = next(a[0] for c, _, a in objetos if c == "515" and min(p[0] for p in a[0]) < 100)
    p = np.array(achatar(muro))
    u = np.array([140, -90]) / np.hypot(140, 90)
    d = p - (80, 260)
    assert np.abs(d[:, 0] * u[1] - d[:, 1] * u[0]).max() < 1.5
    fino = np.array(next(a[0] for c, _, a in objetos if c == "501.1"))[:, 0]
    assert fino.min() < 225 and fino.max() > 262 - 0.24 * MM  # chega aos dois muros


def test_ultimo_lado_fino_de_um_muro_e_de_suporte_com_o_seu_ponto():
    img = tela("terreno_aberto")
    traco(img, [(100, 100), (200, 200)], "preto", 0.40 * MM)
    traco(img, [(200, 200), (184, 214)], "preto", 0.21 * MM)
    meio, u = np.array([192, 207]), np.array([-16, 14]) / np.hypot(16, 14)
    t = np.linspace(0, np.pi, 20)[:, None]
    arco = meio + 0.3 * MM * (np.cos(t) * u + np.sin(t) * np.array([-u[1], u[0]]) * -1)
    cv2.fillPoly(img, [np.round(arco * FINO).astype(np.int32)], (0, 0, 0))
    r = reconhecer(reduzir(img), PPP)
    assert codigos(r).count("515") == 1 and codigos(r).count("513.2") == 1
    p = np.array(next(a[0] for c, _, a in r if c == "513.2"))[:, :2]
    p, v = p[0], p[-1] - p[0]
    # Os meios pontos ficam à direita do sentido da linha (y para baixo).
    assert v[0] * (arco[10] - p)[1] - v[1] * (arco[10] - p)[0] > 0


def test_muro_grosso_com_duas_quinas_seguidas_no_fim_continua_grosso():
    img = tela("terreno_aberto")
    traco(img, [(100, 200), (200, 200), (200, 212), (214, 212)], "preto", 0.40 * MM)
    r = codigos(reconhecer(reduzir(img), PPP))
    assert r.count("515") == 1 and "513.2" not in r


def test_quadrado_de_pavimento_com_um_canto_tapado_tem_quatro_cantos():
    img = tela("terreno_aberto")
    lado = 0.75 * MM
    cantos = [rodado((200 + a * lado / 2, 200 + b * lado / 2), 30) for a, b in ((-1, -1), (1, -1), (1, 1), (-1, 1))]
    cv2.fillPoly(img, [np.round(np.array(cantos) * FINO).astype(np.int32)], PALETA["pavimento"])
    traco(img, [rodado((180, 194), 30), rodado((194, 194), 30), rodado((194, 180), 30)], "castanho", 0.18 * MM)
    areas = [a[0] for c, t, a in reconhecer(reduzir(img), PPP) if c == "501.5"]
    assert len(areas) == 1 and len(areas[0]) == 4
    p = np.array(areas[0])[:, :2]
    lados = np.linalg.norm(p - np.roll(p, 1, axis=0), axis=1)
    assert np.abs(lados - lado).max() < 2


def test_escada_com_falhas_nos_degraus_entre_dois_muros():
    img = np.full((120, 120, 3), PALETA["pavimento"], np.uint8)
    cv2.rectangle(img, (30, 40), (90, 47), (0, 0, 0), -1)
    cv2.rectangle(img, (30, 66), (90, 73), (0, 0, 0), -1)
    for x in (45, 55, 65, 75):
        img[48:66, x:x + 2] = 0
        img[53:56, x:x + 2] = 120  # a meio-tom, como num traço fino ampliado
        img[60:62, x:x + 2] = 120
    escadas = extrair_escadas(img, MM)
    assert len(escadas) == 1


def test_ponto_de_muro_na_quina_fica_na_quina():
    img = tela("terreno_aberto")
    passo = 3.75 * MM
    traco(img, [(200, 200 + 2.5 * passo), (200, 200), (200 + 2.5 * passo, 200)], "preto", 0.21 * MM)
    for k in (0, 1, 2):
        for p in ((200 + k * passo, 200), (200, 200 + k * passo)):
            cv2.circle(img, tuple(int(v * FINO) for v in p), int(0.3 * MM * FINO), (0, 0, 0), -1)
    r = reconhecer(reduzir(img), PPP)
    muros = [a[0] for c, _, a in r if c == "513.1"]
    assert len(muros) == 1 and min(np.hypot(p[0] - 200, p[1] - 200) for p in muros[0]) < 1.5
