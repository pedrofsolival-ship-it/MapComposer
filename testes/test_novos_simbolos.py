"""Água, rocha, blocos, elevações, vegetação tapada, tramas de pontos e pontos de muro."""

import cv2
import numpy as np
from test_simbolos import FINO, PPP, codigos, reduzir, tela, traco

from mapcomposer.converter import reconhecer
from mapcomposer.cores import INDICE, PALETA, absorver_orlas
from mapcomposer.encaixe import procurar_agua, procurar_vegetacao

MM = PPP / 25.4


def disco(img, x, y, raio_mm, cor):
    cv2.circle(img, (int(x * FINO), int(y * FINO)), int(raio_mm * MM * FINO), PALETA[cor], -1)


def contorno(img, pontos, largura):
    for a, b in zip(pontos, pontos[1:]):
        traco(img, [a, b], "preto", largura)


def bloco(img, x, y, giro, escala=1.0):
    p = np.array([(0.150, 0.452), (0.150, -0.508), (-0.299, 0.055)]) * MM * escala
    c, s = np.cos(giro), np.sin(giro)
    p = p @ np.array([[c, s], [-s, c]]) + (x, y)
    cv2.fillPoly(img, [np.round(p * FINO).astype(np.int32)], (0, 0, 0))


def arbusto(img, x, y):
    disco(img, x, y, 0.36, "verde")
    disco(img, x, y, 0.09, "branco")


def do_codigo(objetos, codigo):
    return [a[0][0] for c, _, a in objetos if c == codigo]


def test_agua_dominante_e_linha_de_norte_por_cima():
    img = tela()
    img[200 * FINO:] = PALETA["azul_agua"]
    traco(img, [(150, 0), (150, 399)], "azul", 3.5)
    traco(img, [(0, 200), (399, 200)], "preto", 7.8)
    r = reconhecer(reduzir(img), PPP)
    assert codigos(r).count("301.3") == 1 and codigos(r).count("601.5") == 1
    assert "306" not in codigos(r)  # a transição entre a água e o muro não é uma linha de água


def test_blocos_na_rocha_nua():
    img = tela("cinzento_35")
    postos = [(80, 80, 0.3, 1), (200, 90, 2.0, 1), (300, 200, 4.0, 1.2), (120, 260, 5.5, 1.2)]
    for x, y, giro, escala in postos:
        bloco(img, x, y, giro, escala)
    r = reconhecer(reduzir(img), PPP)
    assert "214" in codigos(r) and "522.3" not in codigos(r)
    for x, y, giro, escala in postos:
        perto = [p for p in do_codigo(r, "208.1" if escala == 1 else "208.2") if np.hypot(p[0] - x, p[1] - y) < 2]
        assert len(perto) == 1
        assert abs(np.angle(np.exp(1j * (perto[0][2] - giro)))) < 0.2


def test_blocos_que_se_tocam_ficam_separados():
    img = tela("cinzento_35")
    bloco(img, 200, 200, 0)
    bloco(img, 209, 211, np.pi / 2)
    r = codigos(reconhecer(reduzir(img), PPP))
    assert r.count("208.1") + r.count("208.2") == 2


def test_pequena_elevacao_sobre_uma_curva_de_nivel():
    img = tela("terreno_aberto")
    traco(img, [(20, 190), (380, 210)], "castanho", 2.9)
    disco(img, 200, 200, 0.375, "castanho")
    r = reconhecer(reduzir(img), PPP)
    (x, y, *_), = do_codigo(r, "109")
    assert np.hypot(x - 200, y - 200) < 1.5
    assert sum(c in ("101", "102", "103") for c in codigos(r)) == 1  # a curva não se interrompe


def test_asterisco_de_agua_sob_uma_linha_de_norte():
    img = tela("terreno_aberto", 200)
    for t in np.radians(-90 + 72 * np.arange(5)):
        traco(img, [(100, 100), (100 + 11.7 * np.cos(t), 100 + 11.7 * np.sin(t))], "azul", 4.9)
    traco(img, [(105, 0), (105, 199)], "azul", 3.5)
    (x, y, _), = procurar_agua(reduzir(img), MM)
    assert np.hypot(x - 100, y - 100) < 2


def test_faixa_de_agua_nao_da_asteriscos():
    img = tela("pavimento", 200)
    traco(img, [(20, 60), (180, 120)], "azul", 20)
    assert not procurar_agua(reduzir(img), MM)


def test_arbusto_atravessado_por_uma_curva_e_mancha_verde_com_cantos():
    img = tela("terreno_aberto")
    arbusto(img, 100, 200)
    traco(img, [(100, 20), (100, 380)], "castanho", 3.5)
    cv2.rectangle(img, (290 * FINO, 190 * FINO), (306 * FINO, 201 * FINO), PALETA["verde"], -1)
    traco(img, [(200, 203), (380, 203)], "preto", 3)
    achados = [a for a in procurar_vegetacao(reduzir(img), MM) if a[0] == "418"]
    assert len(achados) == 1 and np.hypot(achados[0][1] - 100, achados[0][2] - 200) < 2


def test_lascas_entre_uma_curva_e_o_contorno_sao_do_edificio():
    c = np.full((80, 80), INDICE["pavimento"], np.uint8)
    c[:, :50] = INDICE["edificio"]
    c[:, 50:53] = INDICE["preto"]
    c[:, 43:47] = INDICE["castanho"]
    c[30:38, 47:50] = INDICE["pavimento"]
    assert (absorver_orlas(c)[30:38, 47:50] == INDICE["edificio"]).all()
    # Do lado de fora do contorno continua a ser pavimento.
    assert (absorver_orlas(c)[:, 53:] == INDICE["pavimento"]).all()


def test_um_engrossamento_isolado_nao_enche_o_muro_de_pontos():
    img = tela()
    traco(img, [(20, 200), (380, 200)], "preto", 3.9)
    disco(img, 120, 200, 0.25, "preto")
    r = codigos(reconhecer(reduzir(img), PPP))
    assert "513.1" not in r and "513.2" not in r and "513.7" in r


def test_espelho_de_agua_estreito_e_uma_area():
    img = tela()
    traco(img, [(60, 200), (340, 260)], "preto", 22)
    traco(img, [(64, 200.8), (336, 259.2)], "azul", 15)
    assert codigos(reconhecer(reduzir(img), PPP)).count("301.1") == 1


def test_fila_de_pontos_redondos_nao_sao_blocos():
    img = tela()
    for k in range(8):
        disco(img, 100 + 0.37 * k, 60 + 18.3 * k, 0.24, "preto")
    r = codigos(reconhecer(reduzir(img), PPP))
    assert r.count("204.9") == 8 and "208.1" not in r and "208.2" not in r


def test_muro_com_riscos_perpendiculares_e_uma_escarpa():
    img = tela()
    traco(img, [(20, 200), (356, 200)], "preto", 9.7)
    for k in range(24):
        x = 20 + (0.18 + 0.75 * k) * MM * 0.98
        traco(img, [(x, 200), (x, 200 + 0.75 * MM)], "preto", 3.5)
    r = reconhecer(reduzir(img), PPP)
    escarpas = [a[0] for c, _, a in r if c == "201"]
    assert len(escarpas) == 1 and "515" not in codigos(r) and "501.1" not in codigos(r)
    # Os riscos do símbolo ficam à direita do sentido da linha: aqui, para baixo.
    assert escarpas[0][-1][0] > escarpas[0][0][0]


def test_dois_riscos_nao_fazem_uma_escarpa():
    img = tela()
    traco(img, [(20, 200), (380, 200)], "preto", 7.8)
    for x in (100, 115):
        traco(img, [(x, 200), (x, 214)], "preto", 3.5)
    r = codigos(reconhecer(reduzir(img), PPP))
    assert "201" not in r and "515" in r


def test_fachada_com_pequenos_degraus_nao_sai_inclinada():
    """Ressaltos de 0,17 mm numa parede com 10 graus de inclinação."""
    u, v = np.array([np.cos(np.radians(80)), np.sin(np.radians(80))]), np.array([np.sin(np.radians(80)), -np.cos(np.radians(80))])
    perfil, r = [(20, 0), (80, 0), (80, 4), (140, 4), (140, 0), (200, 0), (200, 4), (270, 4), (270, 150), (20, 150)], []
    for s, d in perfil:
        r.append(np.array([110, 30]) + u * s + v * d)
    img = tela()
    p = np.round(np.array(r) * FINO).astype(np.int32)
    cv2.fillPoly(img, [p], PALETA["edificio"])
    cv2.polylines(img, [p], True, PALETA["preto"], int(0.14 * MM * FINO))
    edificio = [a for c, _, a in reconhecer(reduzir(img), PPP) if c == "521"]
    assert len(edificio) == 1
    vertices = np.array([q[:2] for q in edificio[0][0]])
    # Cada quina do perfil tem um vértice por perto.
    assert max(np.linalg.norm(vertices - q, axis=1).min() for q in r) < 1.5


def test_riscas_roxas_cruzadas_sao_uma_zona_proibida():
    img = tela("terreno_aberto_irregular")
    traco(img, [(20, 240), (380, 190)], "castanho", 3.5)
    y, x = np.mgrid[:400 * FINO, :400 * FINO] / FINO
    passo = 1.25 * PPP / 25.4
    zona = (x > 60) & (x < 340) & (y > 80) & (y < 320)
    for giro in (1, -1):
        risca = np.abs(((x + giro * y) / 2 ** 0.5) % passo - passo / 2) < 0.1 * PPP / 25.4
        img[risca & zona] = PALETA["roxo_escuro"]
    objetos = reconhecer(reduzir(img), PPP)
    zonas = [aneis for c, _, aneis in objetos if c == "709"]
    assert len(zonas) == 1
    contorno = np.array([p[:2] for p in zonas[0][0]], np.float32)
    assert 0.85 < cv2.contourArea(contorno) / (280 * 240) < 1.05
    # O terreno e a curva de nível por baixo ficam inteiros, sem restos roxos.
    assert "714" not in codigos(objetos)
    assert len(do_codigo(objetos, "403")) == 1
    assert sum(c in ("101", "102", "103") for c in codigos(objetos)) == 1


def test_area_roxa_clara_com_contorno_escuro_nao_e_uma_trama():
    img = tela()
    cantos = [(100, 100), (300, 120), (290, 170), (95, 150), (100, 100)]
    cv2.fillPoly(img, [np.array(cantos) * FINO], PALETA["roxo"])
    traco(img, cantos, "roxo_escuro", 2.0)
    objetos = reconhecer(reduzir(img), PPP)
    assert "709" not in codigos(objetos)
    assert "714" in codigos(objetos)


def test_sebe_estreita_e_uma_linha_e_a_arvore_ao_lado_mantem_se():
    img = tela("terreno_aberto")
    traco(img, [(80, 300), (80, 120), (260, 120)], "verde", 5.2)
    for raio, cor in ((8.8, "verde"), (2.5, "branco")):
        cv2.circle(img, (300 * FINO, 260 * FINO), int(raio * FINO), PALETA[cor], -1)
    objetos = reconhecer(reduzir(img), PPP)
    sebes = [a[0] for c, _, a in objetos if c == "410.1"]
    assert sum(np.linalg.norm(np.diff([p[:2] for p in s], axis=0), axis=1).sum() for s in sebes) > 330
    assert codigos(objetos).count("418") == 1
    assert len(do_codigo(objetos, "401")) == 1


def test_x_verde_nao_e_um_par_de_sebes():
    img = tela("terreno_aberto_irregular")
    a = 0.512 * PPP / 25.4
    for cor, largura in (("branco", 7.0), ("verde", 4.0)):
        for s in (1, -1):
            traco(img, [(200 - a, 200 - s * a), (200 + a, 200 + s * a)], cor, largura)
    vistos = codigos(reconhecer(reduzir(img), PPP))
    assert vistos.count("419") == 1
    assert "410.1" not in vistos


def test_caminho_tracejado_sobre_terreno_aberto_nao_fica_continuo():
    img = tela("terreno_aberto")
    for i in range(7):  # traços de 1,5 mm com intervalos de 0,4 mm
        x = 45 + i * 1.9 * PPP / 25.4
        traco(img, [(x, 200), (x + 1.3 * PPP / 25.4, 200)], "preto", 4.1)
    vistos = codigos(reconhecer(reduzir(img), PPP))
    assert vistos.count("506") == 1
    assert "513.7" not in vistos and "515" not in vistos


def test_pequena_cobertura_dividida_pela_fachada_e_um_retangulo():
    img = tela("pavimento")
    cv2.rectangle(img, (100 * FINO, 100 * FINO), (260 * FINO, 300 * FINO), PALETA["edificio"], -1)
    contorno(img, [(100, 100), (260, 100), (260, 300), (100, 300), (100, 100)], 2.7)
    cv2.rectangle(img, (248 * FINO, 200 * FINO), (260 * FINO, 210 * FINO), PALETA["cobertura"], -1)
    contorno(img, [(260, 200), (248, 200), (248, 210), (260, 210), (260, 200)], 2.4)
    traco(img, [(254, 200), (254, 210)], "preto", 2.4)
    pequenas = [np.array([p[:2] for p in a[0]]) for c, _, a in reconhecer(reduzir(img), PPP) if c == "522"]
    assert len(pequenas) == 1
    assert np.abs(pequenas[0].min(0) - (248, 200)).max() < 1.5
    assert np.abs(pequenas[0].max(0) - (260, 210)).max() < 1.5


def test_traco_curto_entre_dois_edificios_fica_desenhado():
    img = tela("pavimento")
    for y0, y1 in ((80, 190), (199, 300)):
        cv2.rectangle(img, (100 * FINO, y0 * FINO), (260 * FINO, y1 * FINO), PALETA["edificio"], -1)
    cv2.rectangle(img, (100 * FINO, 190 * FINO), (260 * FINO, 199 * FINO), PALETA["area_interdita"], -1)
    for y0, y1 in ((80, 190), (199, 300)):
        contorno(img, [(100, y0), (260, y0), (260, y1), (100, y1), (100, y0)], 2.7)
    traco(img, [(260, 185), (260, 204)], "preto", 2.7)
    traco(img, [(266, 40), (266, 360)], "preto", 2)  # o passeio ao lado não faz dele um risco
    curtos = [np.array([p[:2] for p in a[0]]) for c, t, a in reconhecer(reduzir(img), PPP) if c == "501.1" and t == "linha"]
    assert any(np.abs(p[:, 0] - 260).max() < 1.5 and abs(np.ptp(p[:, 1]) - 9) < 2 for p in curtos)
