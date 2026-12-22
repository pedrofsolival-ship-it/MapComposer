import struct

import cv2
import numpy as np
import pytest

from mapcomposer import ocd, omap
from mapcomposer.avaliar import comparar_areas, comparar_linhas, desenhar
from mapcomposer.converter import abrir_imagem, reconhecer
from mapcomposer.cores import PALETA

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
    cv2.rectangle(img, p, q, (0, 0, 0), 3)


def do_codigo(objetos, codigo):
    return [aneis for c, _, aneis in objetos if c == codigo]


def test_edificio_atravessado_por_curva_de_nivel():
    img = tela()
    edificio(img, (100, 100), (220, 180))
    cv2.line(img, (0, 140), (399, 150), PALETA["castanho"], 5)
    r = do_codigo(reconhecer(img, PPP), "521")
    assert len(r) == 1
    c = comparar_areas([[[(100, 100), (220, 100), (220, 180), (100, 180)]]], r, (400, 400))
    # O contorno desenhado ocupa parte da área, daí a margem na cobertura.
    assert c["cobertura"] > 0.92 and c["precisao"] > 0.99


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
    assert lidos[0][1][0] == [(0, 0), (25400, 0), (25400, 25400), (0, 0)]
    assert len(lidos[0][1]) == 2
    assert lidos[1][1] == [[(0, 0), (12700, 0)]]
    with pytest.raises(ValueError, match="999"):
        omap.escrever(modelo, destino, [("999", "area", [fora])], 254, 4000)
    with pytest.raises(ValueError, match="escala"):
        omap.escrever(modelo, destino, [], 254, 10000)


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
    c = comparar_areas(sem, com, (400, 400))
    assert c["cobertura"] > 0.998 and c["precisao"] > 0.998
