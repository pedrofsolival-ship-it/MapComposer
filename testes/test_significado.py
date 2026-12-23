import cv2
import numpy as np
import pytest
from test_simbolos import FINO, PPP, codigos, reduzir, tela, traco

from mapcomposer import omap
from mapcomposer.converter import reconhecer
from mapcomposer.formas import CURVA
from mapcomposer.significado import (TRACO, _bifurcacao, _com_divisoes, _divisoes, _Linha, _vedacoes, inverter,
                                     posicoes)

MM = PPP / 25.4


def muro(img, comprimento, codigo, lado=1, inicio=(60, 200)):
    """Desenha o muro horizontal como o símbolo da norma. Devolve as pontas."""
    p = np.array(inicio, float)
    q = p + (comprimento * MM, 0)
    traco(img, [p, q], "preto", (0.4 if codigo == "518" else 0.21) * MM)
    medidas = {"513.1": (1.875, 3.75, False), "513.2": (0.85, 1.9, True), "518": (2.325, 3.75, False)}[codigo]
    for s in posicoes(comprimento, *medidas):
        c = p + (s * MM, 0)
        if codigo == "518":
            for d in (-0.45, 0.45):
                traco(img, [c + (d * MM * lado, 0), c + ((d + 0.375) * MM * lado, 0.65 * MM * lado)], "preto", 0.14 * MM)
        else:
            angulos = (0, 360) if codigo == "513.1" else ((0, 180) if lado > 0 else (180, 360))
            raio = int(0.3 * MM * FINO)
            cv2.ellipse(img, tuple(int(v * FINO) for v in c), (raio, raio), 0, *angulos, (0, 0, 0), -1)
    return p, q


@pytest.mark.parametrize("codigo, comprimento, lado", [
    ("513.1", 5, 1), ("513.1", 9, 1), ("513.2", 6, 1), ("513.2", 6, -1), ("518", 5.5, 1), ("518", 9, -1)])
def test_cada_muro_com_o_seu_simbolo(codigo, comprimento, lado):
    img = tela()
    p, q = muro(img, comprimento, codigo, lado)
    r = [(c, a[0]) for c, _, a in reconhecer(reduzir(img), PPP) if c not in ("501.5",)]
    assert [c for c, _ in r] == [codigo]  # nem pontos nem riscos soltos
    linha = r[0][1]
    pontas = [p, q] if lado > 0 or codigo == "513.1" else [q, p]
    if codigo == "513.1" and linha[0][0] > linha[-1][0]:
        linha = linha[::-1]
    assert np.abs(np.array([linha[0][:2], linha[-1][:2]]) - pontas).max() < 4  # o desenho do teste tem pontas redondas
    assert not any(x[2] & TRACO for x in linha)


def test_muro_sem_riscos_continua_intransponivel():
    img = tela()
    traco(img, [(60, 200), (300, 200)], "preto", 0.4 * MM)
    traco(img, [(150, 200), (150, 212)], "preto", 0.1 * MM)  # um degrau a direito não é risco de vedação
    assert "518" not in codigos(reconhecer(reduzir(img), PPP))


def test_margem_de_agua_nao_e_muro():
    img = tela()
    cv2.circle(img, (200 * FINO, 200 * FINO), 60 * FINO, (0, 174, 239), -1)
    t = np.linspace(0, 2 * np.pi, 200)
    traco(img, np.column_stack([200 + 60 * np.cos(t), 200 + 60 * np.sin(t)]), "preto", 0.2 * MM)
    r = codigos(reconhecer(reduzir(img), PPP))
    assert "301.6" in r and not any(c.startswith("513") for c in r)


def test_posicoes_como_no_mapper():
    assert posicoes(5, 1.875, 3.75, False) == [2.5]
    assert posicoes(7.5, 1.875, 3.75, False) == [1.875, 5.625]
    assert posicoes(1.5, 1.875, 3.75, False) == []
    assert posicoes(1.0, 0.85, 1.9, True) == [0.5]


def test_ponto_de_traco_acerta_um_ponto_fora_do_meio():
    desvio, cortes = _divisoes("513.1", 4.5, [1.75])
    assert desvio < 0.15 and len(cortes) == 1
    linha = _com_divisoes(_Linha([(0, 0, 0), (45, 0, 0)]), [10 * c for c in cortes])
    assert [p[2] for p in linha] == [0, TRACO, 0]


def test_dividir_e_inverter_uma_curva_nao_a_altera():
    curva = [(0, 0, CURVA), (0, 50, 0), (50, 100, 0), (100, 100, 0), (150, 100, 0)]
    linha = _Linha(curva)
    partes = [_Linha(linha.fatia(a, b)) for a, b in ((0, 60), (60, linha.total))]
    assert abs(sum(p.total for p in partes) - linha.total) < 0.5
    assert max(abs(linha.pe(x)[1]) for p in partes for x in p.pontos) < 0.7
    assert inverter(inverter(curva)) == curva


def test_linha_media_sem_pontos_nao_os_ganha():
    img = tela()
    traco(img, [(60, 200), (300, 200)], "preto", 0.21 * MM)
    assert codigos(reconhecer(reduzir(img), PPP)) == ["501.5", "513.7"]


def test_um_traco_na_ponta_de_um_muro_curto_nao_faz_dele_uma_vedacao():
    muro = (omap.MURO_LISO, "linha", [[(100.0, 100.0, 0), (100.0, 130.0, 0)]])
    perto = ("501.1", "linha", [[(100.0, 131.0, 0), (91.0, 136.0, 0)]])
    assert [o[0] for o in _vedacoes([muro, perto], MM)] == [omap.MURO_LISO, "501.1"]


def test_dois_tracos_que_se_separam_nao_sao_um_ponto():
    def imagem(ponto):
        img = np.zeros((800, 800), np.uint8)
        for q in ((400, 100), (260, 700), (540, 700)):
            cv2.line(img, (400, 400), q, 255, int(0.25 * MM * 8))  # as pontas dos traços alargam
        if ponto:
            img[:] = 0
            cv2.line(img, (400, 100), (400, 700), 255, int(0.21 * MM * 8))
            cv2.circle(img, (400, 400), int(0.3 * MM * 8), 255, -1)
        return cv2.resize(img, (100, 100), interpolation=cv2.INTER_AREA) / 255
    centro = np.array([50.0, 50.0])
    assert any(_bifurcacao(centro + (0, d), imagem(False), MM) for d in range(0, 8))
    assert not any(_bifurcacao(centro + (0, d), imagem(True), MM) for d in range(-2, 3))
