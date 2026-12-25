"""Acerto fino e conferência, com mapas desenhados pelo próprio programa."""

import os

import numpy as np
import pytest

from mapcomposer import omap
from mapcomposer.conferir import Conferente
from mapcomposer.refino import Refinador, achatar

SIMBOLOS = os.environ.get("SIMBOLOS_OMAP", "/usr/share/openorienteering-mapper/symbol sets/4000/ISSprOM 2019_4000.omap")
pytestmark = pytest.mark.skipif(not os.path.exists(SIMBOLOS), reason="faltam os símbolos do Mapper")
PPP = 495
CERTO = [("501.5", "area", [[(-20, -20, 0), (260, -20, 0), (260, 260, 0), (-20, 260, 0)]]),
         ("521", "area", [[(40, 40, 0), (150, 52, 0), (140, 140, 0), (30, 128, 0)]]),
         ("515", "linha", [[(180, 30, 0), (193, 120, 0), (215, 200, 0)]]),
         ("204", "ponto", [[(80, 200, 0.0)]])]


def criar(classe, pasta, objetos, alvo=None):
    ficheiro = str(pasta / "mapa.omap")
    omap.escrever(SIMBOLOS, ficheiro, objetos, PPP, 4000)
    return classe(ficheiro, objetos, np.full((240, 240, 3), 255, np.uint8) if alvo is None else alvo, PPP)


@pytest.fixture
def imagem(tmp_path):
    return np.round(criar(Refinador, tmp_path, CERTO).desenhar((0, 0, 240, 240))[0]).astype(np.uint8)


def desvio(a, b):
    return max(np.abs(np.array(p)[:, :2] - np.array(q)[:, :2]).max() for p, q in zip(a[2], b[2]))


def test_vertices_voltam_ao_lugar(tmp_path, imagem):
    acaso = np.random.default_rng(1)
    torto = CERTO[:1] + [(c, t, [[(x + d[0], y + d[1], m) for (x, y, m), d in zip(a, acaso.uniform(-1.2, 1.2, (len(a), 2)))]
                                 for a in aneis]) for c, t, aneis in CERTO[1:]]
    r = criar(Refinador, tmp_path, torto, imagem)
    antes = r.medir(1)[0]
    obtido = r.refinar(2, processos=1)
    assert antes > 0.5 and r.medir(1)[0] == 0
    assert max(desvio(a, b) for a, b in zip(CERTO[1:], obtido[1:])) < 0.25


def test_retira_o_que_esta_a_mais_e_acrescenta_o_que_falta(tmp_path, imagem):
    errado = CERTO[:3] + [("515", "linha", [[(60, 220, 0), (170, 225, 0)]])]
    r = criar(Conferente, tmp_path, errado, imagem)
    contas = r.conferir(processos=1)
    r.refinar(1, processos=1)
    assert contas["tirados"] == 1 and contas["novos"] == 1
    novo = r.resultado()[-1]
    assert novo[1] == "ponto" and np.hypot(novo[2][0][0][0] - 80, novo[2][0][0][1] - 200) < 0.3


def test_acrescenta_o_vertice_que_falta(tmp_path, imagem):
    direito = [*CERTO[:2], ("515", "linha", [[(180, 30, 0), (215, 200, 0)]]), CERTO[3]]
    r = criar(Conferente, tmp_path, direito, imagem)
    r.conferir(processos=1)
    r.refinar(1, processos=1)
    assert len(achatar(r.objetos[2].aneis[0])) > 2 and r.medir(1)[0] < 0.1
