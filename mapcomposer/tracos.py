"""Reconhecimento de linhas finas: bordos pretos, curvas de nível e linhas azuis."""

import cv2
import numpy as np
from scipy.ndimage import distance_transform_edt, median_filter
from skimage.measure import find_contours, label, regionprops
from skimage.morphology import skeletonize

from .ajuste import Comparador
from .cores import INDICE, PALETA
from .curvas import ajustar_linha, centrar, tinta_no_ponto
from .formas import CURVA, achatar, area, regularizar
from .linhas import juntar, prolongar, tracar
from .omap import MEIO_PONTO_DE_MURO, MURO_LISO, PONTO_DE_MURO

SIMBOLO_POR_LARGURA = ("501.1", MURO_LISO, "515")
CURVAS_DE_NIVEL = ((0.18, "103"), (0.255, "101"), (9, "102"))  # largura máxima em mm


def _sem_pequenos(mascara, minimo):
    etiquetas = label(mascara, connectivity=2)
    ficam = np.bincount(etiquetas.ravel()) >= minimo
    ficam[0] = False
    return ficam[etiquetas]


def _caminhos(mascara):
    """Linhas do eixo de uma máscara, com a meia-largura em cada píxel."""
    raio = distance_transform_edt(np.pad(mascara, 1))[1:-1, 1:-1]
    # Junto à margem da imagem o esqueleto encurva: prolonga-se a máscara para fora dela.
    esqueleto = skeletonize(np.pad(mascara, 12, mode="edge"))[12:-12, 12:-12]
    return juntar(tracar(esqueleto), raio), raio


def extrair_bordos(rgb, desenhado, mm, minimo_mm=0.25):
    """Linhas pretas que ainda não estão desenhadas por outro símbolo: [(símbolo, tipo, anel)].

    desenhado: máscara dos traços já representados (muros, edifícios, pilares...).
    """
    escuro = rgb.max(axis=2) < 90
    resto = _sem_pequenos(escuro & ~desenhado, 0.2 * mm)
    caminhos, raio = _caminhos(resto)
    tinta = tinta_no_ponto(rgb, PALETA["preto"])
    escuridao = np.clip(1 - rgb.max(axis=2).astype(np.float32) / 145, 0, 1)
    sem_certeza = desenhado | _parecido(rgb, "verde") | _parecido(rgb, "azul") | _parecido(rgb, "castanho")
    linhas, medias = [], []
    for c in caminhos:
        pontos = np.array(c, float)[:, ::-1]
        if len(pontos) < 0.6 * mm:
            degrau = _degrau(pontos, escuro, desenhado, mm) if len(pontos) < 0.3 * mm else None
            coto = _coto(c, resto, raio, mm)
            if coto is not None:
                linhas.append(("515", "linha", coto))
                continue
            if degrau is not None:
                linhas.append(("501.1", "linha", degrau))
            if degrau is not None or len(pontos) < 3:
                continue
        fechado = len(pontos) > 8 and np.abs(pontos[0] - pontos[-1]).max() <= 1
        centrados, esquerda, direita, validos = centrar(pontos, rgb, PALETA["preto"])
        medida = np.median(esquerda + direita)
        if 2 * np.median([raio[q] for q in c]) < 0.5 * medida and medida > 0.15 * mm:
            continue  # orla de um traço que já está desenhado
        classe = _classes_de_largura((esquerda + direita) / mm, mm)
        trocos = _trocos(classe)
        for a, b in trocos:
            corte = slice(a, min(b + 1, len(centrados)))
            troco, inteiro = centrados[corte], len(trocos) == 1
            if not (inteiro and fechado):
                troco = _ate_ao_traco(prolongar(troco, raio) if inteiro else troco, desenhado, mm)
            if _comprimento(troco) < minimo_mm * mm:
                continue
            linha = ajustar_linha(troco, mm, validos[corte], fechado=inteiro and fechado, tinta=tinta)
            larga = (0.10, 0.21, 0.40)[classe[a]]
            outra = regularizar(troco[:-1] if inteiro and fechado else troco, mm, fechado=inteiro and fechado,
                                tolerancia_mm=0.045)
            if inteiro and fechado and len(outra) >= 3:
                outra = [*outra, (*outra[0][:2], 0)]
            if len(outra) >= 2:
                comparador = Comparador(troco, escuridao, sem_certeza, mm, larga, False)
                linha = comparador.arredondar(comparador.preferir([linha, outra]), troco)
            if classe[a] != 1:
                linhas.append((SIMBOLO_POR_LARGURA[classe[a]], "linha", linha))
            else:
                medias.append((linha, troco, _saliencias(centrados[corte], esquerda[corte], direita[corte], mm)))
    tracejados, medias = _juntar_tracejados(medias, mm)
    linhas += tracejados
    for linha, _, saliencias in medias:
        linhas += _muro_passavel(linha, saliencias, mm)
    return linhas


def extrair_pontos_de_muro(rgb, desenhado, mm):
    """Pontos redondos dos muros transponíveis: [(x, y)]."""
    escuro = (rgb.max(axis=2) < 110).astype(np.uint8)
    lado = int(round(0.44 * mm)) | 1
    redondos = cv2.morphologyEx(escuro, cv2.MORPH_OPEN, cv2.getStructuringElement(cv2.MORPH_ELLIPSE, (lado, lado)))
    escuridao = np.clip(1 - rgb.max(axis=2).astype(np.float32) / 145, 0, 1)
    pontos = []
    cheio = np.pi * (0.3 * mm) ** 2
    for r in regionprops(label(redondos, connectivity=2)):
        if not 0.6 * cheio < r.area < 1.35 * cheio or r.eccentricity > 0.6 or r.solidity < 0.9:
            continue
        cy, cx = r.centroid
        m = int(0.6 * mm)
        y0, x0 = int(cy) - m, int(cx) - m
        if min(y0, x0) < 0 or y0 + 2 * m >= rgb.shape[0] or x0 + 2 * m >= rgb.shape[1]:
            continue
        yy, xx = np.mgrid[y0:y0 + 2 * m, x0:x0 + 2 * m]
        d = np.hypot(yy - cy, xx - cx)
        janela = escuridao[y0:y0 + 2 * m, x0:x0 + 2 * m]
        # Cheio por dentro e, em volta, só as linhas que por ele passam.
        if janela[d < 0.25 * mm].mean() < 0.95 or janela[(d > 0.36 * mm) & (d < 0.46 * mm)].mean() > 0.6:
            continue
        if desenhado[y0:y0 + 2 * m, x0:x0 + 2 * m][d < 0.3 * mm].mean() > 0.75:
            continue
        pontos.append((cx, cy))
    return pontos


def _coto(caminho, resto, raio, mm):
    """Ponta curta e grossa de muro, encostada a um traço já desenhado."""
    y, x = caminho[len(caminho) // 2]
    if max(raio[q] for q in caminho) < 0.14 * mm:
        return None
    m = int(0.8 * mm)
    y0, x0 = max(y - m, 0), max(x - m, 0)
    etiquetas = label(resto[y0:y + m, x0:x + m], connectivity=2)
    yy, xx = np.nonzero(etiquetas == etiquetas[y - y0, x - x0])
    (cx, cy), (a, b), angulo = cv2.minAreaRect(np.column_stack([xx + x0, yy + y0]).astype(np.float32))
    a, b, angulo = a + 1, b + 1, np.radians(angulo)
    # O lado com a espessura de um muro atravessa-o; se servirem os dois, conta o mais curto.
    if abs(a - 0.4 * mm) < abs(b - 0.4 * mm):
        a, b, angulo = b, a, angulo + np.pi / 2
    if not 0.28 * mm < b < 0.52 * mm or len(xx) < 0.75 * a * b:
        return None
    u = np.array([np.cos(angulo), np.sin(angulo)]) * a / 2
    return [(cx - u[0], cy - u[1], 0), (cx + u[0], cy + u[1], 0)]


def _degrau(pontos, escuro, desenhado, mm):
    """Traço curto entre dois outros já desenhados: a ligação mais curta toda a preto."""
    x, y = pontos.mean(0)
    alcance = np.arange(0, 0.7 * mm, 0.5)
    melhor = None
    for angulo in np.radians(np.arange(0, 180, 5)):
        u = np.array([np.cos(angulo), np.sin(angulo)])
        pontas = []
        for sentido in (1, -1):
            p = np.round(np.array([x, y]) + sentido * alcance[:, None] * u).astype(int)
            if p.min() < 0 or (p >= escuro.shape[::-1]).any():
                break
            chega = np.nonzero(desenhado[p[:, 1], p[:, 0]])[0]
            if not len(chega) or not escuro[p[:chega[0], 1], p[:chega[0], 0]].all():
                break
            pontas.append(alcance[chega[0]] + 2)
        if len(pontas) == 2 and (melhor is None or sum(pontas) < melhor[0] - 0.4):
            melhor = sum(pontas), u, pontas
    if melhor is None:
        return None
    _, u, (a, b) = melhor
    return [(x + u[0] * a, y + u[1] * a, 0), (x - u[0] * b, y - u[1] * b, 0)]


def _classes_de_largura(larguras, mm):
    """0: linha fina; 1: média; 2: grossa. Só conta o que muda de forma duradoura."""
    n = len(larguras)
    janela = min(max(int(0.4 * mm) | 1, 3), max(n - 1 + n % 2, 1))
    classe = np.digitize(median_filter(larguras, janela, mode="nearest"), (0.155, 0.31))
    for a, b in _trocos(classe):
        if b - a < 0.9 * mm and (a > 0 or b < n):
            # Os pontos redondos em cima de uma linha média não a interrompem.
            classe[a:b] = classe[a - 1] if a > 0 else classe[b]
    return classe


def _saliencias(pontos, esquerda, direita, mm):
    """Pontos ou meios pontos em cima da linha: [(posição, lado)]. Lado 0: ambos."""
    larga = (np.maximum(esquerda, direita) > 0.19 * mm).astype(int)
    achadas = []
    for a, b in _trocos(larga):
        if not larga[a] or not 0.25 * mm < b - a < 1.1 * mm:
            continue
        e, d = esquerda[a:b].max() / mm, direita[a:b].max() / mm
        if max(e, d) < 0.22:
            continue
        lado = 0 if min(e, d) > 0.21 else (1 if d > e else -1)
        achadas.append(((pontos[a] + pontos[b - 1]) / 2, lado))
    return achadas


def _muro_passavel(linha, saliencias, mm):
    """Usa o símbolo da norma se os pontos caírem onde ele os desenha; senão, desenha-os à parte."""
    if not saliencias:
        return [(MURO_LISO, "linha", linha)]
    lados = [l for _, l in saliencias]
    simbolo, fim, passo = ("513.1", 1.875, 3.75) if lados.count(0) * 2 >= len(lados) else ("513.2", 0.85, 1.9)
    if simbolo == "513.2" and sum(lados) < 0:  # os meios pontos ficam à direita do sentido da linha
        linha = _inverter(linha)
        saliencias = [(p, -l) for p, l in saliencias][::-1]
    pontos = np.array(achatar(linha))
    vetores = np.diff(pontos, axis=0)
    tamanhos = np.maximum(np.linalg.norm(vetores, axis=1), 1e-9)
    acumulado = np.concatenate([[0], np.cumsum(tamanhos)])
    colocadas = []
    for p, lado in saliencias:
        t = np.clip(((p - pontos[:-1]) * vetores).sum(1) / tamanhos ** 2, 0, 1)
        pe = pontos[:-1] + vetores * t[:, None]
        i = int(np.linalg.norm(pe - p, axis=1).argmin())
        colocadas.append((acumulado[i] + t[i] * tamanhos[i], pe[i], np.arctan2(*vetores[i][::-1]), lado))
    util = acumulado[-1] - 2 * fim * mm
    n = max(1, round(util / (passo * mm)))
    previstas = [fim * mm + util * i / n for i in range(n + 1)] if util > 0 else []
    if len(previstas) == len(colocadas) and all(
            abs(p - c[0]) < 0.12 * mm for p, c in zip(previstas, colocadas)):
        return [(simbolo, "linha", linha)]
    return [(MURO_LISO, "linha", linha)] + [
        (PONTO_DE_MURO if lado == 0 else MEIO_PONTO_DE_MURO, "ponto",
         [(*pe, float(angulo) + (np.pi if lado < 0 else 0))]) for _, pe, angulo, lado in colocadas]


def _inverter(linha):
    """A mesma linha percorrida ao contrário, com as marcas de curva no novo início."""
    saida, i = [], 0
    trocos = []
    while i < len(linha) - 1:
        passo = 3 if linha[i][2] & CURVA else 1
        trocos.append(linha[i:i + passo + 1])
        i += passo
    for t in trocos[::-1]:
        t = t[::-1]
        saida += [(*t[0][:2], CURVA if len(t) == 4 else 0)] + [(*p[:2], 0) for p in t[1:-1]]
    return saida + [(*linha[0][:2], 0)]


def _juntar_tracejados(medias, mm):
    """Séries de traços iguais e alinhados são um caminho pequeno (506)."""
    def curto(m):
        return 0.9 * mm < _comprimento(m[1]) < 1.9 * mm and np.linalg.norm(m[1][0] - m[1][-1]) > 0.8 * mm
    livres = [i for i, m in enumerate(medias) if curto(m)]
    usados, series = set(), []

    def seguinte(ponta, u):
        for j in livres:
            if j in usados:
                continue
            for q in (medias[j][1], medias[j][1][::-1]):
                d = q[0] - ponta
                n = np.linalg.norm(d)
                v = (q[-1] - q[0]) / np.linalg.norm(q[-1] - q[0])
                if 0.1 * mm < n < 0.7 * mm and d @ u > 0.85 * n and u @ v > 0.85:
                    usados.add(j)
                    return q
        return None

    for i in livres:
        if i in usados:
            continue
        usados.add(i)
        cadeia, membros = medias[i][1], [i]
        for _ in range(2):
            while True:
                u = cadeia[-1] - cadeia[max(-15, -len(cadeia))]
                antes = set(usados)
                q = seguinte(cadeia[-1], u / max(np.linalg.norm(u), 1e-9))
                if q is None:
                    break
                membros += usados - antes
                cadeia = np.vstack([cadeia, q])
            cadeia = cadeia[::-1]
        if len(membros) >= 3:
            series.append((membros, cadeia))
        else:
            usados -= set(membros) - {i}
    dentro = {j for membros, _ in series for j in membros}
    return ([("506", "linha", ajustar_linha(c, mm, tolerancia_mm=0.05)) for _, c in series],
            [m for j, m in enumerate(medias) if j not in dentro])


def _trocos(classe):
    cortes = [0, *(np.nonzero(np.diff(classe))[0] + 1).tolist(), len(classe)]
    return list(zip(cortes, cortes[1:]))


def _ate_ao_traco(pontos, ocupado, mm, alcance_mm=0.2):
    """Leva as pontas até ao traço já desenhado que está logo a seguir."""
    pontos = [np.array(p, float) for p in pontos]
    for ponta, dentro in ((0, min(6, len(pontos) - 1)), (-1, max(-7, -len(pontos)))):
        u = pontos[ponta] - pontos[dentro]
        u = u / max(np.linalg.norm(u), 1e-9)
        for d in range(1, int(alcance_mm * mm) + 1):
            x, y = np.round(pontos[ponta] + u * d).astype(int)
            if 0 <= y < ocupado.shape[0] and 0 <= x < ocupado.shape[1] and ocupado[y, x]:
                pontos[ponta] = pontos[ponta] + u * d
                break
    return np.array(pontos, np.float32)


def _parecido(rgb, nome, limite=40):
    return np.abs(rgb.astype(np.int16) - np.array(PALETA[nome])).max(axis=2) < limite


def _unir_pontas(caminhos, tapado, mm, alcance_mm=1.1, angulo_max=30):
    """Une linhas interrompidas por um traço que lhes passa por cima."""
    caminhos = [np.array(c, float) for c in caminhos]

    def sentido(c, inicio):
        d = c[0] - c[min(12, len(c) - 1)] if inicio else c[-1] - c[max(-13, -len(c))]
        return d / max(np.linalg.norm(d), 1e-9)

    while True:
        melhor = None
        pontas = [(i, s, c[0] if s else c[-1], sentido(c, s))
                  for i, c in enumerate(caminhos) for s in (True, False)]
        for m, (i, s, p, u) in enumerate(pontas):
            for j, t, q, v in pontas[m + 1:]:
                d = q - p
                n = np.linalg.norm(d)
                if i == j or n > alcance_mm * mm or n < 1e-6:
                    continue
                desvio = max(np.degrees(np.arccos(np.clip(u @ d / n, -1, 1))),
                             np.degrees(np.arccos(np.clip(-v @ d / n, -1, 1)))) if n > 4 else 0
                if desvio > angulo_max:
                    continue
                meio = [np.round(p + d * k / 8).astype(int) for k in range(2, 7)]
                if np.mean([tapado[y, x] for y, x in meio]) < 0.6:
                    continue
                valor = n + desvio / 5
                if melhor is None or valor < melhor[0]:
                    melhor = valor, i, s, j, t
        if melhor is None:
            return caminhos
        _, i, s, j, t = melhor
        a = caminhos[i][::-1] if s else caminhos[i]
        b = caminhos[j] if t else caminhos[j][::-1]
        n = max(int(np.linalg.norm(b[0] - a[-1])), 1)
        ponte = [a[-1] + (b[0] - a[-1]) * k / n for k in range(1, n)]
        caminhos = [c for k, c in enumerate(caminhos) if k not in (i, j)] + [np.vstack([a] + [ponte] * bool(ponte) + [b])]


def extrair_linhas_de_cor(rgb, nome, mm, minimo_mm=0.5, ignorar=None):
    """Linhas finas de uma cor: [(pontos do eixo, válidos, largura em mm)]."""
    cor = _parecido(rgb, nome)
    if ignorar is not None:
        cor &= ~ignorar
    # Uma mistura de duas cores vizinhas nunca chega à cor cheia.
    cheia = cv2.dilate(_parecido(rgb, nome, 14).astype(np.uint8), np.ones((3, 3), np.uint8)) > 0
    cor &= cheia
    disco = cv2.getStructuringElement(cv2.MORPH_ELLIPSE, (int(0.5 * mm) | 1,) * 2)
    cor &= ~(cv2.dilate(cv2.morphologyEx(cor.astype(np.uint8), cv2.MORPH_OPEN, disco), np.ones((5, 5), np.uint8)) > 0)
    cor = _sem_pequenos(cor, 0.02 * mm * mm + 4)
    caminhos, _ = _caminhos(cor)
    tapado = rgb.max(axis=2) < 110
    for outra in ("castanho", "azul", "verde"):
        if outra != nome:
            tapado |= _parecido(rgb, outra)
    tapado = cv2.dilate(tapado.astype(np.uint8), np.ones((5, 5), np.uint8)) > 0
    linhas = []
    for c in _unir_pontas([c for c in caminhos if len(c) >= 4], tapado, mm):
        comprido = np.linalg.norm(np.diff(c, axis=0), axis=1).sum()
        if comprido < minimo_mm * mm:
            continue
        pontos, esquerda, direita, validos = centrar(c[:, ::-1], rgb, PALETA[nome])
        larguras = esquerda + direita
        validos &= np.array([not tapado[int(round(y)), int(round(x))] for y, x in c])
        linhas.append((pontos, validos, float(np.median(larguras[validos] if validos.any() else larguras)) / mm))
    return linhas


def extrair_curvas_de_nivel(rgb, mm):
    """Curvas de nível (com o símbolo segundo a largura) e traços de declive."""
    linhas, declives = [], []
    todas = extrair_linhas_de_cor(rgb, "castanho", mm, minimo_mm=0.4)
    compridas = [np.array(p) for p, _, _ in todas if _comprimento(p) > 1.2 * mm]
    for pontos, validos, largura in todas:
        comprido = _comprimento(pontos)
        if comprido <= 1.2 * mm:
            # Traço curto encostado a uma curva: indica o lado que desce.
            declive = _declive(pontos, compridas, mm)
            if declive is not None:
                declives.append(declive)
                continue
        simbolo = next(s for limite, s in CURVAS_DE_NIVEL if largura < limite)
        linhas.append((simbolo, ajustar_linha(pontos, mm, validos)))
    return linhas, declives


def _declive(pontos, curvas, mm):
    """Posição e ângulo do traço de declive, se o traço curto sair de lado de uma curva."""
    if not 0.25 * mm < _comprimento(pontos) < 0.8 * mm:
        return None
    melhor = None
    for base, fim in ((pontos[0], pontos[-1]), (pontos[-1], pontos[0])):
        u = (fim - base) / max(np.linalg.norm(fim - base), 1e-9)
        for c in curvas:
            d = np.linalg.norm(c - base, axis=1)
            i = int(d.argmin())
            if d[i] > 0.3 * mm or not 4 < i < len(c) - 5:
                continue
            v = (c[i + 4] - c[i - 4]) / max(np.linalg.norm(c[i + 4] - c[i - 4]), 1e-9)
            if abs(u @ v) < 0.5 and (melhor is None or d[i] < melhor[0]):
                melhor = d[i], (*c[i], float(np.arctan2(u[1], u[0]) + np.pi / 2))
    return melhor and melhor[1]


def _comprimento(pontos):
    return float(np.linalg.norm(np.diff(np.asarray(pontos), axis=0), axis=1).sum())


def extrair_linhas_norte(rgb, mm, ignorar=None):
    """Linhas azuis: as retas e compridas são do norte magnético; as outras, água."""
    norte, agua = [], []
    for pontos, validos, _ in extrair_linhas_de_cor(rgb, "azul", mm, minimo_mm=0.8, ignorar=ignorar):
        a, b = pontos[0], pontos[-1]
        d = b - a
        n = np.linalg.norm(d)
        if n < 0.8 * mm:
            continue
        # Só os píxeis à vista contam: nos cruzamentos o eixo desvia-se.
        vistos = pontos[validos] if validos.sum() >= 5 else pontos
        dispersao = np.ptp(np.percentile(vistos[:, 0], [10, 90]))
        if dispersao < 0.08 * mm and abs(d[0]) < max(0.12 * mm, 0.03 * n):
            x = float(np.median(pontos[validos, 0] if validos.any() else pontos[:, 0]))
            norte.append([x, min(a[1], b[1]), max(a[1], b[1]), int(validos.sum())])
        else:
            agua.append(ajustar_linha(pontos, mm, validos))
    # O mesmo meridiano, interrompido por traços pretos, é uma só linha.
    norte.sort()
    grupos = np.cumsum([0] + [int(b[0] - a[0] > 0.1 * mm) for a, b in zip(norte, norte[1:])])
    # A posição do conjunto é mais certa do que a de cada bocado.
    certos = {}
    for g, (x, _, _, peso) in zip(grupos.tolist(), norte):
        certos.setdefault(g, []).append((peso, x))
    norte = [(max(certos[g])[1], y0, y1) for g, (_, y0, y1, _) in
             sorted(zip(grupos.tolist(), norte), key=lambda g: (g[0], g[1][1]))]
    escuro = rgb.max(axis=2) < 110
    linhas = []
    for x, y0, y1 in norte:
        falha = escuro[int(linhas[-1][2]) + 2:int(y0) - 1, int(round(x))] if linhas else np.zeros(0)
        if linhas and abs(linhas[-1][0] - x) < 0.1 * mm and (len(falha) < 1.2 * mm or falha.mean() > 0.5):
            linhas[-1][1:] = [min(linhas[-1][1], y0), max(linhas[-1][2], y1)]
        else:
            linhas.append([x, y0, y1])
    return [[(x, y0 - 1.5, 0), (x, y1 + 1.5, 0)] for x, y0, y1 in linhas], agua


def extrair_arvores(classes, mm):
    """Árvores pelo ponto branco no meio do verde: [(símbolo, x, y)]."""
    verde = classes == INDICE["verde"]
    arvores = []
    for r in regionprops(label(classes == INDICE["branco"], connectivity=1)):
        if not 0.012 * mm * mm < r.area < 0.8 * mm * mm or r.extent < 0.5:
            continue
        y0, x0, y1, x1 = r.bbox
        janela = (slice(max(y0 - 3, 0), y1 + 3), slice(max(x0 - 3, 0), x1 + 3))
        forma = np.zeros(verde[janela].shape, np.uint8)
        dy, dx = y0 - janela[0].start, x0 - janela[1].start
        forma[dy:dy + y1 - y0, dx:dx + x1 - x0] = r.image
        volta = (cv2.dilate(forma, np.ones((3, 3), np.uint8), iterations=3) > 0) & (forma == 0)
        if verde[janela][volta].mean() < 0.6:
            continue
        cy, cx = r.centroid
        arvores.append(("417" if r.area > 0.15 * mm * mm else "418", cx, cy))
    return arvores


def mascara_de_linhas(linhas, forma, largura):
    """Píxeis cobertos por linhas ou contornos já reconhecidos."""
    tela = np.zeros(forma, np.uint8)
    for pontos, fechada in linhas:
        p = np.round(np.array(achatar(pontos)) * 8).astype(np.int32)
        cv2.polylines(tela, [p], fechada, 1, int(np.ceil(largura)), cv2.LINE_8, 3)
    return tela > 0


def _circulo(contorno, erro_max=0.05):
    """Se o contorno for um círculo, devolve-o em quatro curvas de Bézier."""
    centro = (contorno.max(0) + contorno.min(0)) / 2
    d = np.linalg.norm(contorno - centro, axis=1)
    r = d.mean()
    if np.abs(d - r).max() > max(erro_max * r, 0.6):
        return None
    k, saida = 0.5523 * r, []
    for u in ((1, 0), (0, 1), (-1, 0), (0, -1)):
        u = np.array(u, float)
        v = np.array([-u[1], u[0]])
        p = centro + r * u
        saida += [(*p, CURVA), (*(p + k * v), 0), (*(centro + r * v + k * u), 0)]
    return saida


def _para_dentro(contorno, d):
    """Contorno de find_contours recuado d píxeis para o lado de valores altos."""
    volta = np.vstack([contorno[-3:], contorno, contorno[:3]])
    u = volta[6:] - volta[:-6]
    u = u / np.maximum(np.linalg.norm(u, axis=1), 1e-9)[:, None]
    # Em (x, y), os valores altos ficam à direita do sentido do contorno.
    return contorno + d * np.column_stack([-u[:, 1], u[:, 0]])


def extrair_roxas(rgb, base, mm):
    """Áreas temporárias ou fechadas (714), pelo eixo do seu contorno escuro."""
    dentro = _parecido(rgb, "roxo", 25)
    if not dentro.any():
        return []
    verde = _parecido(rgb, "verde", 90)
    aneis_verdes = cv2.dilate(verde.astype(np.uint8), np.ones((3, 3), np.uint8)) > 0
    # O roxo tem menos verde do que os outros dois tons; os cinzentos e o bege não.
    cor = rgb.astype(np.float32)
    quanto = (cor[:, :, 0] + cor[:, :, 2]) / 2 - cor[:, :, 1]
    perto = cv2.dilate(_sem_pequenos(dentro, 0.05 * mm * mm).astype(np.uint8), np.ones((7, 7), np.uint8)) > 0
    quanto = np.where(perto, np.minimum(quanto, 45), 0)
    nivel = 25
    # Uma linha azul ou castanha por cima não divide a área.
    quanto[perto & (base == INDICE["roxo"]) & (_parecido(rgb, "azul", 130) | _parecido(rgb, "castanho", 60))] = 45
    poligonos = []
    etiquetas = label(quanto > nivel, connectivity=1)
    for r in regionprops(etiquetas):
        if r.area < 0.15 * mm * mm:
            continue
        y0, x0, y1, x1 = r.bbox
        so_esta = cv2.dilate(np.pad(r.image, 1).astype(np.uint8), np.ones((3, 3), np.uint8)) > 0
        forma = np.where(so_esta, np.pad(quanto, 1)[y0:y1 + 2, x0:x1 + 2], 0)
        aneis = []
        for c in find_contours(forma, nivel):
            c = _para_dentro(c[:-1, ::-1], 0.05 * mm) + (x0 - 1, y0 - 1)
            if len(c) < mm:
                continue
            circulo = _circulo(c)
            if circulo:
                aneis.append(circulo)
                continue
            pontos = np.vstack([c, c[:1]])
            yx = np.clip(np.round(pontos[:, ::-1]).astype(int), 0, np.array(rgb.shape[:2]) - 1)
            livres = pontos[~aneis_verdes[yx[:, 0], yx[:, 1]]]  # sob uma árvore não se vê o contorno
            anel = regularizar(livres if len(livres) > 0.5 * len(pontos) else pontos, mm, tolerancia_mm=0.045)
            if len(anel) >= 3:
                aneis.append(anel)
        if aneis:
            aneis.sort(key=area, reverse=True)
            poligonos.append(aneis)
    return poligonos
