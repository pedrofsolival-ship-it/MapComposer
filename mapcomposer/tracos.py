"""Reconhecimento de linhas finas: bordos pretos, curvas de nível e linhas azuis."""

import cv2
import numpy as np
from scipy.ndimage import distance_transform_edt, median_filter
from scipy.spatial import cKDTree
from skimage.measure import find_contours, label, regionprops
from skimage.morphology import skeletonize

from .ajuste import Comparador
from .cores import INDICE, PALETA, classificar, preencher
from .curvas import ajustar_linha, centrar, tinta_no_ponto
from .formas import CURVA, achatar, area, regularizar
from .linhas import juntar, prolongar, tracar
from .omap import MURO_LISO, PONTO_DE_MURO
from .taludes import separar_taludes

SIMBOLO_POR_LARGURA = ("501.1", MURO_LISO, "515")
CURVAS_DE_NIVEL = ((0.18, "103"), (0.255, "101"), (9, "102"))  # largura máxima em mm
SEBES = (("verde", "410.1", 0.17), ("verde_60", "408.3", 0.10))  # com a largura mínima em mm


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


def extrair_bordos(rgb, desenhado, mm, minimo_mm=0.25, fina_mm=0.155, sob_arvores=None):
    """Linhas pretas que ainda não estão desenhadas por outro símbolo: [(símbolo, tipo, anel)].

    desenhado: máscara dos traços já representados (muros, edifícios, pilares...).
    fina_mm: largura até à qual uma linha é fina (501.1).
    sob_arvores: máscara das árvores, onde o castanho sobre o verde parece preto.
    """
    escuro = rgb.max(axis=2) < 90
    if sob_arvores is not None:
        escuro &= ~(sob_arvores & (rgb[:, :, 0].astype(int) - rgb[:, :, 2] > 18))
    if fina_mm > 0.16:
        # Em baixa resolução, um traço oblíquo tem píxeis a meio-tom: juntam-se os que tocam nos escuros.
        colorido = _parecido(rgb, "castanho", 70) | _parecido(rgb, "verde", 70) | _parecido(rgb, "azul", 90)
        fraco = (rgb.max(axis=2) < 150) & ~colorido & (distance_transform_edt(~desenhado) > 3)
        if sob_arvores is not None:
            fraco &= ~sob_arvores
        escuro |= fraco & (cv2.dilate(escuro.astype(np.uint8), np.ones((3, 3), np.uint8), iterations=2) > 0)
    resto = _sem_pequenos(escuro & ~desenhado, 0.2 * mm)
    caminhos, raio = _caminhos(resto)
    junto = distance_transform_edt(~desenhado) < 2.6  # orla dos traços já representados
    verde = cv2.dilate(_parecido(rgb, "verde", 70).astype(np.uint8), np.ones((5, 5), np.uint8)) > 0
    # O amarelo do terreno aberto não está longe do castanho, mas não tapa nada.
    castanho = _parecido(rgb, "castanho", 80) & ~_parecido(rgb, "terreno_aberto", 30)
    tapado = desenhado | verde | _parecido(rgb, "azul", 70) | (rgb.max(axis=2) < 130)
    caminhos = _continuar(caminhos, tapado, mm, castanho)
    tinta = tinta_no_ponto(rgb, PALETA["preto"])
    escuridao = np.clip(1 - rgb.max(axis=2).astype(np.float32) / 145, 0, 1)
    sem_certeza = desenhado | _parecido(rgb, "verde") | _parecido(rgb, "azul") | _parecido(rgb, "castanho")
    claridade = rgb.max(axis=2)
    linhas, medias = [], []
    for c in caminhos:
        pontos = np.array(c, float)[:, ::-1]
        encostado = np.mean([junto[q] for q in c])
        if encostado > 0.75 and 0.6 * mm <= len(pontos) < 1.5 * mm:
            continue  # o que sobra de um contorno que o ajuste alisou
        if len(pontos) < 0.6 * mm:
            degrau = _degrau(pontos, escuro, desenhado, mm) if len(pontos) < 0.3 * mm else None
            coto = _coto(c, resto, raio, mm, junto, verde)
            if coto is not None:
                linhas.append(("515", "linha", coto))
                continue
            if degrau is not None and encostado <= 0.9:
                linhas.append(("501.1", "linha", degrau))
            if degrau is not None or len(pontos) < 3 or encostado > 0.75:
                continue
        fechado = len(pontos) > 8 and np.abs(pontos[0] - pontos[-1]).max() <= 1
        centrados, esquerda, direita, validos = centrar(pontos, rgb, PALETA["preto"])
        medida = np.median(esquerda + direita)
        if 2 * np.median([raio[q] for q in c]) < 0.5 * medida and medida > 0.15 * mm:
            continue  # orla de um traço que já está desenhado
        larguras = (esquerda + direita) / mm
        sobre = np.array([junto[q] for q in c])  # onde passa por um traço já desenhado mede-se esse traço
        if sobre.any() and (~sobre).sum() >= 0.3 * mm:
            larguras = np.where(sobre, np.median(larguras[~sobre]), larguras)
        classe = _classes_de_largura(larguras, mm, fina_mm)
        if len(pontos) < 1.3 * mm:  # junto à base, a medida apanha o traço de onde o risco sai
            cheio = 2 * np.median([raio[q] for q in c]) / mm
            classe = np.minimum(classe, 0 if cheio < fina_mm - 0.03 else 1 if cheio < 0.27 else 2)
        trocos = _trocos(classe)
        for a, b in trocos:
            corte = slice(a, min(b + 1, len(centrados)))
            troco, inteiro = centrados[corte], len(trocos) == 1
            if not (inteiro and fechado):
                troco = _ate_ao_traco(prolongar(troco, raio) if inteiro else troco, desenhado, mm, claridade)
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
        linhas.append((MURO_LISO, "linha", linha))
        linhas += [(PONTO_DE_MURO, "ponto", [(*p, 0)]) for p in saliencias]
    return linhas


def fechar_vaos(rgb, poligonos, desenhado, mm, alcance_mm=(0.3, 0.9)):
    """Traços curtos entre as quinas de dois edifícios, que os contornos deles deixam por desenhar.

    poligonos: listas de anéis; desenhado: máscara dos traços já representados.
    """
    quinas = [p[:2] for aneis in poligonos for a in aneis for i, p in enumerate(a)
              if not any(len(a[i - k]) > 2 and int(a[i - k][2]) & 1 for k in (1, 2))]
    if len(quinas) < 2:
        return []
    quinas = np.array(quinas, float)
    escuro = rgb.max(axis=2) < 110
    limites = np.array(escuro.shape[::-1]) - 1
    candidatos = []
    for i, j in cKDTree(quinas).query_pairs(alcance_mm[1] * mm):
        n = np.linalg.norm(quinas[j] - quinas[i])
        if n < alcance_mm[0] * mm:
            continue
        x, y = np.round(np.clip(quinas[i] + (quinas[j] - quinas[i]) * np.linspace(0, 1, int(2 * n))[:, None], 0, limites)).astype(int).T
        meio = len(x) // 2
        if escuro[y, x].mean() > 0.9 and not desenhado[y[meio], x[meio]]:
            candidatos.append((n, i, j))
    usadas, linhas = set(), []
    for _, i, j in sorted(candidatos):
        if i not in usadas and j not in usadas:
            usadas |= {i, j}
            linhas.append([(*quinas[i], 0), (*quinas[j], 0)])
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


def _coto(caminho, resto, raio, mm, junto, verde):
    """Ponta curta e grossa de muro, encostada a um traço já desenhado."""
    y, x = caminho[len(caminho) // 2]
    if max(raio[q] for q in caminho) < 0.14 * mm or np.median([raio[q] for q in caminho]) < 0.12 * mm:
        return None
    m = int(0.8 * mm)
    y0, x0 = max(y - m, 0), max(x - m, 0)
    etiquetas = label(resto[y0:y + m, x0:x + m], connectivity=2)
    yy, xx = np.nonzero(etiquetas == etiquetas[y - y0, x - x0])
    # A ponta de um muro só toca nos outros traços numa extremidade; sob uma árvore não se vê o que é.
    if junto[yy + y0, xx + x0].mean() > 0.65 or verde[yy + y0, xx + x0].mean() > 0.4:
        return None
    (cx, cy), (a, b), angulo = cv2.minAreaRect(np.column_stack([xx + x0, yy + y0]).astype(np.float32))
    a, b, angulo = a + 1, b + 1, np.radians(angulo)
    # O lado com a espessura de um muro atravessa-o; se servirem os dois, conta o mais curto.
    if abs(a - 0.4 * mm) < abs(b - 0.4 * mm):
        a, b, angulo = b, a, angulo + np.pi / 2
    if not 0.32 * mm < b < 0.52 * mm or len(xx) < 0.75 * a * b or len(xx) < 0.3 * mm * a:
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


def _classes_de_largura(larguras, mm, fina_mm=0.155):
    """0: linha fina; 1: média; 2: grossa. Só conta o que muda de forma duradoura."""
    n = len(larguras)
    janela = min(max(int(0.4 * mm) | 1, 3), max(n - 1 + n % 2, 1))
    classe = np.digitize(median_filter(larguras, janela, mode="nearest"), (fina_mm, 0.31))
    for a, b in _trocos(classe):
        if b - a < 0.9 * mm and (a > 0 or b < n):
            # Os pontos redondos em cima de uma linha média não a interrompem.
            classe[a:b] = classe[a - 1] if a > 0 else classe[b]
    return classe


def _saliencias(pontos, esquerda, direita, mm):
    """Posições dos pontos ou meios pontos em cima da linha."""
    larga = (np.maximum(esquerda, direita) > 0.19 * mm).astype(int)
    achadas = []
    for a, b in _trocos(larga):
        if not larga[a] or not 0.25 * mm < b - a < 1.1 * mm:
            continue
        e, d = esquerda[a:b].max() / mm, direita[a:b].max() / mm
        # O ponto alarga o muro: um traço largo por igual, ou mal centrado, não tem saliências.
        if max(e, d) < 0.22 or (esquerda + direita)[a:b].max() < 0.31 * mm:
            continue
        achadas.append((pontos[a] + pontos[b - 1]) / 2)
    return achadas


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
                # As pontas dos traços são cortadas a direito e desviam o eixo: não contam na união.
                apara = int(0.15 * mm)
                cadeia = np.vstack([cadeia[:-apara], q[apara:]])
            cadeia = cadeia[::-1]
        tamanhos = [_comprimento(medias[j][1]) for j in membros]
        # Só dois traços: têm de ser iguais e ter a medida da norma (1,5 mm).
        par = len(membros) == 2 and max(tamanhos) < 1.2 * min(tamanhos) and 1.2 * mm < min(tamanhos) and max(tamanhos) < 1.8 * mm
        if len(membros) >= 3 or par:
            series.append((membros, cadeia))
        else:
            usados -= set(membros) - {i}
    dentro = {j for membros, _ in series for j in membros}
    return ([("506", "linha", ajustar_linha(c, mm, tolerancia_mm=0.05)) for _, c in series],
            [m for j, m in enumerate(medias) if j not in dentro])


def _trocos(classe):
    cortes = [0, *(np.nonzero(np.diff(classe))[0] + 1).tolist(), len(classe)]
    return list(zip(cortes, cortes[1:]))


def _ate_ao_traco(pontos, ocupado, mm, claridade, alcance_mm=(0.2, 0.36)):
    """Leva as pontas até ao traço já desenhado que está logo a seguir; mais longe, só por píxeis escurecidos."""
    minima = cv2.erode(claridade, np.ones((3, 3), np.uint8))
    pontos = [np.array(p, float) for p in pontos]
    for ponta, dentro in ((0, min(6, len(pontos) - 1)), (-1, max(-7, -len(pontos)))):
        u = pontos[ponta] - pontos[dentro]
        u = u / max(np.linalg.norm(u), 1e-9)
        for d in range(1, int(alcance_mm[1] * mm) + 1):
            x, y = np.round(pontos[ponta] + u * d).astype(int)
            if not (0 <= y < ocupado.shape[0] and 0 <= x < ocupado.shape[1]):
                break
            if ocupado[y, x]:
                pontos[ponta] = pontos[ponta] + u * (d + 0.06 * mm)
                break
            if d >= alcance_mm[0] * mm and minima[y, x] > 170:
                break
    return np.array(pontos, np.float32)


def _continuar(caminhos, tapado, mm, castanho, a_vista_mm=0.24, tapado_mm=1.0, angulo_max=25):
    """Une linhas interrompidas por um símbolo que lhes passa por cima ou por um píxel em falta."""
    caminhos = [c for c in caminhos if len(c) > 1]
    pontas = []
    for i, c in enumerate(caminhos):
        if len(c) < 5:
            continue
        for inicio in (True, False):
            p, q = (c[0], c[min(10, len(c) - 1)]) if inicio else (c[-1], c[max(-11, -len(c))])
            d = np.subtract(p, q).astype(float)
            pontas.append((i, inicio, np.array(p, float), d / max(np.linalg.norm(d), 1e-9)))
    if len(pontas) < 2:
        return caminhos
    sitios = np.array([p[2] for p in pontas])
    candidatos = []
    for a, b in cKDTree(sitios).query_pairs(tapado_mm * mm):
        (i, _, p, u), (j, _, q, v) = pontas[a], pontas[b]
        d = q - p
        n = np.linalg.norm(d)
        if i == j or n < 1.5:
            continue
        desvio = np.degrees(max(np.arccos(np.clip(u @ d / n, -1, 1)), np.arccos(np.clip(-v @ d / n, -1, 1))))
        # Num píxel ou dois, a direção da falha não diz nada: conta a das linhas.
        if desvio > angulo_max and not (n < max(4, a_vista_mm * mm) and -u @ v > 0.85):
            continue
        # As pontas dos próprios traços não contam como algo que tapa o intervalo.
        margem = min(0.15 * mm / n, 0.4)
        meio = np.array([np.round(p + d * k).astype(int) for k in np.linspace(margem, 1 - margem, 7)]).T
        # As curvas de nível passam por baixo do preto: só confundem num intervalo curto.
        meio = tapado[tuple(meio)] | (castanho[tuple(meio)] & (n < 0.35 * mm))
        if n > a_vista_mm * mm and np.mean(meio) < 0.7:
            continue
        candidatos.append((n + desvio / 5, a, b))
    par = {}
    for _, a, b in sorted(candidatos):
        if a not in par and b not in par:
            par[a], par[b] = b, a
    por_ponta = {(p[0], p[1]): k for k, p in enumerate(pontas)}
    usados, saida = set(), []

    def percorrer(i, inicio):
        total = []
        while i not in usados:
            usados.add(i)
            c = caminhos[i] if inicio else caminhos[i][::-1]
            if total:
                a, b = np.array(total[-1], float), np.array(c[0], float)
                n = int(np.abs(b - a).max())
                total += [tuple(int(v) for v in np.round(a + (b - a) * k / n)) for k in range(1, n)]
            total += c
            k = par.get(por_ponta.get((i, not inicio)))
            if k is None:
                break
            i, inicio = pontas[k][0], pontas[k][1]
        return total
    livres = [(i, s) for i in range(len(caminhos)) for s in (True, False) if por_ponta.get((i, s)) not in par]
    for i, s in livres + [(i, True) for i in range(len(caminhos))]:
        if i not in usados:
            saida.append(percorrer(i, s))
    return saida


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
        # Só interessam as pontas próximas; a ordem mantém-se para o desempate.
        perto = cKDTree([p for _, _, p, _ in pontas]).query_pairs(alcance_mm * mm + 1) if pontas else ()
        for a, b in sorted(perto):
            (i, s, p, u), (j, t, q, v) = pontas[a], pontas[b]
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


def extrair_linhas_de_cor(rgb, nome, mm, minimo_mm=0.5, ignorar=None, sob_arvores=None):
    """Linhas finas de uma cor: [(pontos do eixo, válidos, largura em mm)]."""
    cor = _parecido(rgb, nome)
    if ignorar is not None:
        cor &= ~ignorar
    # Uma mistura de duas cores vizinhas nunca chega à cor cheia.
    cheia = cv2.dilate(_parecido(rgb, nome, 14).astype(np.uint8), np.ones((3, 3), np.uint8)) > 0
    cor &= cheia
    # Um talude alto, com os seus riscos, é mais largo do que qualquer linha azul.
    disco = cv2.getStructuringElement(cv2.MORPH_ELLIPSE, (int((0.6 if nome == "castanho" else 0.5) * mm) | 1,) * 2)
    largo = cv2.dilate(cv2.morphologyEx(cor.astype(np.uint8), cv2.MORPH_OPEN, disco), np.ones((5, 5), np.uint8)) > 0
    cor &= ~largo
    cor = _sem_pequenos(cor, 0.02 * mm * mm + 4)
    caminhos, _ = _caminhos(cor)
    tapado = (rgb.max(axis=2) < 110) | largo
    for outra in ("castanho", "azul", "verde"):
        if outra != nome:
            tapado |= _parecido(rgb, outra)
    tapado = cv2.dilate(tapado.astype(np.uint8), np.ones((5, 5), np.uint8)) > 0
    alcance = 1.1
    if sob_arvores is not None:
        tapado |= sob_arvores
        alcance = 1.6
    linhas = []
    for c in _unir_pontas([c for c in caminhos if len(c) >= 4], tapado, mm, alcance):
        comprido = np.linalg.norm(np.diff(c, axis=0), axis=1).sum()
        if comprido < minimo_mm * mm:
            continue
        pontos, esquerda, direita, validos = centrar(c[:, ::-1], rgb, PALETA[nome])
        larguras = esquerda + direita
        validos &= np.array([not tapado[int(round(y)), int(round(x))] for y, x in c])
        linhas.append((pontos, validos, float(np.median(larguras[validos] if validos.any() else larguras)) / mm))
    return linhas


def extrair_sebes(rgb, mm):
    """Sebes estreitas: ([(símbolo, linha)], imagem sem elas)."""
    linhas, limpa = [], rgb
    for nome, simbolo, minima in SEBES:
        cor = _parecido(rgb, nome, 60).astype(np.uint8)
        # O anel de uma árvore não tem troços direitos com este comprimento.
        lado = int(1.25 * mm) | 1
        retas = np.zeros_like(cor)
        for angulo in np.radians(np.arange(0, 180, 7.5)):
            d = np.array([np.cos(angulo), np.sin(angulo)]) * (lado // 2)
            elemento = np.zeros((lado, lado), np.uint8)
            cv2.line(elemento, *(tuple(int(round(v)) for v in lado // 2 + s * d) for s in (-1, 1)), 1)
            retas |= cv2.morphologyEx(cor, cv2.MORPH_OPEN, elemento)
        if not retas.any():
            continue
        # Nos cantos, cada lado acaba antes de chegar ao outro.
        inteiras, retas = retas, cv2.dilate(retas, np.ones((int(0.3 * mm) | 1,) * 2, np.uint8)) & cor
        achadas, curtas, pontas = [], [], []
        for pontos, validos, largura in extrair_linhas_de_cor(rgb, nome, mm, minimo_mm=0.5, ignorar=retas == 0):
            yx = np.clip(np.round(pontos[:, ::-1]).astype(int), 0, np.array(cor.shape) - 1)
            if not minima < largura < 0.36 or inteiras[yx[:, 0], yx[:, 1]].mean() < 0.6:
                continue
            comprido = _comprimento(pontos)
            if comprido < 3 * mm and np.linalg.norm(pontos[0] - pontos[-1]) < 0.6 * comprido:
                continue  # a volta de uma árvore
            if comprido < 1.9 * mm and _cruzada(pontos, cor, mm):
                continue  # um x verde (419)
            if comprido > 1.1 * mm:
                achadas.append(ajustar_linha(pontos, mm, validos))
                pontas += [pontos[0], pontos[-1]]
            else:
                curtas.append((pontos, validos))
        # Um troço curto só é uma sebe quando continua outra.
        for pontos, validos in curtas:
            if pontas and min(np.linalg.norm(np.array(pontas) - p, axis=1).min() for p in (pontos[0], pontos[-1])) < 0.4 * mm:
                achadas.append(ajustar_linha(pontos, mm, validos))
        if not achadas:
            continue
        linhas += [(simbolo, linha) for linha in achadas]
        # Por baixo fica a cor de cada lado; as árvores encostadas mantêm-se.
        sob = mascara_de_linhas([(linha, False) for linha in achadas], rgb.shape[:2], 0.38 * mm)
        sob &= cv2.dilate(retas, np.ones((3, 3), np.uint8)) > 0
        classes = classificar(limpa)
        riscos = np.isin(classes, [INDICE[n] for n in ("preto", "castanho", "azul")])
        orla = cv2.dilate(sob.astype(np.uint8), np.ones((5, 5), np.uint8)) > 0
        fundo = preencher(classes, orla | riscos)
        certo = sob & ~riscos & (fundo < len(PALETA))
        limpa = limpa.copy()
        limpa[certo] = np.array(list(PALETA.values()), np.uint8)[fundo[certo]]
    return linhas, limpa


def _cruzada(pontos, cor, mm):
    """Verdadeiro se outro traço da mesma cor atravessar a linha perto do meio."""
    u = pontos[-1] - pontos[0]
    n = np.array([-u[1], u[0]]) / max(np.linalg.norm(u), 1e-9)
    for k in np.linspace(0.3, 0.7, 9):
        p = pontos[int(k * (len(pontos) - 1))]
        lados = [np.round(p + s * d * mm * n).astype(int) for s in (-1, 1) for d in (0.25, 0.4)]
        # Uma linha castanha pode tapar parte de um dos braços.
        if sum(0 <= x < cor.shape[1] and 0 <= y < cor.shape[0] and bool(cor[y, x]) for x, y in lados) >= 3:
            return True
    return False


def extrair_curvas_de_nivel(rgb, mm, sob_arvores=None):
    """Curvas de nível (com o símbolo segundo a largura) e traços de declive."""
    linhas, declives = [], []
    todas = extrair_linhas_de_cor(rgb, "castanho", mm, minimo_mm=0.4, sob_arvores=sob_arvores)
    taludes, todas = separar_taludes(todas, mm)
    no_bico = tinta_no_ponto(rgb, PALETA["castanho"], 0.105 * mm)
    linhas += [(s, ajustar_linha(p, mm, v)) for s, p, v in taludes]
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
        if simbolo == "102" and comprido < 4 * mm and largura < 0.285:
            simbolo = "101"  # num troço curto a medida é incerta, e as curvas mestras são compridas
        # As curvas de nível são lisas: só contam as quinas bem marcadas.
        linhas.append((simbolo, ajustar_linha(pontos, mm, validos, tinta=no_bico, lisa=True)))
    return linhas, declives


def extrair_elevacoes(rgb, mm):
    """Centros dos discos castanhos (109), mesmo com uma curva de nível por baixo: [(x, y)]."""
    cor = _parecido(rgb, "castanho").astype(np.uint8)
    disco = cv2.getStructuringElement(cv2.MORPH_ELLIPSE, (int(0.45 * mm) | 1,) * 2)
    achadas = []
    for r in regionprops(label(cv2.morphologyEx(cor, cv2.MORPH_OPEN, disco))):
        y, x = r.centroid
        if 0.18 < r.area / mm ** 2 < 0.65 and r.eccentricity < 0.6 and r.solidity > 0.88:
            achadas.append((float(x), float(y)))
    return achadas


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


def extrair_linhas_norte(rgb, mm, ignorar=None, sob_arvores=None):
    """Linhas azuis: as retas e compridas são do norte magnético; as outras, água."""
    norte, agua = [], []
    for pontos, validos, _ in extrair_linhas_de_cor(rgb, "azul", mm, minimo_mm=0.8, ignorar=ignorar, sob_arvores=sob_arvores):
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
    linhas = []
    for x, y0, y1 in norte:
        if linhas and linhas[-1][0] == x:
            linhas[-1][1:] = [min(linhas[-1][1], y0), max(linhas[-1][2], y1)]
        else:
            linhas.append([x, y0, y1])
    linhas = [t for x, y0, y1 in linhas for t in _trocos_do_meridiano(rgb, x, y0, y1, mm)]
    # O que corre em cima de um meridiano não é água.
    agua = [l for l in agua if not any(np.mean([abs(p[0] - x) < 0.2 * mm and y0 - 4 < p[1] < y1 + 4 for p in achatar(l)]) > 0.6
                                       for x, y0, y1 in linhas)]
    return [[(x, y0 - 1.5, 0), (x, y1 + 1.5, 0)] for x, y0, y1 in linhas], agua


def _trocos_do_meridiano(rgb, x, y0, y1, mm):
    """Troços de uma linha de norte em que há azul à vista ou um traço que o tapa: [(x, y0, y1)]."""
    meia = max(int(round(0.12 * mm)), 1)
    c = int(round(x))
    faixa = rgb[:, max(c - meia, 0):c + meia + 1]
    azul = _parecido(faixa, "azul", 90).any(axis=1)
    preto = (faixa.max(axis=2) < 110).any(axis=1)
    tapa = preto | _parecido(faixa, "verde", 60).any(axis=1) | _parecido(faixa, "castanho", 60).any(axis=1)
    linhas = np.nonzero(azul)[0]
    if not len(linhas):
        return [(x, y0, y1)]
    saida = []
    for a, b in zip(linhas, linhas):
        falha = tapa[saida[-1][2] + 1:a] if saida else None
        if saida and (len(falha) < 0.35 * mm or falha.mean() > (0.5 if len(falha) < 1.2 * mm else 0.85)):
            saida[-1][2] = b
        else:
            saida.append([x, a, b])
    return [tuple(t) for t in saida if t[2] - t[1] > 0.8 * mm and t[2] > y0 - 6 * mm and t[1] < y1 + 6 * mm]


def extrair_arvores(classes, mm, rgb=None):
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
    if rgb is None:
        return arvores
    # Em imagens de baixa resolução o centro tem poucos píxeis e não chega a branco.
    claro = (rgb[:, :, 0] > 95) & (rgb[:, :, 2] > 95)
    t = np.linspace(0, 2 * np.pi, 24, endpoint=False)
    for r in regionprops(label(claro, connectivity=1)):
        if not 3 <= r.area < 0.15 * mm * mm:
            continue
        cy, cx = r.centroid
        if any(np.hypot(x - cx, y - cy) < 0.4 * mm for _, x, y in arvores):
            continue
        y = np.round(cy + 0.25 * mm * np.sin(t)).astype(int)
        x = np.round(cx + 0.25 * mm * np.cos(t)).astype(int)
        if min(y.min(), x.min()) < 0 or y.max() >= verde.shape[0] or x.max() >= verde.shape[1]:
            continue
        if verde[y, x].mean() > 0.8:
            arvores.append(("418", cx, cy))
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
            if len(c) <= mm:
                continue
            c = _para_dentro(c[:-1, ::-1], 0.05 * mm) + (x0 - 1, y0 - 1)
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
