"""Tramas de pontos e de riscas: terreno com árvores dispersas, cultivos e vegetação rasteira.

Uma trama é um só objeto de área. Reconhece-se pela distância regular entre os seus pontos ou
riscas, que depois se retiram da imagem para não serem tomados por outros objetos.
"""

import cv2
import numpy as np
from scipy.cluster.hierarchy import fclusterdata
from skimage.measure import find_contours, label, regionprops

from .cores import INDICE, PALETA, classificar, preencher
from .formas import area, regularizar
from .omap import PONTOS_CINZENTOS

# Cor dos pontos, raio, distância entre pontos (mm), inclinação da malha e símbolo para cada fundo.
MALHAS = [
    ("branco", 0.30, 0.75, 45, {"terreno_aberto": "402", "pavimento": "501.3"}),
    ("branco", 0.40, 1.00, 45, {"terreno_aberto_irregular": "404"}),
    ("edificio", 0.30, 0.75, 45, {"pavimento": PONTOS_CINZENTOS}),
    ("preto", 0.09, 0.50, 45, {"terreno_aberto_irregular": "213"}),
    ("preto", 0.10, 0.80, 0, {"terreno_aberto": "412.1", "terreno_aberto_irregular": "412.1"}),
]
RISCAS = [("407", 0.84), ("409", 0.42)]  # distância entre riscas verdes verticais, em mm


def extrair_tramas(rgb, mm):
    """Devolve ([(símbolo, polígono)], imagem sem as tramas)."""
    if min(rgb.shape[:2]) < 3 * mm:
        return [], rgb
    objetos, rgb = _xadrez(rgb, mm)
    classes = classificar(rgb)
    limpa = rgb.copy()
    for cor, raio, passo, angulo, fundos in MALHAS:
        objetos += _malha(rgb, classes, limpa, mm, cor, raio * mm, passo * mm, np.radians(angulo), fundos)
    objetos += _riscas(rgb, classes, limpa, mm)
    return objetos, limpa


def _xadrez(rgb, mm):
    """Zonas proibidas (709): riscas roxas cruzadas. Devolve ([("709", polígono)], imagem sem elas)."""
    cor = rgb.astype(np.int16)
    quanto = np.minimum(cor[:, :, 0], cor[:, :, 2]) - cor[:, :, 1]  # o roxo é a cor com menos verde
    riscas = ((quanto > 35) & (cor[:, :, 1] < 135)).astype(np.uint8)
    if riscas.sum() < 4 * mm * mm:
        return [], rgb
    # Os vãos têm até 1,05 mm: fecham-se, e só ficam as zonas mais largas do que uma risca.
    margem = int(1.5 * mm)
    disco = cv2.getStructuringElement(cv2.MORPH_ELLIPSE, (int(1.3 * mm) | 1,) * 2)
    # Um muro por cima da trama não a interrompe.
    preto = (rgb.max(axis=2) < 110) & (cv2.dilate(riscas, np.ones((int(0.5 * mm) | 1,) * 2, np.uint8)) > 0)
    zona = cv2.morphologyEx(np.pad(riscas | preto, margem), cv2.MORPH_CLOSE, disco)
    disco = cv2.getStructuringElement(cv2.MORPH_ELLIPSE, (int(mm) | 1,) * 2)
    zona = cv2.morphologyEx(zona, cv2.MORPH_OPEN, disco)[margem:-margem, margem:-margem]
    etiquetas = label(zona, connectivity=1)
    claro = (quanto > 25) & (riscas == 0)
    for r in regionprops(etiquetas, intensity_image=np.dstack([riscas, claro, preto])):
        # Uma área roxa cheia não é uma trama, mesmo com contorno escuro.
        cheio, palido, tapado = r.intensity_mean
        cheio, palido = cheio / max(1 - tapado, 0.2), palido / max(1 - tapado, 0.2)
        if r.area < 1.5 * mm * mm or not 0.15 < cheio < 0.7 or palido > 0.3:
            zona[etiquetas == r.label] = 0
    if not zona.any():
        return [], rgb
    # As pontas das riscas saem um pouco do contorno.
    perto = cv2.dilate(zona, np.ones((int(1.4 * mm) | 1,) * 2, np.uint8)) > 0
    dentro = cv2.dilate(zona, np.ones((int(0.25 * mm) | 1,) * 2, np.uint8)) > 0
    tinta = cv2.dilate(riscas, np.ones((3, 3), np.uint8)) > 0
    tinta = (tinta & perto | (quanto > 6) & dentro) & (rgb.max(axis=2) > 90)
    classes = classificar(rgb)
    linhas = np.isin(classes, [INDICE[n] for n in ("preto", "castanho", "azul")])
    orla = cv2.dilate(tinta.astype(np.uint8), np.ones((3, 3), np.uint8)) > 0
    fundo = preencher(classes, orla | linhas)
    limpa = rgb.copy()
    certo = tinta & (fundo < len(PALETA))
    limpa[certo] = np.array(list(PALETA.values()), np.uint8)[fundo[certo]]
    # As linhas que passam por baixo do roxo continuam de um lado ao outro de cada risca.
    for nome, vao in (("azul", 0.75), ("castanho", 0.75), ("verde", 0.4)):
        limpa[_ligar((classes == INDICE[nome]) & ~tinta, tinta, int(vao * mm) | 1)] = PALETA[nome]
    return [("709", p) for p in _aneis(zona, mm, 0, 0, 1.5 * mm * mm, 0.3)], limpa


def _ligar(linhas, tapado, vao):
    """Píxeis tapados que ligam dois troços de uma linha, até ao comprimento do vão."""
    trocos = label(linhas, connectivity=2)
    linhas = linhas.astype(np.uint8)
    ligadas = np.zeros(linhas.shape, np.uint8)
    meio = vao // 2
    for angulo in np.radians(np.arange(0, 180, 15)):
        dx, dy = np.cos(angulo) * meio, np.sin(angulo) * meio
        elemento = np.zeros((vao, vao), np.uint8)
        cv2.line(elemento, (round(meio - dx), round(meio - dy)), (round(meio + dx), round(meio + dy)), 1)
        ligadas |= cv2.morphologyEx(linhas, cv2.MORPH_CLOSE, elemento)
    pontes = label((ligadas > 0) & tapado & ~linhas.astype(bool), connectivity=2)
    # Só interessam as que tocam em dois troços; as outras engrossavam a linha.
    toque = cv2.dilate(pontes.astype(np.float32), np.ones((3, 3), np.uint8)).astype(int)
    pares = np.unique(np.stack([toque, trocos], -1)[(toque > 0) & (trocos > 0)], axis=0)
    quantos = np.bincount(pares[:, 0], minlength=pontes.max() + 1)
    return (pontes > 0) & (quantos[pontes] >= 2)


def _malha(rgb, classes, limpa, mm, cor, raio, passo, angulo, fundos):
    por_usar = (limpa == rgb).all(axis=2)
    if cor == "preto":
        tinta = por_usar & (rgb.max(axis=2) < 130)
    else:
        tinta = _sem_verde(por_usar & (classes == INDICE[cor]), classes)
    cheio = np.pi * raio ** 2
    sementes = []
    limites = (0.45, 2.2) if cor == "preto" else (0.6, 1.3)
    for r in regionprops(label(tinta, connectivity=1)):
        h, w = r.bbox[2] - r.bbox[0], r.bbox[3] - r.bbox[1]
        if limites[0] * cheio < r.area < limites[1] * cheio and max(h, w) < 2.5 * raio + 2 and min(h, w) > 0.65 * max(h, w):
            sementes.append(r.centroid[::-1])
    p = np.array(sementes).reshape(-1, 2)
    c, s = np.cos(angulo) * passo, np.sin(angulo) * passo
    base = np.array([[c, s], [-s, c]])
    objetos = []
    for volta in range(4):  # em geral, todas as áreas do mapa seguem a mesma malha
        if len(p) < 4:
            break
        origem, certos = _fase(p, base, 0.16)
        if certos.sum() < 4:
            break
        for g in _proximos(p[certos], 2.3 * passo):
            q = p[certos][g]
            minimo = 8 if volta else 2 if certos.sum() >= 25 else 4  # um grupo de pedras não é uma trama
            if len(q) < minimo or not _com_vizinhos(q, base, 0.16 * passo):
                continue
            nos = _nos(q, base, origem)
            objetos += _zona(rgb, classes, limpa, mm, tinta, raio, passo, base, nos, fundos)
        p = p[~certos]
    return objetos


def _sem_verde(tinta, classes):
    """Os centros brancos das árvores não são pontos de uma trama."""
    verde = cv2.dilate((classes == INDICE["verde"]).astype(np.uint8), np.ones((5, 5), np.uint8)) > 0
    etiquetas = label(tinta, connectivity=1)
    tocam = np.bincount(etiquetas[verde & tinta], minlength=etiquetas.max() + 1)
    tamanho = np.bincount(etiquetas.ravel())
    return tinta & (tocam[etiquetas] <= 0.3 * tamanho[etiquetas])


def _fase(p, base, folga):
    """Origem da malha que serve mais pontos, e quais são eles."""
    f = np.mod(p @ np.linalg.inv(base), 1)
    amostra = f[:: max(1, len(f) // 400)]
    d = np.abs(amostra[:, None] - f[None])
    perto = (np.minimum(d, 1 - d) < folga).all(axis=2)
    centro = amostra[int(perto.sum(axis=1).argmax())]
    desvio = np.mod(f - centro + 0.5, 1) - 0.5
    certos = (np.abs(desvio) < folga).all(axis=1)
    return (centro + np.median(desvio[certos], axis=0)) @ base, certos


def _proximos(p, alcance):
    """Grupos de pontos a menos do alcance uns dos outros."""
    grupos = fclusterdata(p, alcance, criterion="distance", method="single") if len(p) > 1 else np.ones(1, int)
    return [np.nonzero(grupos == g)[0] for g in np.unique(grupos)]


def _com_vizinhos(p, base, folga):
    """Verdadeiro se houver um par de pontos à distância certa."""
    return any((np.linalg.norm(p[:, None] + v - p[None], axis=2) < 1.5 * folga).any() for v in base)


def _nos(p, base, origem):
    """Origem da malha afinada para este grupo e índices dos nós."""
    inversa = np.linalg.inv(base)
    for _ in range(2):
        k = np.round((p - origem) @ inversa)
        origem = origem + np.median(p - origem - k @ base, axis=0)
    return origem, np.round((p - origem) @ inversa).astype(int)


def _zona(rgb, classes, limpa, mm, tinta, raio, passo, base, nos, fundos):
    origem, k = nos
    a, b = k.min(0) - 2, k.max(0) + 3
    malha = np.stack(np.meshgrid(np.arange(a[0], b[0]), np.arange(a[1], b[1]), indexing="ij"), -1).reshape(-1, 2)
    centros = origem + malha @ base
    vistos = {tuple(q) for q in k}
    folga = int(passo * 1.5)
    x0, y0 = np.maximum(np.floor((origem + k @ base).min(0)).astype(int) - folga, 0)
    x1, y1 = np.ceil((origem + k @ base).max(0)).astype(int) + folga
    janela = np.s_[y0:y1, x0:x1]
    local = tinta[janela]
    if not local.size:
        return []
    fundo = classes[janela].copy()
    yy, xx = np.mgrid[y0:y0 + local.shape[0], x0:x0 + local.shape[1]]
    # Cada ponto da malha está presente, em parte ou de todo, se o seu círculo tiver tinta.
    ij = np.stack([xx, yy], -1) - origem
    q = np.round(ij @ np.linalg.inv(base))
    longe = np.linalg.norm(ij - q @ base, axis=2)
    no = (q[..., 0] - a[0]) * (b[1] - a[1]) + q[..., 1] - a[1]
    dentro_da_malha = (q[..., 0] >= a[0]) & (q[..., 0] < b[0]) & (q[..., 1] >= a[1]) & (q[..., 1] < b[1])
    no = np.where(dentro_da_malha, no, 0).astype(int)
    n = len(centros)
    disco = dentro_da_malha & (longe < 0.8 * raio + 0.3)
    cheios = np.bincount(no[disco], local[disco], n) / np.maximum(np.bincount(no[disco], minlength=n), 1)
    certos = np.array([tuple(m) in vistos for m in malha])
    pontos = local & dentro_da_malha & (longe < raio + 1.6) & (cheios[no] > 0.15)
    # Só contam os bocados de tinta que não saem do círculo: um muro também é preto.
    etiquetas = label(local, connectivity=1)
    fora = np.bincount(etiquetas[local & ~pontos], minlength=etiquetas.max() + 1)
    pontos &= fora[etiquetas] <= 0.35 * np.pi * raio ** 2
    presentes = np.bincount(no[pontos], minlength=n) > 0.5 * np.pi * raio ** 2
    inteiros = certos | presentes
    # O fundo é a cor que se vê entre os pontos.
    orla = cv2.dilate(pontos.astype(np.uint8), np.ones((5, 5), np.uint8)) > 0
    # As linhas que atravessam a área não a dividem.
    linhas = np.isin(classes[janela], [INDICE[n_] for n_ in ("preto", "castanho", "azul")])
    fundo = preencher(fundo, orla | linhas)
    perto = cv2.dilate(pontos.astype(np.uint8), cv2.getStructuringElement(cv2.MORPH_ELLIPSE, (int(0.2 * mm) * 2 + 1,) * 2)) > 0
    objetos = []
    for nome, simbolo in fundos.items():
        proprio = fundo == INDICE[nome]
        if (proprio & orla).sum() < 0.1 * orla.sum():
            continue
        # As linhas por cima ficam; os pontos pretos distinguem-se delas pelo sítio.
        if raio < 0.2 * mm:
            alheio = linhas & ~(inteiros[no] & dentro_da_malha & (longe < raio + 2.5))
        else:
            alheio = linhas | (rgb[janela].max(axis=2) < max(PALETA[nome]) - 12) & ~local
        limpa[janela][orla & proprio & ~alheio] = PALETA[nome]
        # A área vai até à cor vizinha, ou até meio caminho do primeiro ponto que falta.
        zona = proprio & dentro_da_malha & (inteiros[no] | perto)
        lado = int(round(0.8 * passo)) * 2 + 1
        elemento = cv2.getStructuringElement(cv2.MORPH_ELLIPSE, (lado, lado))
        fina = cv2.getStructuringElement(cv2.MORPH_ELLIPSE, (int(0.3 * passo) * 2 + 1,) * 2)
        zona = cv2.morphologyEx(np.pad(zona, lado).astype(np.uint8), cv2.MORPH_CLOSE, elemento)
        zona = cv2.morphologyEx(zona, cv2.MORPH_OPEN, fina)[lado:-lado, lado:-lado] > 0
        zona &= proprio
        # Os pontos cortados por uma linha ou pela margem também são da trama.
        resto = zona & local & dentro_da_malha & (longe < raio + 1.6)
        resto = cv2.dilate(resto.astype(np.uint8), np.ones((5, 5), np.uint8)) > 0
        limpa[janela][resto & proprio & ~alheio] = PALETA[nome]
        objetos += [(simbolo, p) for p in _aneis(zona, mm, x0, y0, 1.5 * passo ** 2)]
    return objetos


def _aneis(zona, mm, x0, y0, minimo, tolerancia_mm=0.15):
    etiquetas = label(zona, connectivity=1)
    poligonos = []
    for r in regionprops(etiquetas):
        if r.area < minimo:
            continue
        forma = np.pad(etiquetas == r.label, 1).astype(float)
        aneis = []
        for c in find_contours(forma, 0.5):
            anel = regularizar(c[:-1, ::-1] + (x0 - 1, y0 - 1), mm, tolerancia_mm=tolerancia_mm)
            if len(anel) >= 3 and area(anel) > 0.3 * mm * mm:
                aneis.append(anel)
        if aneis:
            aneis.sort(key=area, reverse=True)
            poligonos.append(aneis)
    return poligonos


def _riscas(rgb, classes, limpa, mm):
    """Riscas verdes verticais: 407 ou 409, conforme a distância entre elas."""
    cor = rgb.astype(np.int16)
    quanto = cor[:, :, 1] - np.maximum(cor[:, :, 0], cor[:, :, 2])
    verde = ((quanto > 12) & (rgb.max(axis=2) > 120)).astype(np.uint8)
    largo = cv2.morphologyEx(verde, cv2.MORPH_OPEN, np.ones((3, int(round(0.33 * mm))), np.uint8))
    fino = verde & ~cv2.dilate(largo, np.ones((3, 5), np.uint8))
    fino = cv2.morphologyEx(fino, cv2.MORPH_OPEN, np.ones((int(round(0.25 * mm)), 1), np.uint8))
    riscas = []
    for r in regionprops(label(fino, connectivity=2), intensity_image=quanto):
        y0, x0, y1, x1 = r.bbox
        if x1 - x0 <= 0.32 * mm and y1 - y0 > 1.2 * (x1 - x0) and r.intensity_max > 40:
            riscas.append((r.centroid[1], y0, y1))
    objetos, por_ver = [], np.array(riscas, float).reshape(-1, 3)
    for simbolo, passo in RISCAS:
        passo *= mm
        x, a, b = por_ver.T
        alinhados = []
        for i in range(len(por_ver)):
            d = np.abs(x - x[i])
            comum = np.minimum(b, b[i]) - np.maximum(a, a[i]) > -0.4 * mm
            certos = comum & (np.abs(d - passo) < 0.07 * passo + 0.7)
            # Riscas ao dobro da distância certa: nas de permeio há sempre outra.
            alinhados.append(certos.any())
        serie = por_ver[np.array(alinhados, bool)] if alinhados else por_ver
        if simbolo == "407" and len(serie):
            x, a, b = por_ver.T
            meio = [(np.abs(np.abs(x - q[0]) - passo / 2) < 0.1 * passo) & (np.minimum(b, q[2]) - np.maximum(a, q[1]) > 0) for q in serie]
            serie = serie[~np.array([m.any() for m in meio])]
        if len(serie) < 3:
            continue
        aneis, usadas = _area_das_riscas(serie, passo, mm, rgb.shape)
        objetos += [(simbolo, p) for p in aneis]
        for x, a, b in usadas:
            _apagar_risca(rgb, classes, limpa, verde, int(a), int(b), x, mm)
        gastas = {tuple(q) for q in usadas}
        por_ver = np.array([q for q in por_ver if tuple(q) not in gastas], float).reshape(-1, 3)
    return objetos


def _area_das_riscas(serie, passo, mm, forma):
    """Cada risca ocupa uma faixa com a largura do passo; as faixas juntas são a área."""
    tela = np.zeros(forma[:2], np.uint8)
    for x, a, b in serie:
        tela[int(a):int(b), max(int(round(x - passo / 2 - 1)), 0):int(round(x + passo / 2 + 1))] = 1
    # Uma linha ou uma árvore por cima interrompem as riscas, mas não a área.
    margem = int(1.2 * mm)
    tela = np.pad(tela, margem)
    tela = cv2.morphologyEx(tela, cv2.MORPH_CLOSE, np.ones((int(0.9 * mm) | 1, int(0.5 * passo) | 1), np.uint8))
    tela = tela[margem:-margem, margem:-margem]
    etiquetas = label(tela, connectivity=1)
    dona = np.array([etiquetas[int((a + b) / 2), int(round(x))] for x, a, b in serie])
    poligonos, usadas = [], []
    for r in regionprops(etiquetas):
        minhas = serie[dona == r.label]
        if len({round(x / passo) for x, _, _ in minhas}) < 3:
            continue
        usadas += minhas.tolist()
        aneis = []
        for c in find_contours(np.pad(r.image, 1).astype(float), 0.5):
            c = (c[:-1, ::-1] + (r.bbox[1] - 1, r.bbox[0] - 1)).astype(np.float32)
            c = cv2.approxPolyDP(c, 0.35 * passo, True)[:, 0]
            if len(c) >= 3 and cv2.contourArea(c) > 0.6 * passo ** 2:
                aneis.append([(float(x), float(y), 0) for x, y in c])
        if aneis:
            aneis.sort(key=area, reverse=True)
            poligonos.append(aneis)
    return poligonos, usadas


def _apagar_risca(rgb, classes, limpa, verde, a, b, x, mm):
    janela = np.s_[max(a - 2, 0):b + 2, max(int(round(x - 0.17 * mm)), 0):int(round(x + 0.17 * mm)) + 1]
    risca = cv2.dilate(verde[janela], np.ones((3, 3), np.uint8)) > 0
    outras = [INDICE[n] for n in ("verde", "verde_60", "verde_30", "preto", "castanho", "azul")]
    esquerda = max(janela[1].start - 3, 0)
    faixa = classes[janela[0], esquerda:janela[1].stop + 3]
    # Linha a linha, a risca fica com a cor que tem dos lados.
    faixa = preencher(faixa, np.isin(faixa, outras))
    lados = faixa[:, janela[1].start - esquerda:][:, :risca.shape[1]]
    linhas = np.isin(classes[janela], [INDICE[n] for n in ("preto", "castanho", "azul")])
    apagar = risca & ~linhas & (lados < len(PALETA))
    limpa[janela][apagar] = np.array(list(PALETA.values()), np.uint8)[lados[apagar]]
