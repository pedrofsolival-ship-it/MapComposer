import struct

import cv2
import numpy as np
import pytest

from mapcomposer.ajuste import _traco_em_bico
from mapcomposer import ocd, omap
from mapcomposer.avaliar import comparar_areas, comparar_linhas, desenhar
from mapcomposer.converter import abrir_imagem, reconhecer
from mapcomposer.cores import PALETA
from mapcomposer.formas import achatar, regularizar

PPP = 495.3

MODELO = """<?xml version="1.0" encoding="UTF-8"?>
<map xmlns="http://openorienteering.org/apps/mapper/xml/v2" version="9">
<georeferencing scale="4000"/><barrier version="6" required="0.6.0"><symbols count="3">
<symbol type="4" id="7" code="401"/><symbol type="16" id="8" code="521"/>
<symbol type="2" id="9" code="515"/></symbols>
<parts count="1" current="0"><part name="p"><objects count="1">
<object type="0" symbol="7"><coords count="1">1 2;</coords></object>
</objects></part></parts></barrier></map>"""


def tela():
    return np.full((400, 400, 3), PALETA["area_interdita"], np.uint8)


def edificio(img, p, q):
    cv2.rectangle(img, p, q, PALETA["edificio"], -1)
    cv2.rectangle(img, p, q, (0, 0, 0), 2)  # três píxeis: 0,15 mm


def do_codigo(objetos, codigo):
    return [[achatar(a) for a in aneis] for c, _, aneis in objetos if c == codigo]


def test_edificio_atravessado_por_curva_de_nivel():
    img = tela()
    edificio(img, (100, 100), (220, 180))
    cv2.line(img, (0, 140), (399, 150), PALETA["castanho"], 5)
    r = do_codigo(reconhecer(img, PPP), "521")
    assert len(r) == 1
    c = comparar_areas([[[(100, 100), (220, 100), (220, 180), (100, 180)]]], r, (400, 400))
    # Meio píxel de desvio num edifício de 120 por 80 píxeis já dá 0,99.
    assert c["cobertura"] > 0.985 and c["precisao"] > 0.985
    assert [len(a) for a in r[0]] == [4]


def test_edificio_com_patio_conserva_o_buraco():
    img = tela()
    edificio(img, (100, 100), (260, 260))
    cv2.rectangle(img, (150, 150), (210, 210), PALETA["area_interdita"], -1)
    cv2.rectangle(img, (150, 150), (210, 210), (0, 0, 0), 3)
    r = do_codigo(reconhecer(img, PPP), "521")
    assert [len(a) for a in r] == [2]


def test_arvores_nao_dividem_o_terreno_aberto():
    img = tela()
    cv2.rectangle(img, (100, 100), (300, 118), PALETA["terreno_aberto"], -1)
    for x in (150, 200, 250):
        cv2.circle(img, (x, 109), 8, PALETA["verde"], -1)
        cv2.circle(img, (x, 109), 2, (255, 255, 255), -1)
    assert len(do_codigo(reconhecer(img, PPP), "401")) == 1


def test_muro_grosso_sim_linha_fina_nao():
    img = tela()
    cv2.polylines(img, [np.array([(50, 50), (200, 50), (200, 300)])], False, (0, 0, 0), 9)
    cv2.line(img, (300, 50), (300, 350), (0, 0, 0), 3)
    r = do_codigo(reconhecer(img, PPP), "515")
    assert len(r) == 1
    c = comparar_linhas([[[(50, 50), (200, 50), (200, 300)]]], r, (400, 400), 4)
    assert c["cobertura"] > 0.97 and c["precisao"] > 0.97


def test_cruzamento_de_muros_da_duas_linhas():
    img = tela()
    cv2.line(img, (50, 200), (350, 200), (0, 0, 0), 9)
    cv2.line(img, (200, 50), (200, 350), (0, 0, 0), 9)
    assert len(do_codigo(reconhecer(img, PPP), "515")) == 2


def test_imagem_sem_cores_conhecidas_e_recusada():
    with pytest.raises(ValueError, match="paleta"):
        reconhecer(np.full((50, 50, 3), (90, 10, 200), np.uint8), PPP)


def test_transparencia_passa_a_branco(tmp_path):
    cv2.imwrite(str(tmp_path / "a.png"), np.zeros((5, 5, 4), np.uint8))
    assert (abrir_imagem(tmp_path / "a.png") == 255).all()


def test_omap_ida_e_volta(tmp_path):
    modelo, destino = tmp_path / "m.omap", tmp_path / "d.omap"
    modelo.write_text(MODELO, encoding="utf-8")
    fora = [(0, 0), (254, 0), (254, 254)]
    dentro = [(200, 50), (230, 50), (230, 80)]
    omap.escrever(modelo, destino, [("521", "area", [fora, dentro]),
                                    ("515", "linha", [[(0, 0), (127, 0)]])], 254, 4000)
    lidos = omap.ler(destino)
    assert [c for c, _ in lidos] == ["521", "515"]
    assert lidos[0][1][0] == [(0, 0, 0), (25400, 0, 0), (25400, 25400, 0), (0, 0, 0)]
    assert len(lidos[0][1]) == 2
    assert lidos[1][1] == [[(0, 0, 0), (12700, 0, 0)]]
    with pytest.raises(ValueError, match="999"):
        omap.escrever(modelo, destino, [("999", "area", [fora])], 254, 4000)
    with pytest.raises(ValueError, match="escala"):
        omap.escrever(modelo, destino, [], 254, 10000)


def test_coordenadas_locais_com_o_nome_atual(tmp_path):
    modelo = tmp_path / "modelo.omap"
    modelo.write_text(MODELO.replace('<georeferencing scale="4000"/>',
                                     '<georeferencing scale="4000"><projected_crs id="Local coordinates"/></georeferencing>'))
    omap.escrever(modelo, tmp_path / "s.omap", [("401", "area", [[(0, 0), (90, 0), (90, 90)]])], PPP, 4000)
    texto = (tmp_path / "s.omap").read_text(encoding="utf-8")
    assert 'projected_crs id="Local"' in texto and "Local coordinates" not in texto


def test_ocd_recusa_outros_ficheiros(tmp_path):
    f = tmp_path / "x.ocd"
    f.write_bytes(struct.pack("<HBBH", 0x0CAD, 0, 0, 9) + bytes(60))
    with pytest.raises(ValueError, match="versão 9"):
        ocd.ler(f)


@pytest.mark.parametrize("centros", [(150, 220), (108, 293)])  # a meio e a tapar as pontas
def test_arvores_nao_recortam_o_canteiro(centros):
    img = np.full((400, 400, 3), PALETA["pavimento"], np.uint8)
    canteiro = [(100, 100), (300, 100), (300, 114), (100, 114)]
    cv2.fillPoly(img, [np.array(canteiro)], PALETA["terreno_aberto"])
    cv2.polylines(img, [np.array(canteiro)], True, (0, 0, 0), 2)
    for x in centros:
        cv2.circle(img, (x, 107), 9, PALETA["verde"], -1)
        cv2.circle(img, (x, 107), 2, (255, 255, 255), -1)
    r = do_codigo(reconhecer(img, PPP), "401")
    assert len(r) == 1
    # A margem obtida nunca se afasta mais de 2,3 píxeis (0,12 mm) da verdadeira.
    contorno = np.array(canteiro, np.float32)
    tela_r = next(desenhar(r, (400, 400))).astype(np.uint8)
    margem = cv2.findContours(tela_r, cv2.RETR_EXTERNAL, cv2.CHAIN_APPROX_NONE)[0][0]
    desvios = [abs(cv2.pointPolygonTest(contorno, tuple(map(float, p[0])), True)) for p in margem]
    assert max(desvios) <= 2.3


def test_simbolo_preto_na_margem_nao_recorta_o_terreno():
    img = tela()
    cv2.rectangle(img, (100, 100), (250, 250), PALETA["terreno_aberto"], -1)
    cv2.line(img, (100, 90), (100, 260), (0, 0, 0), 9)
    sem = do_codigo(reconhecer(img, PPP), "401")
    cv2.circle(img, (105, 180), 6, (0, 0, 0), -1)
    com = do_codigo(reconhecer(img, PPP), "401")
    assert [len(a) for a in com[0]] == [len(a) for a in sem[0]] == [4]
    c = comparar_areas(sem, com, (400, 400))
    assert c["cobertura"] > 0.99 and c["precisao"] > 0.99


def test_curva_de_nivel_a_cruzar_a_margem_nao_deixa_ruido():
    img = np.full((800, 800, 3), PALETA["area_interdita"], np.uint8)
    canto = np.array([(200, 150), (600, 230), (560, 430), (160, 350)])
    cv2.fillPoly(img, [canto], PALETA["edificio"])
    cv2.polylines(img, [np.array([(100, 120), (300, 200), (330, 380), (500, 460)])], False,
                  PALETA["castanho"], 5, cv2.LINE_AA)
    cv2.polylines(img, [canto], True, (0, 0, 0), 3, cv2.LINE_AA)
    r = do_codigo(reconhecer(img, PPP), "521")
    assert [len(a) for a in r[0]] == [4]
    for p in canto:
        assert min(np.hypot(*(np.array(q) - p)) for q in r[0][0]) < 3  # 0,15 mm


def contorno_denso(poligono, passo=0.7):
    p = np.array(poligono, float)
    return np.vstack([a + (b - a) * np.arange(0, 1, passo / np.linalg.norm(b - a))[:, None]
                      for a, b in zip(p, np.roll(p, -1, axis=0))])


def test_quinas_comidas_voltam_a_ser_vivas():
    # Um L com todas as quinas cortadas em 2 píxeis.
    vivo = np.array([(0, 0), (120, 0), (120, 50), (60, 50), (60, 110), (0, 110)], float)
    cortado = []
    for antes, p, depois in zip(np.roll(vivo, 1, axis=0), vivo, np.roll(vivo, -1, axis=0)):
        for q in (antes, depois):
            cortado.append(p + 2 * (q - p) / np.linalg.norm(q - p))
    r = regularizar(contorno_denso(cortado), PPP / 25.4, esquadria=True)
    assert len(r) == 6 and not any(m for _, _, m in r)
    for canto in vivo:
        assert min(np.hypot(x - canto[0], y - canto[1]) for x, y, _ in r) < 0.5


def test_saliencia_num_lado_reto_desaparece():
    lado = [(0, 0), (90, 0), (92, 2), (98, 2), (100, 0), (200, 0), (200, 150), (0, 100)]
    r = regularizar(contorno_denso(lado), PPP / 25.4)
    assert len(r) == 4
    # Um recorte verdadeiro, com 6 píxeis (0,3 mm), tem de ficar.
    lado[1:5] = [(80, 0), (80, 6), (110, 6), (110, 0)]
    assert len(regularizar(contorno_denso(lado), PPP / 25.4)) == 8


def test_circulo_fica_curvo():
    t = np.linspace(0, 2 * np.pi, 400, endpoint=False)
    r = regularizar(np.column_stack([30 * np.cos(t), 30 * np.sin(t)]), PPP / 25.4, esquadria=True)
    assert sum(m for _, _, m in r) >= 4
    raios = [np.hypot(x, y) for x, y in achatar(r)]
    assert min(raios) > 29 and max(raios) < 31


def test_canto_arredondado_de_um_muro_fica_curvo():
    t = np.linspace(-np.pi / 2, 0, 60)
    arco = np.column_stack([100 + 30 * np.cos(t), 30 + 30 * np.sin(t)])
    linha = np.vstack([np.column_stack([np.arange(0, 100), np.zeros(100)]), arco,
                       np.column_stack([np.full(100, 130), np.arange(30, 130)])])
    r = regularizar(linha, PPP / 25.4, fechado=False)
    assert any(m for _, _, m in r)
    assert max(np.linalg.norm(linha - p, axis=1).min() for p in achatar(r)) < 1.5


def test_curva_gravada_e_lida(tmp_path):
    modelo, destino = tmp_path / "m.omap", tmp_path / "d.omap"
    modelo.write_text(MODELO, encoding="utf-8")
    gota = [(0, 0, 0), (100, 0, 1), (150, 50, 0), (50, 100, 0)]  # a curva fecha o anel
    omap.escrever(modelo, destino, [("521", "area", [gota])], 25400, 4000)
    assert omap.ler(destino) == [("521", [gota + [(0, 0, 0)]])]


def bloco(img, centro, medidas, angulo):
    cv2.fillPoly(img, [cv2.boxPoints((centro, medidas, angulo)).round().astype(np.int32)], (0, 0, 0))


def test_blocos_pretos_dentro_da_cobertura_sao_pilares():
    img = tela()
    cv2.rectangle(img, (50, 50), (350, 250), PALETA["cobertura"], -1)
    cv2.rectangle(img, (50, 50), (350, 250), (0, 0, 0), 1)  # contorno real: 0,07 mm
    bloco(img, (120, 120), (10, 10), 30)
    cv2.circle(img, (160, 180), 5, (0, 0, 0), -1)  # redondo: não é um pilar
    bloco(img, (200, 250), (10, 10), 0)  # assente no contorno
    bloco(img, (250, 120), (24, 7), 40)
    bloco(img, (200, 320), (24, 7), 40)  # fora da cobertura: continua a ser muro
    r = reconhecer(img, PPP)
    quadrados = sorted(aneis[0][0] for c, _, aneis in r if c == "522.1")
    assert len(quadrados) == 2
    assert np.hypot(quadrados[0][0] - 120, quadrados[0][1] - 120) < 1
    assert abs(np.degrees(quadrados[0][2]) - 30) < 8
    (alongado,) = do_codigo(r, "522.2")
    assert 21 < np.linalg.norm(np.subtract(*alongado[0])) < 28
    (muro,) = do_codigo(r, "515")
    assert all(y > 300 for _, y in muro[0])


def test_muro_encostado_a_um_edificio_sob_cobertura_continua_muro():
    img = tela()
    cv2.rectangle(img, (50, 50), (350, 350), PALETA["cobertura"], -1)
    edificio(img, (100, 100), (200, 200))
    cv2.line(img, (200, 150), (228, 150), (0, 0, 0), 8)
    r = reconhecer(img, PPP)
    assert not do_codigo(r, "522.2") and len(do_codigo(r, "515")) == 1


def test_pilares_gravados(tmp_path):
    modelo, destino = tmp_path / "m.omap", tmp_path / "d.omap"
    modelo.write_text(MODELO.replace('count="3"', 'count="4"').replace(
        "</symbols>", '<symbol type="1" id="10" code="522.1"/></symbols>'), encoding="utf-8")
    omap.escrever(modelo, destino, [("522.1", "ponto", [[(10, 20, 0.5)]]),
                                    ("522.2", "linha", [[(0, 0), (30, 0)]])], 25400, 4000)
    assert omap.ler(destino) == [("522.1", [[(10, 20, 0)]]), ("522.2", [[(0, 0, 0), (30, 0, 0)]])]
    assert 'symbols count="5"' in destino.read_text(encoding="utf-8")


def test_canto_cortado_sob_uma_curva_de_nivel_fica_vivo():
    """Uma curva de nível junto à quina deixa um troço curto que a corta."""
    canto = np.array([(100, 180), (330, 60), (400, 200), (230, 300), (190, 300)])
    img = np.full((400, 500, 3), PALETA["area_interdita"], np.uint8)
    cv2.fillPoly(img, [canto], PALETA["edificio"])
    cv2.line(img, (104, 100), (170, 300), PALETA["castanho"], 5, cv2.LINE_AA)
    cv2.polylines(img, [canto], True, (0, 0, 0), 3, cv2.LINE_AA)
    (r,) = do_codigo(reconhecer(img, PPP), "521")
    for p in canto[:3]:
        assert min(np.hypot(q[0] - p[0], q[1] - p[1]) for q in r[0]) < 3


def muro(img, pontos):
    pontos = np.array(pontos, float)
    for a, b in zip(pontos, pontos[1:]):
        for poligono in _traco_em_bico(a, b, 2 * b - a, 7.8)[:1]:
            cv2.fillPoly(img, [np.round(poligono * 16).astype(np.int32)], (0, 0, 0), cv2.LINE_AA, 4)
    for a, p, b in zip(pontos, pontos[1:], pontos[2:]):
        for poligono in _traco_em_bico(a, p, b, 7.8):
            cv2.fillPoly(img, [np.round(poligono * 16).astype(np.int32)], (0, 0, 0), cv2.LINE_AA, 4)


def test_cantos_e_degraus_de_um_muro_ficam_retos():
    pontos = [(60, 40), (90, 200), (200, 160), (192, 142), (300, 100), (330, 180)]
    img = tela()
    muro(img, pontos)
    (r,) = [aneis for c, _, aneis in reconhecer(img, PPP) if c == "515"]
    assert not any(q[2] for q in r[0])
    assert len(r[0]) == len(pontos)
    for p in pontos[1:-1]:
        assert min(np.hypot(q[0] - p[0], q[1] - p[1]) for q in r[0]) < 1.5


def test_muro_arredondado_na_imagem_continua_curvo():
    img = tela()
    cv2.ellipse(img, (200, 200), (40, 40), 0, 0, 90, (0, 0, 0), 8, cv2.LINE_AA)
    cv2.line(img, (240, 200), (240, 80), (0, 0, 0), 8, cv2.LINE_AA)
    cv2.line(img, (200, 240), (80, 240), (0, 0, 0), 8, cv2.LINE_AA)
    (r,) = [aneis for c, _, aneis in reconhecer(img, PPP) if c == "515"]
    assert any(q[2] for q in r[0])
    assert max(abs(np.hypot(x - 200, y - 200) - 40) for x, y in achatar(r[0]) if x > 202 and y > 202) < 2


def test_pilar_alongado_segue_a_posicao_da_imagem():
    grande = np.full((1600, 1600), 255, np.uint8)  # desenhado a 8x para ter meios-tons
    centro, medidas, angulo = (101.3, 98.7), (28.8, 7.8), -37.6
    cantos = (cv2.boxPoints((centro, medidas, angulo)) + 0.5) * 8 - 0.5
    cv2.fillPoly(grande, [cantos.round().astype(np.int32)], 0)
    luz = cv2.resize(grande, (200, 200), interpolation=cv2.INTER_AREA)[:, :, None] / 255
    img = (np.array(PALETA["cobertura"]) * luz).round().astype(np.uint8)
    (r,) = [aneis for c, _, aneis in reconhecer(img, PPP) if c == "522.2"]
    p, q = (np.array(v[:2]) for v in r[0])
    assert np.hypot(*((p + q) / 2 - centro)) < 0.15
    assert abs(np.hypot(*(q - p)) - 28.8) < 0.3
    d = np.degrees(np.arctan2(*(q - p)[::-1]))
    assert abs((d - angulo + 90) % 180 - 90) < 0.4


def test_recorte_estreito_num_edificio_fica_exato():
    """Um recorte com lados de 0,25 a 0,75 mm, como nos edifícios do mapa."""
    forma = np.array([(141.0, 47.7), (51.6, 195.0), (54.3, 198.7), (66.4, 190.6), (71.3, 198.1),
                      (60.2, 207.6), (87.0, 250.0), (240.0, 250.0)])
    grande = np.full((2400, 2400, 3), PALETA["cobertura"], np.uint8)  # 8x, para ter meios-tons
    cantos = ((forma + 0.5) * 8 - 0.5).round().astype(np.int32)
    cv2.fillPoly(grande, [cantos], PALETA["edificio"])
    for a, p, b in zip(np.roll(cantos, 1, axis=0), cantos, np.roll(cantos, -1, axis=0)):
        for poligono in _traco_em_bico(a, p, b, 2.73 * 8):
            cv2.fillPoly(grande, [poligono.round().astype(np.int32)], (0, 0, 0))
    img = cv2.resize(grande, (300, 300), interpolation=cv2.INTER_AREA)
    (r,) = do_codigo(reconhecer(img, PPP), "521")
    assert len(r[0]) == len(forma)
    for p in forma:
        assert min(np.hypot(q[0] - p[0], q[1] - p[1]) for q in r[0]) < 1.5


def test_cobertura_continua_por_baixo_dos_pilares():
    img = tela()
    cv2.rectangle(img, (50, 50), (350, 250), PALETA["cobertura"], -1)
    cv2.rectangle(img, (50, 50), (350, 250), (0, 0, 0), 2)
    bloco(img, (250, 120), (24, 7), 40)
    (r,) = do_codigo(reconhecer(img, PPP), "522")
    assert len(r) == 1 and len(r[0]) == 4
