"""Muralhas, torres, pântanos, passagens a dois níveis, sulcos, taludes, tanques e pedras."""

import cv2
import numpy as np
from test_simbolos import FINO, PPP, codigos, reduzir, tela, traco

from mapcomposer import omap
from mapcomposer.converter import reconhecer
from mapcomposer.cores import PALETA
from mapcomposer.formas import achatar

MM = PPP / 25.4


def comprimento(linha):
    return np.linalg.norm(np.diff(np.array(achatar(linha)), axis=0), axis=1).sum()


def poligono(img, pontos, cor):
    cv2.fillPoly(img, [np.round(np.array(pontos) * FINO).astype(np.int32)], cor)


def test_muralha_espessa_distingue_se_do_muro():
    img = tela("terreno_aberto")
    traco(img, [(40, 100), (360, 100)], "preto", 0.70 * MM)
    traco(img, [(40, 250), (360, 250)], "preto", 0.40 * MM)
    r = codigos(reconhecer(reduzir(img), PPP))
    assert r.count(omap.MURALHA) == 1 and r.count("515") == 1


def test_torre_redonda_e_uma_circunferencia_fechada():
    img = tela("terreno_aberto")
    cv2.circle(img, (200 * FINO, 200 * FINO), int(0.7 * MM * FINO), (0, 0, 0), int(0.38 * MM * FINO))
    muros = [a[0] for c, t, a in reconhecer(reduzir(img), PPP) if t == "linha"]
    assert len(muros) == 1
    d = np.linalg.norm(np.array(achatar(muros[0])) - (200, 200), axis=1)
    assert np.abs(d - 0.7 * MM).max() < 1 and muros[0][0][:2] == muros[0][-1][:2]


def test_pantano_e_uma_area():
    img = tela("terreno_aberto")
    for k in range(12):
        traco(img, [(150, 150 + 0.38 * MM * k), (260, 150 + 0.38 * MM * k)], "azul", 0.12 * MM)
    r = codigos(reconhecer(reduzir(img), PPP))
    assert r.count("308") == 1 and "306" not in r and "305" not in r


def test_sulco_de_pontos_castanhos_e_uma_linha():
    img = tela("terreno_aberto")
    for k in range(9):
        cv2.circle(img, (int((100 + 0.6 * MM * k) * FINO), 200 * FINO), int(0.185 * MM * FINO), PALETA["castanho"], -1)
    r = reconhecer(reduzir(img), PPP)
    assert codigos(r).count("108") == 1 and not {"101", "102", "103", "109"} & set(codigos(r))


def test_passagem_inferior_com_riscas_e_bordos_pontilhados():
    img = tela("pavimento")
    passo = 0.71 * MM
    for k in range(9):
        x = 100 + passo * k
        poligono(img, [(x, 180), (x + 0.36 * MM, 180), (x + 0.36 * MM + 20, 220), (x + 20, 220)], (255, 255, 255))
    for k in range(18):
        for y in (175, 225):
            x, m = 100 + 0.5 * MM * k, 0.125 * MM
            poligono(img, [(x - m, y - m), (x + m, y - m), (x + m, y + m), (x - m, y + m)], (0, 0, 0))
    r = reconhecer(reduzir(img), PPP)
    assert codigos(r).count("512.2") == 2
    faixas = [c for c in codigos(r) if c.startswith(omap.PASSAGEM)]
    assert len(faixas) == 1
    graus = 5 * int(faixas[0][len(omap.PASSAGEM):])
    assert abs(graus - np.degrees(np.arctan2(40, 20))) <= 5


def test_simbolo_da_passagem_e_criado_uma_so_vez(tmp_path):
    import xml.etree.ElementTree as ET
    modelo = tmp_path / "m.omap"
    modelo.write_text("""<?xml version="1.0" encoding="UTF-8"?>
<map xmlns="http://openorienteering.org/apps/mapper/xml/v2" version="9"><georeferencing scale="4000"/>
<colors count="1"><color priority="5" name="White for railway"/></colors>
<barrier version="6" required="0.6.0"><symbols count="1"><symbol type="4" id="7" code="709"><area_symbol patterns="2">
<pattern type="1" angle="0.7"/><pattern type="1" angle="2.3"/></area_symbol></symbol></symbols>
<parts count="1" current="0"><part name="p"><objects count="0"></objects></part></parts></barrier></map>""")
    quadrado = [[(10, 10, 0), (60, 10, 0), (60, 60, 0), (10, 60, 0)]]
    codigo = omap.codigo_da_passagem(63)
    omap.escrever(modelo, tmp_path / "s.omap", [(codigo, "area", quadrado)] * 2, PPP, 4000)
    novos = [s for s in ET.parse(tmp_path / "s.omap").iter() if s.tag.endswith("symbol") and s.get("code") == codigo]
    assert len(novos) == 1
    riscas = [p for p in novos[0].iter() if p.tag.endswith("pattern")]
    assert len(riscas) == 1 and riscas[0].get("color") == "5"


def test_talude_com_os_riscos_e_um_so_objeto():
    img = tela("terreno_aberto")
    traco(img, [(80, 200), (320, 200)], "castanho", 0.27 * MM)
    for k in range(15):
        x = 80 + 0.4 * MM + 0.75 * MM * k
        traco(img, [(x, 200), (x, 200 + 0.75 * MM)], "castanho", 0.21 * MM)
    r = reconhecer(reduzir(img), PPP)
    (linha,), = [a for c, _, a in r if c == "104"]
    assert linha[0][0] < linha[-1][0]  # os riscos ficam à direita de quem segue a linha
    assert abs(comprimento(linha) - 240) < 8
    assert not {"101", "101.1", "102", "103"} & set(codigos(r))


def test_curva_de_nivel_com_um_traco_de_declive_nao_e_talude():
    img = tela("terreno_aberto")
    traco(img, [(20, 200), (380, 200)], "castanho", 0.21 * MM)
    traco(img, [(200, 200), (200, 212)], "castanho", 0.21 * MM)
    r = codigos(reconhecer(reduzir(img), PPP))
    assert "104" not in r and r.count("101") == 1 and r.count("101.1") == 1


def test_canal_estreito_tem_margem_e_fundo():
    img = tela("pavimento")
    traco(img, [(80, 200), (320, 200)], "azul", 0.70 * MM)
    traco(img, [(80 + 0.18 * MM, 200), (320 - 0.18 * MM, 200)], "azul_30", 0.34 * MM)
    r = reconhecer(reduzir(img), PPP)
    assert codigos(r).count("302.6") == 1 and codigos(r).count("302.1") == 1
    assert "305" not in codigos(r) and "306" not in codigos(r)


def test_curso_de_agua_continuo_e_tracejado():
    img = tela("terreno_aberto")
    traco(img, [(60, 100), (300, 140)], "azul", 0.21 * MM)
    passo = (1.87 + 0.37) * MM
    for k in range(5):
        traco(img, [(60 + passo * k, 280), (60 + passo * k + 1.87 * MM, 280)], "azul", 0.21 * MM)
    r = codigos(reconhecer(reduzir(img), PPP))
    assert r.count("305") == 1 and "306" in r


def test_grupo_de_blocos_e_pedras_soltas():
    img = tela("terreno_aberto")
    poligono(img, [(100 - 0.6 * MM, 100 + 0.346 * MM), (100 + 0.6 * MM, 100 + 0.346 * MM), (100, 100 - 0.693 * MM)], (0, 0, 0))
    for x, y in ((250, 250), (258, 250), (254, 243)):
        cv2.circle(img, (x * FINO, y * FINO), int(0.12 * MM * FINO), (0, 0, 0), -1)
    r = codigos(reconhecer(reduzir(img), PPP))
    assert r.count("207") == 1 and r.count("210.3") == 3 and omap.TRIANGULO not in r


def test_pilar_isolado_fora_de_uma_cobertura():
    img = tela("pavimento")
    poligono(img, cv2.boxPoints(((200, 200), (0.5 * MM, 0.5 * MM), 35)), (0, 0, 0))
    assert codigos(reconhecer(reduzir(img), PPP)).count("522.1") == 1


def test_curva_de_nivel_ondulada_sai_lisa():
    img = tela("terreno_aberto")
    x = np.arange(40, 361)
    y = 200 + 10 * np.sin((x - 40) / 7)
    traco(img, list(zip(x.tolist(), y.tolist())), "castanho", 0.21 * MM)
    (linha,), = [a for c, _, a in reconhecer(reduzir(img), PPP) if c == "101"]
    p = np.array(achatar(linha))
    meio = p[(p[:, 0] > 60) & (p[:, 0] < 340)]
    assert np.abs(meio[:, 1] - 200 - 10 * np.sin((meio[:, 0] - 40) / 7)).max() < 2.5
    u = np.diff(meio, axis=0)
    u = u[np.linalg.norm(u, axis=1) > 0.3]
    giros = np.abs(np.degrees(np.angle(np.exp(1j * np.diff(np.arctan2(u[:, 1], u[:, 0]))))))
    assert giros.max() < 45  # sem bicos


def test_x_verde_com_um_braco_tapado_por_uma_curva():
    img = tela("terreno_aberto")
    a = 0.512 * MM
    for largura, cor in ((0.45, "branco"), (0.25, "verde")):
        for s in (1, -1):
            traco(img, [(200 - a, 200 - s * a), (200 + a, 200 + s * a)], cor, largura * MM)
    traco(img, [(150, 240), (260, 180)], "castanho", 0.21 * MM)
    r = codigos(reconhecer(reduzir(img), PPP))
    assert r.count("419") == 1 and "410.1" not in r
