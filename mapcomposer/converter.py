"""Conversão de uma imagem num mapa OMAP."""

import argparse
from collections import Counter

import cv2
import numpy as np
from skimage.measure import find_contours

from . import omap
from .areas import extrair_areas
from .cores import INDICE, absorver_orlas, classificar, preencher, procurar_tinta, retirar_sobrepostos
from .encaixe import procurar_vegetacao
from .escadas import extrair_escadas, linha_da_escada, segue_a_norma, tracos_da_escada, unir_sob_escadas
from .escarpas import extrair_escarpas
from .formas import achatar
from .linhas import MURO_ESPESSO_MM, extrair_muros, muros_espessos
from .pantanos import extrair_pantanos
from .passagens import extrair_passagens
from .pilares import coberturas_pequenas, completar_coberturas, extrair_pilares
from .pontilhados import extrair_pontilhados
from .pontos import extrair_pontos, extrair_triangulos
from .preparar import preparar
from .significado import dar_significado
from .superficies import dividir, extrair_faixas, extrair_superficies
from .tanques import extrair_tanques
from .tramas import extrair_tramas
from .tracos import (extrair_arvores, extrair_bordos, extrair_curvas_de_nivel, extrair_elevacoes, extrair_linhas_norte,
                     extrair_pontos_de_muro, extrair_roxas, extrair_sebes, fechar_vaos,
                     mascara_de_linhas)


def abrir_imagem(caminho, recorte=None):
    bruta = cv2.imread(str(caminho), cv2.IMREAD_UNCHANGED)
    if bruta is None:
        raise ValueError(f"Não foi possível abrir a imagem: {caminho}")
    if recorte:
        x, y, largura, altura = recorte
        bruta = bruta[y:y + altura, x:x + largura]
        if not bruta.size:
            raise ValueError("O recorte fica fora da imagem.")
    if bruta.ndim == 2:
        return cv2.cvtColor(bruta, cv2.COLOR_GRAY2RGB)
    if bruta.shape[2] == 4:  # transparência sobre papel branco
        alfa = bruta[:, :, 3:].astype("uint16")
        bruta = ((bruta[:, :, :3] * alfa + 255 * (255 - alfa) + 127) // 255).astype("uint8")
    return cv2.cvtColor(bruta, cv2.COLOR_BGR2RGB)


def reconhecer(rgb, ppp, ppp_de_origem=None):
    """Devolve os objetos reconhecidos: (código, tipo, anéis em píxeis).

    ppp_de_origem: resolução antes de ampliar, que limita o rigor das espessuras.
    """
    mm = ppp / 25.4
    pantanos, rgb = extrair_pantanos(rgb, mm)
    tramas, rgb = extrair_tramas(rgb, mm)
    pontilhados, rgb = extrair_pontilhados(rgb, mm)
    passagens, rgb = extrair_passagens(rgb, mm)
    tanques, rgb = extrair_tanques(rgb, mm)
    escarpas, rgb = extrair_escarpas(rgb, mm)
    sebes, rgb = extrair_sebes(rgb, mm)
    classes = absorver_orlas(classificar(rgb))
    arvores, tapadas = _reunir_arvores(extrair_arvores(classes, mm, rgb), procurar_vegetacao(rgb, mm), mm)
    discos = _discos(arvores, classes.shape, mm)
    # Em baixa resolução, a orla das árvores inteiras também se confunde com uma área verde.
    base = retirar_sobrepostos(classes, mm, discos if (ppp_de_origem or ppp) < 400 else _discos(tapadas, classes.shape, mm))
    tinta = procurar_tinta(classes)
    quadrados, alongados, ocupado = extrair_pilares(rgb, classes, mm)
    pontos, sob_pontos = extrair_pontos(rgb, mm, rocha=classes == INDICE["cinzento_35"])
    triangulos, sob_triangulos = extrair_triangulos(rgb, mm)
    _limpar_sob_pontos(base, pontos, mm)
    escadas = extrair_escadas(rgb, mm, sob_triangulos)
    unir_sob_escadas(base, escadas, mm)
    # Os restos de um ponto cinzento atrás de uma árvore não são um edifício.
    base = _sem_restos(base, discos, mm)
    com_coberturas = completar_coberturas(base, ocupado, mm)
    coberturas = extrair_areas(com_coberturas, "cobertura", mm, minimo_mm2=0.1, esquadria=True, detalhe_mm=0.09,
                               tinta=tinta, largura_mm=0.1, classes_visiveis=classes, rgb=rgb)
    abertos = extrair_areas(base, "terreno_aberto", mm, tapar_mm2=1.5, alisar_mm=0.4,
                            tolerancia_mm=0.1, esquadria=True, tinta=tinta,
                            classes_visiveis=classes, rgb=rgb)
    edificios = extrair_areas(base, "edificio", mm, esquadria=True, detalhe_mm=0.09,
                              tinta=tinta, classes_visiveis=classes, rgb=rgb)
    ocupado = ocupado | sob_triangulos
    sem_pilares = _sem_simbolos(np.where(ocupado, INDICE["cobertura"], classes), pontos, sob_pontos, mm)
    muros = extrair_muros(sem_pilares, mm, tinta=tinta, rgb=rgb)
    espessos = muros_espessos(muros, sem_pilares, mm)

    coberturas = [_encostar(p, edificios, 0.17 * mm) for p in coberturas]
    coberturas += [[a] for a in coberturas_pequenas(classes, _cheios(coberturas, classes.shape), mm)]
    mapa = dividir(com_coberturas, mm)
    # O que nenhum edifício, cobertura ou terreno aberto chegou a tapar fica com a cor do lado.
    tapado = _cheios(edificios + coberturas + abertos, mapa.shape)
    vazio = np.isin(mapa, [INDICE[n] for n in ("edificio", "cobertura", "terreno_aberto")])
    remendos = []
    for nome, simbolo in (("edificio", "521.3"), ("cobertura", "522.3")):
        remendos += [(simbolo, "area", [p]) for p in _falhas((com_coberturas == INDICE[nome]) & ~tapado, mm)]
    if not vazio.all():
        vizinho = preencher(mapa, vazio)
        mapa = np.where(vazio & ~tapado, vizinho, mapa)
    amarelas, faixa = extrair_faixas(classes, discos, mm, "terreno_aberto", _cheios(abertos, mapa.shape))
    mapa = np.where(faixa, INDICE["terreno_aberto"], mapa).astype(np.uint8)
    # As coberturas e as áreas interditas estreitas perdem-se na divisão por superfícies.
    rocha = cv2.dilate((mapa == INDICE["cinzento_35"]).astype(np.uint8), np.ones((9, 9), np.uint8)) > 0
    sem_rocha = np.where(rocha & np.isin(classes, [INDICE["cobertura"], INDICE["cinzento_35"]]), INDICE["pavimento"], classes)
    estreitas, _ = extrair_faixas(sem_rocha, discos, mm, "cobertura", _cheios(coberturas + edificios, mapa.shape),
                                   compridas=False)
    remendos += [("522.3", "area", p) for p in estreitas]
    _, faixa = extrair_faixas(classes, discos, mm, "area_interdita", mapa == INDICE["area_interdita"],
                              compridas=False)
    mapa = np.where(faixa, INDICE["area_interdita"], mapa).astype(np.uint8)
    superficies = extrair_superficies(mapa, mm, tinta=tinta, classes=classes)
    objetos = [(s, "area", p) for s, p in superficies if s not in ("401", "714")]
    objetos += [(s, "area", p) for s, p in tramas + pantanos + passagens]
    objetos += [(s, "linha", [l]) for s, l in sebes + pontilhados]
    objetos += [("302.6", "linha", [l]) for l in tanques]
    objetos += [("410", "area", p) for p in extrair_faixas(classes, discos, mm, compridas=False)[0]]
    objetos += remendos
    objetos += [("401", "area", p) for p in abertos + amarelas]
    objetos += [("522", "area", p) for p in coberturas]
    objetos += [("521", "area", p) for p in edificios]
    objetos += [("714", "area", p) for p in extrair_roxas(rgb, base, mm)]
    # O miolo de uma cruz também lembra um triângulo.
    triangulos = [t for t in triangulos if all(np.hypot(*(np.mean(t, axis=0)[:2] - (x, y))) > 0.7 * mm
                                            for s, x, y, _ in pontos if s == "531")]
    objetos += [_triangulo(t, mm) for t in triangulos]
    objetos += [("522.1", "ponto", [[p]]) for p in quadrados]
    objetos += [(omap.PILAR_ALONGADO, "linha", [l]) for l in alongados]
    objetos += [("515", "linha", [l]) for l in muros]
    for e in escadas:
        if segue_a_norma(e, mm):
            objetos.append((omap.codigo_da_escada(e[2]), "linha", [linha_da_escada(e, mm)]))
        else:
            objetos += [("501.1", "linha", [t]) for t in tracos_da_escada(e, mm)]

    # Linhas finas: só as que nenhum dos símbolos anteriores já desenha.
    desenhado = ocupado > 0
    for linhas, largura in (([(a, True) for p in edificios for a in p], 0.14),
                            ([(a, True) for p in coberturas for a in p], 0.10),
                            ([(l, False) for l, e in zip(muros, espessos) if not e], 0.40),
                            ([(l, False) for l, e in zip(muros, espessos) if e], MURO_ESPESSO_MM + 0.04),
                            ([(t, False) for e in escadas for t in tracos_da_escada(e, mm)], 0.10)):
        desenhado = desenhado | mascara_de_linhas(linhas, classes.shape, (largura + 0.08) * mm)
    vaos = fechar_vaos(rgb, edificios + coberturas, desenhado, mm)
    desenhado = desenhado | mascara_de_linhas([(l, False) for l in vaos], classes.shape, 0.18 * mm)
    bordos = extrair_bordos(rgb, desenhado | sob_pontos, mm,
                            fina_mm=0.155 if (ppp_de_origem or ppp) > 400 else 0.18, sob_arvores=discos)
    objetos += [(s, tipo, [l]) for s, tipo, l in bordos]
    redondos = [l[0][:2] for _, tipo, l in bordos if tipo == "ponto"]
    objetos += [(omap.PONTO_DE_MURO, "ponto", [[(x, y, 0)]])
                for x, y in extrair_pontos_de_muro(rgb, desenhado | sob_pontos, mm)
                if all(np.hypot(x - a, y - b) > 0.4 * mm for a, b in redondos)]
    curvas, declives = extrair_curvas_de_nivel(rgb, mm, discos)
    objetos += [(s, "linha", [l]) for s, l in curvas]
    objetos += [("101.1", "ponto", [[p]]) for p in declives]
    objetos += [("109", "ponto", [[(x, y, 0)]]) for x, y in extrair_elevacoes(rgb, mm)]
    norte, agua = extrair_linhas_norte(rgb, mm, sob_pontos, discos)
    objetos += [("601.5", "linha", [l]) for l in norte]
    agua = _ate_aos_tanques(_fora_da_agua(agua, classes, mm), tanques, classes.shape, mm)
    objetos += [(_curso_de_agua(l, rgb, mm), "linha", [l]) for l in agua]
    objetos += [(s, "ponto", [[(x, y, 0)]]) for s, x, y in arvores]
    # Os restos de uma árvore não são vegetação intransponível.
    objetos = [o for o in objetos if o[0] != "410" or not _e_resto_de_arvore(o[2][0], arvores, mm)]
    objetos += [(s, "ponto", [[(x, y, a)]]) for s, x, y, a in pontos]
    objetos = dar_significado(objetos, rgb, mm)
    objetos += [("202.1", "linha", [l]) for l in escarpas]
    objetos += [("501.1", "linha", [l]) for l in vaos]  # só agora, para não passarem por riscos de um muro
    grossas = [o[2][0] for o in objetos if o[0] == "515"]
    muralhas = {id(l) for l, e in zip(grossas, muros_espessos(grossas, sem_pilares, mm)) if e}
    objetos = [(omap.MURALHA, *o[1:]) if o[0] == "515" and id(o[2][0]) in muralhas else o for o in objetos]
    objetos = [n for o in objetos for n in _abrir_contorno(o, rgb, classes, mm)]
    return [(s, t, _passar_a_margem(p, rgb.shape) if t == "area" else p) for s, t, p in objetos]


def _triangulo(cantos, mm):
    """Um triângulo com 1,2 mm de lado é um grupo de blocos de pedra (207); os menores são entradas de passagens."""
    p = np.array([c[:2] for c in cantos])
    lado = np.linalg.norm(p - np.roll(p, 1, axis=0), axis=1).mean()
    if 1.05 * mm < lado < 1.35 * mm:
        return "207", "ponto", [[(*p.mean(axis=0), 0)]]
    return omap.TRIANGULO, "area", [cantos]


def _curso_de_agua(linha, rgb, mm):
    """305 se a linha azul não tiver intervalos; 306, tracejada, se os tiver ou não houver como saber."""
    p = np.array(achatar(linha))
    n = np.linalg.norm(np.diff(p, axis=0), axis=1)
    if n.sum() < 2.3 * mm:  # mais do que um traço (1,87 mm) e um intervalo (0,37 mm)
        return "306"
    s = np.concatenate([[0], np.cumsum(n)])
    t = np.arange(2, s[-1] - 2)
    x, y = (np.clip(np.interp(t, s, p[:, k]).round().astype(int), 0, rgb.shape[1 - k] - 1) for k in (0, 1))
    cor = rgb[y, x].astype(int)
    vazio = (cor[:, 2] - cor[:, 0] < 60) & (cor.max(axis=1) > 150)
    return "306" if vazio.mean() > 0.04 else "305"


def _ate_aos_tanques(linhas, tanques, forma, mm, alcance_mm=0.45):
    """Uma linha de água entre dois tanques acaba na margem deles."""
    if not tanques:
        return linhas
    margem = mascara_de_linhas([(t, False) for t in tanques], forma, 0.18 * mm)
    saida = []
    for linha in linhas:
        linha = list(linha)
        for ponta, antes in ((0, 1), (-1, -2)):
            p, q = (np.array(linha[k][:2], float) for k in (ponta, antes))
            u = (p - q) / max(np.linalg.norm(p - q), 1e-9)
            for d in range(1, int(alcance_mm * mm) + 1):
                x, y = np.clip(np.round(p + u * d).astype(int), 0, np.array(forma[::-1]) - 1)
                if margem[y, x]:
                    linha[ponta] = (*(p + u * (d + 0.06 * mm)), linha[ponta][2])
                    break
        saida.append(linha)
    return saida


def _fora_da_agua(linhas, classes, mm):
    """A transição entre o azul de uma área de água e um traço preto não é uma linha de água."""
    agua = (classes == INDICE["azul_agua"]).astype(np.uint8)
    # Em baixa resolução, uma linha azul estreita também pode ter essa cor.
    agua = cv2.morphologyEx(agua, cv2.MORPH_OPEN, np.ones((int(0.4 * mm) | 1,) * 2, np.uint8))
    perto = cv2.dilate(agua, np.ones((9, 9), np.uint8)) > 0
    if not perto.any():
        return linhas
    ficam = []
    for linha in linhas:
        p = np.clip(np.round(np.array(achatar(linha))[:, :2]).astype(int), 0, np.array(classes.shape[::-1]) - 1)
        if perto[p[:, 1], p[:, 0]].mean() < 0.5:
            ficam.append(linha)
    return ficam


def _reunir_arvores(inteiras, encaixadas, mm):
    """Junta as árvores inteiras às que só se veem em parte: (todas, as que faltavam)."""
    novas = []
    for simbolo, x, y, _ in encaixadas:
        iguais = [a for a in inteiras if np.hypot(a[1] - x, a[2] - y) < 0.5 * mm]
        colado = simbolo == "418" and any(np.hypot(a[1] - x, a[2] - y) < (0.62 if a[0] == "418" else 0.85) * mm for a in inteiras)
        if colado or any(a[0] == simbolo for a in iguais):
            continue
        inteiras = [a for a in inteiras if a not in iguais]
        novas.append((simbolo, x, y))
    return inteiras + novas, novas


def _sem_restos(base, discos, mm):
    """Retira das classes os bocadinhos de edifício que estão quase todos debaixo de árvores."""
    edificio = (base == INDICE["edificio"]).astype(np.uint8)
    n, etiquetas, medidas, _ = cv2.connectedComponentsWithStats(edificio, connectivity=4)
    sob = np.bincount(etiquetas[discos], minlength=n)
    restos = (medidas[:, 4] < 0.6 * mm * mm) & (sob > 0.35 * medidas[:, 4])
    restos[0] = False
    tirar = restos[etiquetas]
    return np.where(tirar, preencher(base, tirar | (base == INDICE["preto"])), base) if tirar.any() else base


def _discos(arvores, forma, mm):
    tela = np.zeros(forma, np.uint8)
    for simbolo, x, y in arvores:
        raio = {"417": 0.72, "418": 0.46, "419": 0.9}[simbolo]
        cv2.circle(tela, (int(round(x)), int(round(y))), int(round(raio * mm)), 1, -1)
    return tela > 0


def _sem_simbolos(classes, pontos, sob_pontos, mm):
    """Retira das classes o preto dos símbolos pontuais, sem cortar os muros em que tocam."""
    preto = classes == INDICE["preto"]
    lado = max(3, int(round(0.32 * mm)))
    muros = cv2.morphologyEx(preto.astype(np.uint8), cv2.MORPH_OPEN,
                             cv2.getStructuringElement(cv2.MORPH_ELLIPSE, (lado, lado)))
    for _, x, y, _ in pontos:
        cv2.circle(muros, (int(round(x)), int(round(y))), int(round(0.45 * mm)), 0, -1)
    tirar = sob_pontos & (muros == 0)
    return np.where(tirar, preencher(classes, tirar | preto), classes) if tirar.any() else classes


def _e_resto_de_arvore(anel, arvores, mm):
    p = np.array(achatar(anel))
    return any(np.hypot(p[:, 0] - x, p[:, 1] - y).max() < 0.8 * mm for _, x, y in arvores)


def _abrir_contorno(objeto, rgb, classes, mm):
    """Um edifício ou uma cobertura cortados pelo limite do mapa não têm contorno nesse lado."""
    partes = {"521": ("521.3", "521.4"), "522": ("522.3", "522.4")}
    if objeto[0] not in partes:
        return [objeto]
    altura, largura = classes.shape

    def sem_traco(lado):
        p = np.array(achatar(lado))[:, :2]
        n = max(int(np.linalg.norm(np.diff(p, axis=0), axis=1).sum()), 2)
        if n < 0.5 * mm:
            return False
        t = np.concatenate([[0], np.cumsum(np.linalg.norm(np.diff(p, axis=0), axis=1))])
        s = np.linspace(0, t[-1], n)
        x, y = np.interp(s, t, p[:, 0]), np.interp(s, t, p[:, 1])
        u = p[-1] - p[0]
        normal = np.array([-u[1], u[0]]) / max(np.linalg.norm(u), 1e-9)

        def ver(d):
            return (np.clip(np.round(y + d * normal[1]).astype(int), 0, altura - 1),
                    np.clip(np.round(x + d * normal[0]).astype(int), 0, largura - 1))
        escuro = np.min([rgb[ver(d)].max(axis=1) for d in range(-3, 4)], axis=0) < 110
        fora = max((classes[ver(d)] == INDICE["branco"]).mean() for d in (-0.35 * mm, 0.35 * mm))
        return escuro.mean() < 0.25 and fora > 0.7

    linhas, aberto = [], False
    for anel in objeto[2]:
        n, i, lados = len(anel), 0, []
        while i < n:
            passo = 3 if len(anel[i]) > 2 and int(anel[i][2]) & 1 else 1
            lados.append([anel[j % n] for j in range(i, i + passo + 1)])
            i += passo
        vazios = [sem_traco(lado[:-1] + [(*lado[-1][:2], 0)]) for lado in lados]
        if not any(vazios):
            linhas.append([*anel, (*anel[0][:2], 0)])
            continue
        aberto = True
        inicio = vazios.index(True) + 1
        atual = []
        for k in range(len(lados)):
            j = (inicio + k) % len(lados)
            if vazios[j]:
                if atual:
                    linhas.append(atual)
                atual = []
                continue
            atual = (atual[:-1] if atual else []) + lados[j][:-1] + [(*lados[j][-1][:2], 0)]
        if atual:
            linhas.append(atual)
    if not aberto:
        return [objeto]
    cheio, contorno = partes[objeto[0]]
    return [(cheio, "area", objeto[2])] + [(contorno, "linha", [l]) for l in linhas]


def _encostar(aneis, vizinhos, alcance):
    """Um lado comum a duas áreas é uma só linha: os vértices passam para a do vizinho."""
    lados = []
    for poligono in vizinhos:
        for anel in poligono:
            p = np.array(achatar(anel), float)
            lados.append(np.hstack([p, np.roll(p, -1, axis=0)]))
    if not lados:
        return aneis
    lados = np.vstack(lados)
    a, v = lados[:, :2], lados[:, 2:] - lados[:, :2]
    tamanhos = np.maximum((v ** 2).sum(1), 1e-9)

    def lado_comum(p, q):
        """A reta do vizinho que passa por cima do lado p-q, ou a do próprio lado."""
        p, q = np.array(p[:2], float), np.array(q[:2], float)
        n = np.linalg.norm(q - p)
        u = (q - p) / max(n, 1e-9)
        if n > 3 * alcance:
            comprido = np.sqrt(tamanhos)
            paralelo = np.abs(v[:, 0] * u[1] - v[:, 1] * u[0]) / comprido < 0.08
            normal = np.array([-u[1], u[0]])
            s0, s1 = (a - p) @ u, (a + v - p) @ u
            comum = np.minimum(np.maximum(s0, s1), n) - np.maximum(np.minimum(s0, s1), 0)
            # Distância entre as duas retas a meio do troço comum.
            meio = (np.minimum(np.maximum(s0, s1), n) + np.maximum(np.minimum(s0, s1), 0)) / 2
            t = np.divide(meio - s0, s1 - s0, out=np.zeros(len(a)), where=np.abs(s1 - s0) > 1e-9)
            longe = np.abs((a + t[:, None] * v - p) @ normal)
            serve = paralelo & (longe < alcance) & (comum > 0.5 * n)
            if serve.any():
                k = int(np.argmax(np.where(serve, comum, -1)))
                w = v[k] / comprido[k]
                return a[k], w if w @ u > 0 else -w
        return p, u

    def novo(p):
        x = np.array(p[:2], float)
        d = np.linalg.norm(a - x, axis=1)
        if d.min() < alcance:
            return (*a[d.argmin()], *p[2:])
        t = np.clip(((x - a) * v).sum(1) / tamanhos, 0, 1)
        pe = a + t[:, None] * v
        d = np.linalg.norm(pe - x, axis=1)
        return (*pe[d.argmin()], *p[2:]) if d.min() < alcance else p

    saida = []
    for anel in aneis:
        controlo = {k for i, p in enumerate(anel) if len(p) > 2 and p[2] for k in (i, i + 1, i + 2, (i + 3) % len(anel))}
        if not controlo and len(anel) > 2:
            retas = [lado_comum(p, q) for p, q in zip(anel, anel[1:] + anel[:1])]
            ajustado = []
            for i, p in enumerate(anel):
                (c, u), (d, w) = retas[i - 1], retas[i]
                det = u[0] * w[1] - u[1] * w[0]
                x = c + u * ((d - c)[0] * w[1] - (d - c)[1] * w[0]) / det if abs(det) > 0.15 else np.array(p[:2])
                ajustado.append((*x, *p[2:]) if np.linalg.norm(x - p[:2]) < 2 * alcance else p)
            anel = ajustado
        saida.append([p if i in controlo else novo(p) for i, p in enumerate(anel)])
    return saida


def _cheios(poligonos, forma):
    tela = np.zeros(forma, np.uint8)
    for aneis in poligonos:
        aneis = [np.array(achatar(a)) for a in aneis]
        todos = np.vstack(aneis)
        x0, y0 = np.maximum(np.floor(todos.min(0)).astype(int) - 1, 0)
        x1, y1 = np.maximum(np.ceil(todos.max(0)).astype(int) + 2, (x0 + 1, y0 + 1))
        janela = tela[y0:y1, x0:x1]
        local = np.zeros(janela.shape, np.uint8)
        cv2.fillPoly(local, [np.round((a - (x0, y0)) * 16).astype(np.int32) for a in aneis], 1, shift=4)
        janela |= local
    return tela > 0


def _falhas(visivel, mm, minimo_mm2=0.02):
    """Contornos dos bocados de cor que ficaram à vista entre dois polígonos."""
    limpa = cv2.morphologyEx(visivel.astype(np.uint8), cv2.MORPH_OPEN, np.ones((2, 2), np.uint8))
    _, etiquetas, medidas, _ = cv2.connectedComponentsWithStats(limpa, connectivity=4)
    saida = []
    for i in np.nonzero(medidas[:, 4] >= minimo_mm2 * mm * mm)[0]:
        x, y, w, h, _ = medidas[i]
        if i == 0 or min(x, y) == 0 or x + w == visivel.shape[1] or y + h == visivel.shape[0]:
            continue
        # Prolonga-se um píxel, para baixo do traço preto que o cerca.
        mancha = cv2.dilate(np.pad((etiquetas[y:y + h, x:x + w] == i).astype(np.uint8), 2), np.ones((3, 3), np.uint8))
        contorno = max(find_contours(mancha.astype(float), 0.5), key=len)
        pontos = cv2.approxPolyDP(contorno[:-1, ::-1].astype(np.float32), 0.6, True)[:, 0]
        if len(pontos) >= 3:
            saida.append([(float(a) + x - 2, float(b) + y - 2, 0) for a, b in pontos])
    return saida


def _limpar_sob_pontos(base, pontos, mm):
    """Por baixo de um símbolo em anel continua a cor que se vê dentro dele."""
    for simbolo, x, y, _ in pontos:
        if simbolo not in ("526", "530"):
            continue
        t = np.linspace(0, 2 * np.pi, 16, endpoint=False)
        vistos = base[np.round(y + 0.19 * mm * np.sin(t)).astype(int), np.round(x + 0.19 * mm * np.cos(t)).astype(int)]
        cor = int(np.bincount(vistos).argmax())
        if cor != INDICE["preto"]:
            tela = np.zeros(base.shape, np.uint8)
            cv2.circle(tela, (int(round(x)), int(round(y))), int(round(0.62 * mm)), 1, -1)
            base[tela > 0] = cor


def _passar_a_margem(aneis, forma, folga=2.6, avanco=8):
    """As áreas cortadas pela margem da imagem continuam para fora, para não ganharem lá contorno."""
    def saida(p, q):
        """Para onde sai o lado p-q, se estiver em cima de uma margem."""
        for eixo, limite in ((0, forma[1] - 1), (1, forma[0] - 1)):
            for alvo, sentido in ((0, -1), (limite, 1)):
                if abs(p[eixo] - alvo) < folga and abs(q[eixo] - alvo) < folga:
                    return eixo, sentido * avanco
        return None

    novos = []
    for anel in aneis:
        novo, i = [], 0
        while i < len(anel):
            passo = 3 if len(anel[i]) > 2 and anel[i][2] else 1
            p, q = anel[i], anel[(i + passo) % len(anel)]
            fora = saida(p, q) if np.hypot(p[0] - q[0], p[1] - q[1]) > 1 else None
            if fora is None:
                novo += anel[i:i + passo]
            else:
                novo.append((p[0], p[1], 0))
                for r in (p, q):
                    r = [r[0], r[1], 0]
                    r[fora[0]] += fora[1]
                    novo.append(tuple(r))
            i += passo
        novos.append(novo)
    return novos


def main():
    a = argparse.ArgumentParser(prog="mapcomposer", description=__doc__)
    a.add_argument("imagem")
    a.add_argument("destino", help="ficheiro .omap a criar")
    a.add_argument("--simbolos", required=True, help="conjunto de símbolos .omap (ISSprOM)")
    a.add_argument("--ppp", type=float, required=True, help="resolução em pontos por polegada")
    a.add_argument("--escala", type=int, default=4000)
    a.add_argument("--recorte", type=int, nargs=4, metavar=("X", "Y", "LARGURA", "ALTURA"))
    o = a.parse_args()
    rgb, ppp, sem_par = preparar(abrir_imagem(o.imagem), o.ppp, o.recorte)
    for cor, n in sem_par:
        print(f"Aviso: cor {cor} sem símbolo correspondente ({n} píxeis).")
    objetos = reconhecer(rgb, ppp, o.ppp)
    omap.escrever(o.simbolos, o.destino, objetos, ppp, o.escala)
    for codigo, n in sorted(Counter(c for c, _, _ in objetos).items()):
        print(f"{codigo}: {n}")


if __name__ == "__main__":
    main()
