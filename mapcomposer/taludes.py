"""Taludes de terra (104): uma linha castanha com riscos a distâncias regulares do lado que desce."""

import numpy as np

PASSO_MM = 0.75  # distância entre os riscos do símbolo
RISCO_MM = (0.3, 1.15)  # comprimento de um risco, medido até ao eixo da linha
ALTO_MM = 0.33  # espessura a partir da qual é o 104.1 (0,37 mm, em vez de 0,27 mm)


def separar_taludes(linhas, mm, minimo=4):
    """linhas: [(pontos, válidos, largura em mm)]. Devolve ([(símbolo, pontos, válidos)], linhas que sobram)."""
    comprimentos = [_comprimento(p) for p, _, _ in linhas]
    curtas = [i for i, c in enumerate(comprimentos) if RISCO_MM[0] * mm < c < RISCO_MM[1] * mm]
    riscos = {}  # linha principal: [(posição ao longo dela, lado, risco)]
    compridas = [i for i, c in enumerate(comprimentos) if c > 1.6 * mm]
    for i in curtas:
        p = np.asarray(linhas[i][0], float)
        melhor = None
        for base, fim in ((p[0], p[-1]), (p[-1], p[0])):
            for j in compridas:
                q = np.asarray(linhas[j][0], float)
                d = np.linalg.norm(q - base, axis=1)
                k = int(d.argmin())
                if d[k] > 0.35 * mm or (melhor and d[k] >= melhor[0]):
                    continue
                a, b = q[max(k - 5, 0)], q[min(k + 5, len(q) - 1)]
                v = (b - a) / max(np.linalg.norm(b - a), 1e-9)
                u = (fim - base) / max(np.linalg.norm(fim - base), 1e-9)
                if abs(u @ v) < 0.6:
                    s = np.linalg.norm(np.diff(q[:k + 1], axis=0), axis=1).sum()
                    melhor = d[k], j, s, np.sign(v[0] * u[1] - v[1] * u[0])
        if melhor:
            riscos.setdefault(melhor[1], []).append((*melhor[2:], i))
    taludes, usadas = [], set()
    for j, lista in riscos.items():
        for lado in (1, -1):
            deste = sorted((s, i) for s, l, i in lista if l == lado)
            if len(deste) < minimo:
                continue
            s = np.array([x[0] for x in deste])
            passos = np.diff(s) / (PASSO_MM * mm)
            vezes = np.maximum(np.round(passos), 1)  # um risco tapado conta como dois passos
            certos = (np.abs(passos / vezes - 1) < 0.3) & (vezes <= 3)
            if certos.mean() < 0.7 or np.median(vezes) > 1:
                continue
            pontos, validos, largura = linhas[j]
            pontos, validos = np.asarray(pontos, float), np.asarray(validos)
            # Só o troço com riscos é um talude; o resto continua a ser uma curva de nível.
            t = np.concatenate([[0], np.cumsum(np.linalg.norm(np.diff(pontos, axis=0), axis=1))])
            folga = 1.3 * PASSO_MM * mm
            a = 0 if s[0] < 1.6 * folga else int(np.searchsorted(t, s[0] - 0.13 * mm))
            b = len(t) if t[-1] - s[-1] < 1.6 * folga else int(np.searchsorted(t, s[-1] + 0.13 * mm)) + 1
            # No símbolo os riscos ficam à direita de quem segue a linha (y para baixo).
            troco, bons = pontos[a:b], validos[a:b]
            if lado < 0:
                troco, bons = troco[::-1], bons[::-1]
            taludes.append(("104.1" if largura > ALTO_MM else "104", troco, bons))
            usadas |= {j, *(i for _, i in deste)}
            for resto in (slice(0, a + 1), slice(b - 1, None)):
                if len(pontos[resto]) > 0.5 * mm:
                    linhas.append((pontos[resto], validos[resto], largura))
            break
    return taludes, [l for i, l in enumerate(linhas) if i not in usadas]


def _comprimento(pontos):
    return float(np.linalg.norm(np.diff(np.asarray(pontos, float), axis=0), axis=1).sum())
