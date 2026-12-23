"""Reconhecimento de áreas delimitadas por cor."""

import cv2
import numpy as np
from scipy.ndimage import binary_fill_holes, distance_transform_edt
from skimage.measure import find_contours, label, regionprops

from .ajuste import Comparador, encostar_quinas, fundo_visivel, retirar_quinas_a_mais
from .cores import INDICE
from .curvas import ajustar_linha, centrar, quinas_vivas, tinta_no_ponto
from .degraus import repor_degraus
from .formas import area, regularizar, sem_colineares


def extrair_areas(classes, nome, mm, minimo_mm2=0.12, contorno_mm=0.08,
                  tapar_mm2=0.0, alisar_mm=0.0, esquadria=False, tolerancia_mm=0.055, tinta=None,
                  largura_mm=0.14, detalhe_mm=0.0,
                  classes_visiveis=None, rgb=None):
    """Devolve polígonos (listas de anéis de `formas`, em píxeis, o exterior primeiro).

    mm: píxeis por milímetro. contorno_mm: metade da linha preta que cerca a área.
    tapar_mm2: buracos até esta dimensão são símbolos sobrepostos e são tapados.
    largura_mm: espessura do contorno desenhado na imagem.
    detalhe_mm: a partir deste afastamento repõem-se os degraus que o ajuste alisou; 0: não se repõem.
    classes_visiveis: classes antes de retirar os símbolos sobrepostos.
    alisar_mm: raio dos símbolos pretos encostados à margem que não a devem recortar.
    """
    mascara = classes == INDICE[nome]
    if alisar_mm:
        raio = int(round(alisar_mm * mm))
        disco = cv2.getStructuringElement(cv2.MORPH_ELLIPSE, (2 * raio + 1,) * 2)
        fechada = cv2.morphologyEx(np.pad(mascara.astype(np.uint8), raio), cv2.MORPH_CLOSE, disco)
        fechada = fechada[raio:-raio, raio:-raio] > 0
        mascara |= fechada & (classes == INDICE["preto"])
    nucleo = cv2.morphologyEx(mascara.astype(np.uint8), cv2.MORPH_OPEN, np.ones((3, 3), np.uint8))
    etiquetas = label(nucleo, connectivity=1)
    if not etiquetas.any():
        return []

    # A área termina a meio do contorno preto, e não onde a cor acaba.
    distancia, (lin, col) = distance_transform_edt(etiquetas == 0, return_indices=True)
    alargar = (distancia <= contorno_mm * mm) & (
        (classes == INDICE["preto"]) | (mascara & (nucleo == 0)))
    etiquetas = np.where(alargar, etiquetas[lin, col], etiquetas)

    preto = (classes == INDICE["preto"]).astype(np.uint8)
    # Um muro encostado à área não é o contorno dela: não a deve atrair.
    lado = int(round(0.3 * mm))
    grosso = cv2.morphologyEx(preto, cv2.MORPH_OPEN,
                              cv2.getStructuringElement(cv2.MORPH_ELLIPSE, (lado, lado)))
    fino = preto & ~cv2.dilate(grosso, np.ones((5, 5), np.uint8))
    fundo = fundo_visivel(classes_visiveis if classes_visiveis is not None else classes)
    if rgb is not None:
        escuridao = np.clip(1 - rgb.max(axis=2).astype(np.float32) / 145, 0, 1)
        alheio = ~fundo & (classes_visiveis != INDICE["preto"]) | (cv2.dilate(grosso, np.ones((5, 5), np.uint8)) > 0)
        no_traco = tinta_no_ponto(rgb, (0, 0, 0))
    poligonos = []
    for regiao in regionprops(etiquetas):
        if regiao.area < minimo_mm2 * mm * mm:
            continue
        forma = np.pad(regiao.image, 1)
        if tapar_mm2:
            buracos = label(binary_fill_holes(forma) & ~forma, connectivity=1)
            for buraco in regionprops(buracos):
                if buraco.area <= tapar_mm2 * mm * mm:
                    forma[buracos == buraco.label] = True
        y0, x0 = regiao.bbox[:2]
        aneis = []
        for contorno in find_contours(forma.astype(float), 0.5):
            pontos = contorno[:-1, ::-1] + (x0 - 1, y0 - 1)
            anel = regularizar(pontos, mm, esquadria=esquadria,
                                tolerancia_mm=tolerancia_mm, tinta=tinta)
            anel = encostar_quinas(anel, fino, fundo, mm, largura_mm, 0.25, fechado=True,
                                   coberto_min=0.7)
            anel = retirar_quinas_a_mais(anel, fino, fundo, mm, largura_mm)
            anel = sem_colineares(anel, mm, True)
            if rgb is not None and len(pontos) > 12 and len(anel) >= 3:
                # Segundo ajuste, pelo eixo do contorno preto: melhor nos cantos redondos.
                densos = np.vstack([pontos, pontos[:1]])
                centrados, _, _, validos = centrar(densos, rgb, (0, 0, 0))
                yx = np.clip(np.round(centrados[:, ::-1]).astype(int), 0, np.array(classes.shape) - 1)
                validos &= ~alheio[yx[:, 0], yx[:, 1]]
                outro = ajustar_linha(centrados, mm, validos, fechado=True, tinta=no_traco,
                                      sugeridos=quinas_vivas(anel, True))[:-1]
                comparador = Comparador(pontos, escuridao, alheio, mm, largura_mm, True)
                fiel = regularizar(pontos, mm, tolerancia_mm=0.04, tinta=tinta) if nome != "terreno_aberto" else []
                pequeno = comparador.retangulo() if esquadria and regiao.area < 1.5 * mm * mm else None
                anel = comparador.preferir([anel] + [c for c in (outro, fiel, pequeno) if c and len(c) >= 3])
                if detalhe_mm:
                    anel = comparador.detalhar(anel, centrados, detalhe_mm * mm)
                    anel = repor_degraus(anel, centrados, validos, comparador, mm)
                anel = comparador.arredondar(anel, centrados)
            if len(anel) >= 3 and area(anel) > 0.03 * mm * mm:
                aneis.append(anel)
        if aneis:
            aneis.sort(key=area, reverse=True)
            poligonos.append(aneis)
    return poligonos
