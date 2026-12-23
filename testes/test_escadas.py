import numpy as np
import pytest
from test_conversao import MODELO
from test_simbolos import PPP, codigos, reduzir, tela, traco

from mapcomposer import omap
from mapcomposer.converter import reconhecer

MM = PPP / 25.4


def escada(img, inicio, angulo, largura, vaos, passo=0.5):
    """Desenha a escada e devolve os eixos do primeiro e do último degrau."""
    u = np.array([np.cos(angulo), np.sin(angulo)]) * MM
    v = np.array([-u[1], u[0]]) * largura / 2
    p, q = np.array(inicio, float), inicio + u * passo * vaos
    for a, b in [(p - v, q - v), (p + v, q + v)] + [(p + u * passo * k - v, p + u * passo * k + v)
                                                    for k in range(vaos + 1)]:
        traco(img, [a, b], "preto", 0.1 * MM)
    return p, q


@pytest.mark.parametrize("angulo, largura, vaos", [(0, 0.6, 5), (0.6, 0.85, 3), (2.2, 0.55, 8)])
def test_escada_fica_num_so_objeto(angulo, largura, vaos):
    img = tela()
    p, q = escada(img, (200, 180), angulo, largura, vaos)
    r = reconhecer(reduzir(img), PPP)
    achadas = [(c, a[0]) for c, _, a in r if omap.e_escada(c)]
    assert len(achadas) == 1 and "501.1" not in codigos(r)
    codigo, linha = achadas[0]
    assert codigo == omap.codigo_da_escada(largura)
    pontas = np.array([x[:2] for x in linha])
    if np.linalg.norm(pontas[0] - p) > np.linalg.norm(pontas[0] - q):
        pontas = pontas[::-1]
    assert np.abs(pontas - (p, q)).max() < 2


def test_degraus_com_outra_distancia_ficam_em_linhas():
    img = tela()
    escada(img, (120, 200), 0, 0.7, 8, passo=0.42)
    r = codigos(reconhecer(reduzir(img), PPP))
    assert not any(map(omap.e_escada, r))
    assert r.count("501.1") >= 9


def test_celula_isolada_nao_e_escada():
    img = tela()
    escada(img, (200, 200), 0, 0.6, 1)
    assert not any(map(omap.e_escada, codigos(reconhecer(reduzir(img), PPP))))


def test_gravar_escada_exige_o_simbolo_de_origem(tmp_path):
    modelo = tmp_path / "m.omap"
    modelo.write_text(MODELO, encoding="utf-8")
    with pytest.raises(ValueError, match="532.7"):
        omap.escrever(modelo, tmp_path / "s.omap", [("532.055", "linha", [[(0, 0, 0), (90, 0, 0)]])], PPP, 4000)
