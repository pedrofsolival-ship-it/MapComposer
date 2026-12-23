"""Reconhecimento de símbolos pontuais por comparação com o desenho de cada símbolo."""

import cv2
import numpy as np
from skimage.measure import label, regionprops

from .cores import PALETA

# Desenho de cada símbolo em mm: círculos (raio, cheio) e segmentos (x1, y1, x2, y2, largura).
_ESTRELA = [(0, -0.6), (0.571, -0.185), (0.353, 0.485), (-0.353, 0.485), (-0.571, -0.185)]
MODELOS = {
    "preto": {
        "526": [("aro", 0.28, 0.50), ("disco", 0.10)],
        "530": [("aro", 0.28, 0.50)],
        "531": [("traco", -0.522, -0.522, 0.522, 0.522, 0.22), ("traco", -0.522, 0.522, 0.522, -0.522, 0.22)],
    },
    "azul": {
        "311": [("quadro", 0.325, 0.25)],
        "313": [("traco", 0, 0, x, y, 0.25) for x, y in _ESTRELA],
    },
}
SIMETRIA = {"526": 0, "530": 0, "531": 90, "311": 90, "313": 72}  # graus; 0: não roda


def _desenhar(partes, mm, lado, centro, angulo):
    """Máscara de um símbolo numa janela quadrada."""
    fino = 4
    yy, xx = (np.mgrid[:lado * fino, :lado * fino] + 0.5) / fino - 0.5
    x, y = (xx - centro[0]) / mm, (yy - centro[1]) / mm
    c, s = np.cos(angulo), np.sin(angulo)
    x, y = x * c + y * s, -x * s + y * c
    r = np.hypot(x, y)
    m = np.zeros(x.shape, bool)
    for tipo, *v in partes:
        if tipo == "disco":
            m |= r <= v[0]
        elif tipo == "aro":
            m |= (r >= v[0]) & (r <= v[1])
        elif tipo == "quadro":
            d = np.maximum(np.abs(x), np.abs(y))
            m |= np.abs(d - v[0]) <= v[1] / 2
        else:
            x1, y1, x2, y2, largura = v
            n = np.hypot(x2 - x1, y2 - y1)
            u = ((x - x1) * (x2 - x1) + (y - y1) * (y2 - y1)) / n
            w = np.abs((x - x1) * (y2 - y1) - (y - y1) * (x2 - x1)) / n
            m |= (u >= 0) & (u <= n) & (w <= largura / 2)
    return m.reshape(lado, fino, lado, fino).mean((1, 3)) > 0.5


def extrair_pontos(rgb, mm, minimo=0.72):
    """Devolve [(símbolo, x, y, ângulo)] e a máscara dos píxeis ocupados."""
    encontrados, ocupado = [], np.zeros(rgb.shape[:2], bool)
    for cor, modelos in MODELOS.items():
        mascara = np.abs(rgb.astype(np.int16) - np.array(PALETA[cor])).max(2) < 100
        # Os pontos soltos dentro de um aro fazem parte do símbolo.
        juntos = cv2.dilate(mascara.astype(np.uint8), np.ones((3, 3), np.uint8))
        for r in regionprops(label(juntos, connectivity=2)):
            y0, x0, y1, x1 = r.bbox
            if not 0.8 * mm < min(y1 - y0, x1 - x0) <= max(y1 - y0, x1 - x0) < 2 * mm:
                continue
            melhor = _melhor(mascara, r, modelos, mm)
            if melhor[0] < minimo:
                continue
            _, nome, x, y, angulo = melhor
            encontrados.append((nome, x, y, angulo))
            raio = int(np.ceil(0.85 * mm))
            tela = np.zeros(mascara.shape, np.uint8)
            cv2.circle(tela, (int(round(x)), int(round(y))), raio, 1, -1)
            ocupado |= (tela > 0) & (juntos > 0)
    return encontrados, ocupado


def _melhor(mascara, regiao, modelos, mm):
    y0, x0, y1, x1 = regiao.bbox
    lado = int(2.4 * mm)
    cy, cx = (y0 + y1 - 1) / 2, (x0 + x1 - 1) / 2
    oy, ox = int(round(cy - lado / 2)), int(round(cx - lado / 2))
    proprio = np.zeros(mascara.shape, bool)
    proprio[y0:y1, x0:x1] = regiao.image
    alto = np.pad(mascara & proprio, lado)
    janela = alto[oy + lado:oy + 2 * lado, ox + lado:ox + 2 * lado]
    melhor = (0, None, 0, 0, 0)
    for nome, partes in modelos.items():
        passo = SIMETRIA[nome]
        angulos = range(0, passo, 6) if passo else (0,)

        def nota(x, y, a):
            m = _desenhar(partes, mm, lado, (x - ox, y - oy), np.radians(a))
            return (m & janela).sum() / max((m | janela).sum(), 1)
        for a in angulos:
            for desvio in ((0, 0),) if nome != "313" else ((0, 0), (0, 1), (0, -1), (1, 0), (-1, 0)):
                x, y = cx + desvio[0], cy + desvio[1]
                v = nota(x, y, a)
                if v > melhor[0]:
                    melhor = (v, nome, x, y, np.radians(a))
        if melhor[1] != nome:
            continue
        for tamanho in (1, 0.5, 0.25):  # afinação da posição e do ângulo
            for _ in range(4):
                v, _, x, y, a = melhor
                tentativas = [(x + dx * tamanho, y + dy * tamanho, a + da * np.radians(3 * tamanho) * bool(passo))
                              for dx, dy, da in ((1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0), (0, 0, 1), (0, 0, -1))]
                novo = max(((nota(p, q, np.degrees(b)), nome, p, q, b) for p, q, b in tentativas), key=lambda t: t[0])
                if novo[0] <= v:
                    break
                melhor = novo
    return melhor
