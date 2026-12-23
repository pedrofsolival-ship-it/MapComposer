"""Escarpas com riscos, remates de muros e escadas, quadrados pequenos e rocha."""

import cv2
import numpy as np
import pytest
from test_simbolos import FINO, PPP, codigos, reduzir, tela, traco

from mapcomposer import omap
from mapcomposer.ajuste import Comparador
from mapcomposer.converter import reconhecer
from mapcomposer.cores import PALETA
from mapcomposer.escadas import extrair_escadas
from mapcomposer.formas import achatar
from mapcomposer.linhas import _fechar_quina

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


@pytest.mark.parametrize("volta", [-10, 25])
def test_muralha_e_muro_fecham_a_quina_como_no_mapa(volta):
    img = tela("terreno_aberto")
    centro = np.array([200.0, 200.0])
    # Os lados de fora da muralha (0,70 mm, a descer) e do muro (0,40 mm, para a direita) cruzam-se no centro.
    for x0, y0, x1, y1 in ((0, 0, 0.70 * MM, 100), (0, 0, 100, 0.40 * MM)):
        cantos = [rodado(centro + p, volta) for p in ((x0, y0), (x1, y0), (x1, y1), (x0, y1))]
        cv2.fillPoly(img, [np.round(np.array(cantos) * FINO).astype(np.int32)], (0, 0, 0))
    pequena = reduzir(img)
    r = {c: a[0] for c, _, a in reconhecer(pequena, PPP) if c in ("515", "515.9")}
    assert set(r) == {"515", "515.9"}
    tinta = np.zeros(img.shape[:2], np.uint8)
    for c, largura in (("515", 0.40), ("515.9", 0.70)):
        for p, q in zip(r[c], r[c][1:]):
            p, q = np.array(p[:2]), np.array(q[:2])
            n = np.array([p[1] - q[1], q[0] - p[0]]) / np.linalg.norm(q - p) * largura * MM / 2
            cv2.fillPoly(tinta, [np.round(np.array([p + n, q + n, q - n, p - n]) * FINO).astype(np.int32)], 255)
    x, y = (int(v * FINO) for v in centro)
    janela = np.s_[y - 12 * FINO:y + 12 * FINO, x - 12 * FINO:x + 12 * FINO]
    diferentes = (tinta[janela] > 0) != (img[janela].max(axis=2) < 100)
    assert diferentes.sum() < 22 * FINO ** 2


@pytest.mark.parametrize("graus", [0, 45, 100, 190, 300])
def test_a_ponta_de_uma_linha_desenha_se_cortada_a_direito(graus):
    a, b = np.array(rodado((180, 200), graus)), np.array(rodado((230, 200), graus))
    vazio = np.zeros((400, 400), np.float32)
    c = Comparador(np.linspace(a, b, 50), vazio, vazio > 0, MM, 0.4, False)
    y, x = np.nonzero(c.diferencas([(*a, 0), (*b, 0)]) > 0.5)
    ao_longo = (np.stack([x, y], axis=1) + c.canto - a) @ (b - a) / 50
    assert -1.5 < ao_longo.min() and ao_longo.max() < 51.5


@pytest.mark.parametrize("largura", [0.25, 0.27])
def test_muro_de_linha_media_em_ziguezague_nao_se_parte_nas_quinas(largura):
    img = tela("terreno_aberto")
    p = [(290, 90), (245, 145), (235, 137), (195, 182), (204, 192), (110, 310)]
    traco(img, p, "preto", largura * MM)
    r = [(c, a[0]) for c, _, a in reconhecer(reduzir(img), PPP) if c in MUROS]
    assert len(r) == 1 and r[0][0] in (omap.MURO_LISO, "515")  # nem partido nem com pontos nas quinas
    q = np.array(achatar(r[0][1]))
    assert all(np.linalg.norm(q - v, axis=1).min() < 0.2 * MM for v in p[1:-1])


def test_troco_curvo_e_troco_reto_de_espessuras_diferentes_tocam_se():
    curva = [(100.0, 100.0, 1), (110.0, 130.0, 0), (112.0, 140.0, 0), (112.0, 150.0, 0)]
    reta = [(113.0, 164.0, 0), (130.0, 200.0, 0)]
    a, b = _fechar_quina(curva, reta, (0.7, 0.4), MM)
    assert a[-1][:2] == b[0][:2] and a[:4] == curva and b[1:] == reta
