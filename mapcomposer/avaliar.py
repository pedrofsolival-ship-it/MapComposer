"""Compara um mapa OMAP convertido com o ficheiro OCAD original."""

import argparse

import cv2
import numpy as np

from . import ocd, omap


def desenhar(objetos, forma, espessura=None):
    """Uma máscara por objeto, com regra par-ímpar para os buracos."""
    for aneis in objetos:
        tela = np.zeros(forma, np.uint8)
        pontos = [np.round(np.asarray(a) * 16).astype(np.int32) for a in aneis]
        if espessura:
            cv2.polylines(tela, pontos, False, 1, espessura, shift=4)
        else:
            cv2.fillPoly(tela, pontos, 1, shift=4)
        yield tela > 0


def comparar_areas(verdade, resultado, forma):
    v = [m for m in desenhar(verdade, forma) if m.sum() > 40]
    r = [m for m in desenhar(resultado, forma) if m.any()]
    zero = np.zeros(forma, bool)
    tv, tr = np.any([zero, *v], axis=0), np.any([zero, *r], axis=0)
    comum = (tv & tr).sum()
    certos = sum(any((a & b).sum() > 0.5 * (a | b).sum() for b in r) for a in v)
    return {"originais": len(v), "obtidos": len(r), "encontrados": certos,
            "cobertura": comum / max(tv.sum(), 1), "precisao": comum / max(tr.sum(), 1)}


def comparar_linhas(verdade, resultado, forma, tolerancia):
    """Percentagem do comprimento a menos de `tolerancia` píxeis da outra linha."""
    def tela(linhas, espessura):
        return np.any([np.zeros(forma, bool), *desenhar(linhas, forma, espessura)], axis=0)
    fina_v, fina_r = tela(verdade, 1), tela(resultado, 1)
    larga = int(2 * tolerancia) + 1
    return {"originais": len(verdade), "obtidos": len(resultado),
            "cobertura": (fina_v & tela(resultado, larga)).sum() / max(fina_v.sum(), 1),
            "precisao": (fina_r & tela(verdade, larga)).sum() / max(fina_r.sum(), 1)}


def main():
    a = argparse.ArgumentParser(description=__doc__)
    a.add_argument("omap")
    a.add_argument("ocd")
    a.add_argument("--ppp", type=float, required=True)
    a.add_argument("--desvio", type=float, nargs=2, required=True,
                   help="posição, em píxeis da imagem, da origem do ficheiro OCAD")
    a.add_argument("--recorte", type=int, nargs=4, required=True)
    o = a.parse_args()
    x0, y0, largura, altura = o.recorte
    f, dx, dy = o.ppp / 2540, o.desvio[0] - x0, o.desvio[1] - y0

    originais = {}
    for codigo, _, aneis in ocd.ler(o.ocd):
        pontos = [[(x * f + dx, -y * f + dy) for x, y in anel] for anel in aneis]
        if any(0 <= x < largura and 0 <= y < altura for anel in pontos for x, y in anel):
            originais.setdefault(codigo, []).append(pontos)
    obtidos = {}
    for codigo, aneis in omap.ler(o.omap):
        obtidos.setdefault(float(codigo), []).append(
            [[(x * o.ppp / 25400, y * o.ppp / 25400) for x, y in anel] for anel in aneis])

    for codigo, nome in ((521, "edifícios"), (401, "terreno aberto")):
        print(codigo, nome, comparar_areas(originais.get(codigo, []), obtidos.get(codigo, []),
                                           (altura, largura)))
    print(515, "muros", comparar_linhas(originais.get(515, []), obtidos.get(515, []),
                                        (altura, largura), 0.25 * o.ppp / 25.4))


if __name__ == "__main__":
    main()
