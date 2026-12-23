import cv2
import numpy as np
from test_simbolos import FINO, PPP, codigos, reduzir, tela, traco

from mapcomposer.converter import reconhecer
from mapcomposer.cores import PALETA
from mapcomposer.preparar import adaptar_cores, ampliar, limpar_jpeg, precisa_de_adaptacao, preparar, tem_ruido_de_jpeg


def outra_exportacao(img):
    """O mesmo desenho com as cores de outra exportação."""
    novas = {"pavimento": (241, 202, 164), "edificio": (154, 154, 154), "area_interdita": (163, 150, 45)}
    saida = img.copy()
    for nome, cor in novas.items():
        saida[(img == PALETA[nome]).all(axis=2)] = cor
    return saida


def test_cores_conhecidas_ficam_como_estao():
    img = reduzir(tela())
    assert not precisa_de_adaptacao(img)
    igual, ppp, sem_par = preparar(img, PPP)
    assert (igual == img).all() and ppp == PPP and sem_par == []


def test_outras_cores_passam_para_a_paleta():
    img = tela()
    img[:, 200 * FINO:] = PALETA["area_interdita"]
    img = reduzir(outra_exportacao(img))
    assert precisa_de_adaptacao(img)
    certa, _, sem_par = preparar(img, PPP)
    assert tuple(certa[50, 50]) == PALETA["pavimento"] and tuple(certa[50, 350]) == PALETA["area_interdita"]
    assert sem_par == []


def test_cor_desconhecida_e_assinalada():
    img = reduzir(tela())
    img[100:200, 100:200] = (90, 0, 200)
    assert [c for c, _ in preparar(img, PPP)[2]] == [(90, 0, 200)]


def test_linha_fina_em_baixa_resolucao_fica_inteira():
    img = tela(lado=600)
    traco(img, [(60, 100), (540, 180)], "preto", 2)
    pequena = cv2.resize(img, None, fx=0.6 / FINO, fy=0.6 / FINO, interpolation=cv2.INTER_AREA)
    rgb, ppp, _ = preparar(pequena, 0.6 * PPP)
    assert abs(ppp - 495) < 1
    assert codigos(reconhecer(rgb, ppp)).count("501.1") == 1


def test_circulo_encostado_a_uma_linha():
    img = tela()
    cv2.circle(img, (200 * FINO, 200 * FINO), int(7.6 * FINO), (0, 0, 0), int(4.3 * FINO))
    traco(img, [(60, 211), (340, 211)], "preto", 2)
    r = codigos(reconhecer(reduzir(img), PPP))
    assert r.count("530") == 1 and "513.8" not in r


def test_ampliar_nao_mexe_na_resolucao_de_trabalho():
    img = reduzir(tela())
    assert ampliar(img, PPP)[0] is img


def test_vegetacao_intransponivel_nao_e_arvore():
    img = tela()
    img[100 * FINO:300 * FINO, 100 * FINO:113 * FINO] = PALETA["verde"]
    r = codigos(reconhecer(reduzir(img), PPP))
    assert "410" in r and "418" not in r


def test_verde_escurecido_pelo_avivamento_sobre_fundo_escuro():
    img = np.full((60, 60, 3), (171, 161, 47), np.uint8)
    img[:, 40:] = (241, 202, 164)
    cv2.circle(img, (20, 30), 4, (0, 137, 4), -1)
    cv2.circle(img, (20, 30), 1, (255, 255, 255), -1)
    adaptada, _ = adaptar_cores(img)
    assert (adaptada[30, 17] == PALETA["verde"]).all()


def test_ruido_de_jpeg_e_retirado_sem_perder_os_tracos():
    img = tela("pavimento")
    img[100 * FINO:300 * FINO, 100 * FINO:300 * FINO] = PALETA["edificio"]
    for i in range(12):
        traco(img, [(0, 15 + 33 * i), (400, 25 + 33 * i)], "castanho" if i % 2 else "preto", 2.0)
    img = reduzir(img)
    assert not tem_ruido_de_jpeg(img)
    com_ruido = cv2.imdecode(cv2.imencode(".jpg", img[:, :, ::-1], [cv2.IMWRITE_JPEG_QUALITY, 60])[1], 1)[:, :, ::-1]
    com_ruido = np.ascontiguousarray(com_ruido)
    assert tem_ruido_de_jpeg(com_ruido)
    limpa = limpar_jpeg(com_ruido)
    erro = [(np.abs(i.astype(int) - img).max(axis=2) > 8).mean() for i in (com_ruido, limpa)]
    assert erro[1] < 0.5 * erro[0]
