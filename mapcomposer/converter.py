"""Conversão de uma imagem num mapa OMAP."""

import argparse
from collections import Counter

import cv2
import numpy as np

from . import omap
from .areas import extrair_areas
from .cores import INDICE, classificar, procurar_tinta, retirar_sobrepostos
from .linhas import extrair_muros
from .pilares import completar_coberturas, extrair_pilares
from .pontos import extrair_pontos
from .superficies import dividir, extrair_superficies
from .tracos import (extrair_arvores, extrair_bordos, extrair_curvas_de_nivel, extrair_linhas_norte, extrair_roxas,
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


def reconhecer(rgb, ppp):
    """Devolve os objetos reconhecidos: (código, tipo, anéis em píxeis)."""
    mm = ppp / 25.4
    classes = classificar(rgb)
    base = retirar_sobrepostos(classes, mm)
    tinta = procurar_tinta(classes)
    quadrados, alongados, ocupado = extrair_pilares(rgb, classes, mm)
    pontos, sob_pontos = extrair_pontos(rgb, mm)
    _limpar_sob_pontos(base, pontos, mm)
    com_coberturas = completar_coberturas(base, ocupado, mm)
    coberturas = extrair_areas(com_coberturas, "cobertura", mm, minimo_mm2=0.1, esquadria=True,
                               tinta=tinta, largura_mm=0.1, classes_visiveis=classes, rgb=rgb)
    abertos = extrair_areas(base, "terreno_aberto", mm, tapar_mm2=1.5, alisar_mm=0.4,
                            tolerancia_mm=0.1, esquadria=True, tinta=tinta,
                            classes_visiveis=classes, rgb=rgb)
    edificios = extrair_areas(base, "edificio", mm, esquadria=True,
                              tinta=tinta, classes_visiveis=classes, rgb=rgb)
    sem_pilares = np.where(ocupado, INDICE["cobertura"], classes)
    muros = extrair_muros(sem_pilares, mm, tinta=tinta, rgb=rgb)

    superficies = extrair_superficies(dividir(com_coberturas, mm), mm, tinta=tinta)
    objetos = [(s, "area", p) for s, p in superficies if s not in ("401", "714")]
    objetos += [("401", "area", p) for p in abertos]
    objetos += [("522", "area", p) for p in coberturas]
    objetos += [("521", "area", p) for p in edificios]
    objetos += [("714", "area", p) for p in extrair_roxas(rgb, base, mm)]
    objetos += [("522.1", "ponto", [[p]]) for p in quadrados]
    objetos += [(omap.PILAR_ALONGADO, "linha", [l]) for l in alongados]
    objetos += [("515", "linha", [l]) for l in muros]

    # Linhas finas: só as que nenhum dos símbolos anteriores já desenha.
    desenhado = ocupado > 0
    for linhas, largura in (([(a, True) for p in edificios for a in p], 0.14),
                            ([(a, True) for p in coberturas for a in p], 0.10),
                            ([(l, False) for l in muros], 0.40)):
        desenhado = desenhado | mascara_de_linhas(linhas, classes.shape, (largura + 0.08) * mm)
    objetos += [(s, tipo, [l]) for s, tipo, l in extrair_bordos(rgb, desenhado | sob_pontos, mm)]
    curvas, declives = extrair_curvas_de_nivel(rgb, mm)
    objetos += [(s, "linha", [l]) for s, l in curvas]
    objetos += [("101.1", "ponto", [[p]]) for p in declives]
    norte, agua = extrair_linhas_norte(rgb, mm, sob_pontos)
    objetos += [("601.5", "linha", [l]) for l in norte]
    objetos += [("306", "linha", [l]) for l in agua]
    objetos += [(s, "ponto", [[(x, y, 0)]]) for s, x, y in extrair_arvores(classes, mm)]
    objetos += [(s, "ponto", [[(x, y, a)]]) for s, x, y, a in pontos]
    return [(s, t, _passar_a_margem(p, rgb.shape) if t == "area" else p) for s, t, p in objetos]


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


def _passar_a_margem(aneis, forma, folga=1.1, avanco=8):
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
    objetos = reconhecer(abrir_imagem(o.imagem, o.recorte), o.ppp)
    omap.escrever(o.simbolos, o.destino, objetos, o.ppp, o.escala)
    for codigo, n in sorted(Counter(c for c, _, _ in objetos).items()):
        print(f"{codigo}: {n}")


if __name__ == "__main__":
    main()
