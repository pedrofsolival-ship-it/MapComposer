"""Compara um mapa OMAP convertido com o ficheiro OCAD original."""

import argparse

import cv2
import numpy as np

from . import ocd, omap
from .formas import achatar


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


def quinas(aneis, minimo=60, maximo=120, lado=8):
    """Vértices próximos do ângulo reto entre dois lados com pelo menos `lado` píxeis."""
    saida = []
    for anel in aneis:
        p = np.asarray(anel, float)
        p = p[np.linalg.norm(p - np.roll(p, 1, axis=0), axis=1) > 1e-6]
        if len(p) < 3:
            continue
        a, b = p - np.roll(p, 1, axis=0), np.roll(p, -1, axis=0) - p
        viragem = np.abs(np.degrees(np.arctan2(a[:, 0] * b[:, 1] - a[:, 1] * b[:, 0], (a * b).sum(1))))
        longo = (np.linalg.norm(a, axis=1) >= lado) & (np.linalg.norm(b, axis=1) >= lado)
        saida.append(p[(viragem > minimo) & (viragem < maximo) & longo])
    return np.vstack(saida) if saida else np.empty((0, 2))


def comparar_quinas(verdade, resultado, forma, tolerancia):
    """Quinas originais com uma quina obtida a menos de `tolerancia` píxeis."""
    v = quinas([a for o in verdade for a in o])
    v = v[((v > 2) & (v < np.array(forma[::-1]) - 3)).all(1)]
    r = quinas([a for o in resultado for a in o], 40, 140, 4)
    if not len(v) or not len(r):
        return {"originais": len(v), "repostas": 0.0}
    d = np.linalg.norm(v[:, None] - r[None], axis=2).min(1)
    return {"originais": len(v), "repostas": (d <= tolerancia).mean(), "desvio_mediano": np.median(d)}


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
            [[(x * o.ppp / 25400, y * o.ppp / 25400) for x, y in achatar(anel)] for anel in aneis])

    for codigo, nome in ((521, "edifícios"), (401, "terreno aberto"), (522, "coberturas")):
        print(codigo, nome, comparar_areas(originais.get(codigo, []), obtidos.get(codigo, []),
                                           (altura, largura)),
              "quinas", comparar_quinas(originais.get(codigo, []), obtidos.get(codigo, []),
                                        (altura, largura), 0.12 * o.ppp / 25.4))
    v = [o[0][0] for o in originais.get(522.1, [])]
    r = [o[0][0] for o in obtidos.get(522.1, [])]
    certos = sum(any(np.hypot(a[0] - b[0], a[1] - b[1]) < 0.25 * o.ppp / 25.4 for b in r) for a in v)
    print(522.1, "pilares", {"originais": len(v), "obtidos": len(r), "encontrados": certos})
    print(515, "muros", comparar_linhas(originais.get(515, []), obtidos.get(515, []),
                                        (altura, largura), 0.25 * o.ppp / 25.4))


if __name__ == "__main__":
    main()
