"""Leitura mínima de ficheiros OCAD 12 e 2018, para comparar resultados."""

import struct


def ler(ficheiro):
    """Devolve (código, tipo, anéis) por objeto; coordenadas em centésimos de mm, y para cima.

    Tipos: 1 ponto, 2 linha, 3 área, 4 e 5 texto.
    """
    dados = open(ficheiro, "rb").read()
    marca, _, _, versao = struct.unpack_from("<HBBH", dados, 0)
    if marca != 0x0CAD or versao not in (12, 2018):
        raise ValueError(f"Ficheiro OCAD não suportado (versão {versao}).")
    bloco = struct.unpack_from("<I", dados, 12)[0]
    objetos = []
    while bloco:
        seguinte = struct.unpack_from("<I", dados, bloco)[0]
        for i in range(256):
            pos, _, simbolo, tipo, _, estado = struct.unpack_from(
                "<IIiBBB", dados, bloco + 4 + i * 40 + 16)
            if not pos or not simbolo or estado not in (1, 2):  # 3: apagado
                continue
            n = struct.unpack_from("<I", dados, pos + 44)[0]
            valores = struct.unpack_from(f"<{2 * n}i", dados, pos + 56)
            pontos = [(x >> 8, y >> 8, x & 0xFF, y & 0xFF)
                      for x, y in zip(valores[::2], valores[1::2])]
            objetos.append((simbolo / 1000, tipo, _aneis(pontos)))
        bloco = seguinte
    return objetos


def _aneis(pontos, passos=8):
    """Separa os buracos e converte as curvas de Bézier em segmentos."""
    aneis, atual, i = [], [], 0
    while i < len(pontos):
        x, y, fx, fy = pontos[i]
        if fy & 2 and atual:
            aneis.append(atual)
            atual = []
        if fx & 1 and atual and i + 2 < len(pontos):
            p = [atual[-1], (x, y), pontos[i + 1][:2], pontos[i + 2][:2]]
            for k in range(1, passos + 1):
                t = k / passos
                b = ((1 - t) ** 3, 3 * t * (1 - t) ** 2, 3 * t * t * (1 - t), t ** 3)
                atual.append(tuple(sum(c * q[e] for c, q in zip(b, p)) for e in (0, 1)))
            i += 3
            continue
        atual.append((x, y))
        i += 1
    if atual:
        aneis.append(atual)
    return aneis
