"""Reconhecimento de símbolos pontuais por comparação com o desenho de cada símbolo."""

import cv2
import numpy as np
from scipy.ndimage import distance_transform_edt
from skimage.measure import label, regionprops

from .cores import PALETA
from .encaixe import procurar_agua, procurar_cruzes
from .omap import PONTO_REDONDO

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
    return m.reshape(lado, fino, lado, fino).mean((1, 3))


def extrair_pontos(rgb, mm, minimo=0.64, rocha=None):
    """Devolve [(símbolo, x, y, ângulo)] e a máscara dos píxeis ocupados.

    rocha: píxeis com a cor da rocha nua, onde os blocos de pedra se podem tocar.
    """
    encontrados, ocupado = [], np.zeros(rgb.shape[:2], bool)
    for cor, modelos in MODELOS.items():
        longe = np.abs(rgb.astype(np.int16) - np.array(PALETA[cor])).max(2)
        mascara = longe < 115
        tinta = np.clip(1.25 - longe / 145, 0, 1).astype(np.float32)  # 0,5 a meio de um bordo
        # Os pontos soltos dentro de um aro fazem parte do símbolo.
        juntos = cv2.dilate(mascara.astype(np.uint8), np.ones((3, 3), np.uint8))
        for r in regionprops(label(juntos, connectivity=2)):
            y0, x0, y1, x1 = r.bbox
            if not 0.8 * mm < min(y1 - y0, x1 - x0) <= max(y1 - y0, x1 - x0) < 2 * mm:
                continue
            melhor = _melhor(tinta, r, modelos, mm)
            if melhor[0] < minimo:
                continue
            _, nome, x, y, angulo = melhor
            encontrados.append((nome, x, y, angulo))
            raio = int(np.ceil(0.85 * mm))
            tela = np.zeros(mascara.shape, np.uint8)
            cv2.circle(tela, (int(round(x)), int(round(y))), raio, 1, -1)
            ocupado |= (tela > 0) & (juntos > 0)
        if cor == "preto":
            encontrados += _blocos(rgb, mm, ocupado, rocha)
            _juntar([("531", *p) for p in procurar_cruzes(rgb, mm)], modelos, mm, encontrados, ocupado)
            _procurar_encostados(np.where(ocupado, 0, tinta).astype(np.float32), modelos, mm, encontrados, ocupado)
            encontrados += _pontos_redondos(rgb, mm, ocupado)
            encontrados += _pedras_soltas(rgb, mm, ocupado)
        else:
            _juntar([("313", *p) for p in procurar_agua(rgb, mm)], modelos, mm, encontrados, ocupado,
                    por_cima=rgb.max(axis=2) < 110)
    return encontrados, ocupado


def _blocos(rgb, mm, ocupado, rocha=None):
    """Triângulos cheios dos campos de blocos (208.1, e 208.2 quando ampliados) (altera a máscara)."""
    escuro = (rgb.max(axis=2) < 110) & ~ocupado
    achados = []
    for r in regionprops(label(escuro, connectivity=1)):
        if not 0.13 < r.area / mm ** 2 < 3:
            continue
        y0, x0, y1, x1 = r.bbox
        m = 2
        janela = np.s_[max(y0 - m, 0):y1 + m, max(x0 - m, 0):x1 + m]
        forma = np.zeros(escuro[janela].shape, np.uint8)
        dy, dx = y0 - janela[0].start, x0 - janela[1].start
        forma[dy:dy + y1 - y0, dx:dx + x1 - x0] = r.image
        partes = [forma]
        if _bloco(forma, mm) is None:
            volta = (cv2.dilate(forma, np.ones((5, 5), np.uint8)) > 0) & (forma == 0)
            if rocha is None or rocha[janela][volta].mean() < 0.25:
                continue
            partes = _separar(forma, mm)
        for parte in partes:
            bloco = _bloco(parte, mm)
            if bloco is None:
                continue
            nome, x, y, giro = bloco
            achados.append((nome, x + janela[1].start, y + janela[0].start, giro))
            ocupado[janela] |= cv2.dilate(parte, np.ones((3, 3), np.uint8)) > 0
    return achados


def _bloco(forma, mm):
    """(símbolo, x, y, ângulo) se a mancha for um triângulo com 0,96 mm de base e 0,45 mm de altura."""
    cheia = int(forma.sum())
    if not 0.13 < cheia / mm ** 2 < 0.4:
        return None
    area, cantos = cv2.minEnclosingTriangle(np.argwhere(forma)[:, ::-1].astype(np.float32))
    if cantos is None or cheia < 0.7 * area:
        return None
    # Um disco com poucos píxeis também cabe num triângulo, mas enche mais o retângulo que o cerca.
    retangulo = cv2.minAreaRect(np.argwhere(forma).astype(np.float32))[1]
    if cheia > 0.68 * (retangulo[0] + 1) * (retangulo[1] + 1):
        return None
    cantos = cantos.reshape(3, 2).astype(float)
    lados = np.array([np.linalg.norm(cantos[(i + 1) % 3] - cantos[(i + 2) % 3]) for i in range(3)])
    i = int(lados.argmax())
    base, altura = lados[i] / mm, 2 * area / lados[i] / mm
    if not (0.82 < base < 1.3 and 0.36 < altura / base < 0.60):
        return None
    a, b, bico = cantos[(i + 1) % 3], cantos[(i + 2) % 3], cantos[i]
    n = np.array([a[1] - b[1], b[0] - a[0]])
    n = n if (a - bico) @ n > 0 else -n
    x, y = cantos.mean(axis=0)
    return "208.1" if base < 1.06 else "208.2", float(x), float(y), float(np.arctan2(n[1], n[0]))


def _separar(forma, mm):
    """Blocos que se tocam: divide-se a mancha pelos sítios estreitos."""
    for raio in (0.05, 0.1, 0.15):
        miolo = distance_transform_edt(np.pad(forma, 1))[1:-1, 1:-1] > raio * mm
        etiquetas = label(miolo, connectivity=1)
        if etiquetas.max() > 1:
            _, (lin, col) = distance_transform_edt(etiquetas == 0, return_indices=True)
            perto = np.where(forma > 0, etiquetas[lin, col], 0)
            partes = [(perto == k).astype(np.uint8) for k in range(1, etiquetas.max() + 1)]
            return [q for p in partes for q in ([p] if _bloco(p, mm) or p.sum() < 0.3 * mm * mm or p.sum() == forma.sum()
                                                else _separar(p, mm))]
    return [forma]


def _pontos_redondos(rgb, mm, ocupado):
    """Pontos pretos pequenos e isolados, que não são quadrados como os pilares (altera a máscara)."""
    claridade = rgb.max(axis=2).astype(np.float32)
    escuro = (claridade < 120) & ~ocupado
    achados = []
    for r in regionprops(label(escuro, connectivity=2)):
        if not 0.1 < r.area / mm ** 2 < 0.21 or r.eccentricity > 0.55 or r.solidity < 0.88:
            continue
        lados = cv2.minAreaRect(r.coords[:, ::-1].astype(np.float32))[1]
        if not 0.64 < r.area / ((lados[0] + 1) * (lados[1] + 1)) < 0.9:
            continue
        y0, x0, y1, x1 = r.bbox
        janela = np.s_[max(y0 - 2, 0):y1 + 2, max(x0 - 2, 0):x1 + 2]
        peso = np.clip(1 - claridade[janela] / 200, 0, 1)
        verde = np.abs(rgb[janela].astype(np.int16) - np.array(PALETA["verde"])).max(axis=2) < 90
        if verde.mean() > 0.1:  # o castanho sobre o verde das árvores também parece preto
            continue
        yy, xx = np.mgrid[janela]
        achados.append((PONTO_REDONDO, float((xx * peso).sum() / peso.sum()), float((yy * peso).sum() / peso.sum()), 0.0))
        ocupado[janela] |= peso > 0.1
    return achados


def _pedras_soltas(rgb, mm, ocupado):
    """Pontos pretos com 0,2 a 0,25 mm e terreno a toda a volta: solo pedregoso (210.3) (altera a máscara)."""
    claridade = rgb.max(axis=2).astype(np.float32)
    escuro = (claridade < 130) & ~ocupado
    achados = []
    for r in regionprops(label(escuro, connectivity=2)):
        y0, x0, y1, x1 = r.bbox
        if not 0.025 < r.area / mm ** 2 < 0.075 or max(y1 - y0, x1 - x0) > 1.35 * min(y1 - y0, x1 - x0) or r.solidity < 0.85:
            continue
        m = max(2, int(round(0.1 * mm)))
        janela = np.s_[max(y0 - m, 0):y1 + m, max(x0 - m, 0):x1 + m]
        volta = np.ones(claridade[janela].shape, bool)
        volta[1:-1, 1:-1] = False
        cores = rgb[janela][volta].astype(int)
        if claridade[janela].shape != (y1 - y0 + 2 * m, x1 - x0 + 2 * m) or np.ptp(np.sort(cores, axis=0)[len(cores) // 8:], axis=0).max() > 40:
            continue  # preso a outro traço, ou cortado pela margem
        peso = np.clip(1 - claridade[janela] / np.median(claridade[janela][volta]), 0, 1)
        yy, xx = np.mgrid[janela]
        achados.append(("210.3", float((xx * peso).sum() / peso.sum()), float((yy * peso).sum() / peso.sum()), 0.0))
        ocupado[janela] = True
    return achados


def _juntar(novos, modelos, mm, encontrados, ocupado, margem=0.8, por_cima=None):
    """Acrescenta os símbolos que ainda não estavam (altera as listas recebidas).

    por_cima: máscara do que os tapa, que continua por reconhecer.
    """
    lado = int(round(1.7 * mm)) | 1
    meio = lado // 2
    for nome, x, y, a in novos:
        if any(np.hypot(x - p, y - q) < (0.55 if nome == outro else margem) * mm for outro, p, q, _ in encontrados):
            continue
        encontrados.append((nome, x, y, a))
        cx, cy = int(round(x)), int(round(y))
        y0, x0 = max(cy - meio, 0), max(cx - meio, 0)
        desenho = _desenhar(modelos[nome], mm, lado, (meio + x - cx, meio + y - cy), a) > 0.2
        desenho = cv2.dilate(desenho.astype(np.uint8), np.ones((3, 3), np.uint8)) > 0
        janela = np.s_[y0:cy + meio + 1, x0:cx + meio + 1]
        zona = ocupado[janela]
        desenho = desenho[y0 - cy + meio:, x0 - cx + meio:][:zona.shape[0], :zona.shape[1]]
        zona |= desenho if por_cima is None else desenho & ~por_cima[janela]


def _procurar_encostados(tinta, modelos, mm, encontrados, ocupado):
    """Símbolos que tocam noutros traços, pelo preto que têm e pelo claro à volta (altera as listas recebidas)."""
    lado = int(round(1.3 * mm)) | 1
    meio = lado // 2
    if min(tinta.shape) <= lado:
        return
    candidatos = []
    yy, xx = np.mgrid[:lado, :lado] - meio
    disco = np.hypot(xx, yy) <= 0.6 * mm
    for nome, angulos in (("530", (0,)),):
        for a in angulos:
            modelo = _desenhar(modelos[nome], mm, lado, (meio, meio), np.radians(a)).astype(np.float32)
            fora = (disco & (cv2.dilate(modelo, np.ones((3, 3))) < 0.2)).astype(np.float32)
            dentro = np.where(modelo > 0.6, modelo, 0)
            cheio, claro = (cv2.filter2D(tinta, -1, m / m.sum(), borderType=cv2.BORDER_REPLICATE) for m in (dentro, fora))
            if nome == "530":  # o interior do aro tem de estar vazio
                buraco = (np.hypot(xx, yy) < 0.18 * mm).astype(np.float32)
                claro = np.maximum(claro, cv2.filter2D(tinta, -1, buraco / buraco.sum()))
                giro = np.mod(np.arctan2(yy, xx), 2 * np.pi)
                for k in range(12):  # e o aro inteiro, o que exclui os vãos das escadas
                    arco = np.where(giro // (np.pi / 6) == k, dentro, 0)
                    cheio = np.minimum(cheio, cv2.filter2D(tinta, -1, arco / arco.sum()) + 0.12)
            notas = cheio - claro
            topo = (cheio > (0.62 if nome == "530" else 0.68)) & (claro < 0.15) & (notas == cv2.dilate(notas, np.ones((5, 5), np.uint8)))
            candidatos += [(float(notas[y, x]), nome, x, y, np.radians(a)) for y, x in zip(*np.nonzero(topo))
                           if meio <= y < tinta.shape[0] - meio and meio <= x < tinta.shape[1] - meio]
    for _, nome, x, y, a in sorted(candidatos, reverse=True):
        if any(np.hypot(x - p, y - q) < 0.8 * mm for _, p, q, _ in encontrados):
            continue
        encontrados.append((nome, float(x), float(y), a))
        janela = (slice(y - meio, y + meio + 1), slice(x - meio, x + meio + 1))
        desenho = cv2.dilate((_desenhar(modelos[nome], mm, lado, (meio, meio), a) > 0.2).astype(np.uint8),
                             np.ones((3, 3), np.uint8))
        ocupado[janela] |= desenho > 0


def _melhor(tinta, regiao, modelos, mm):
    y0, x0, y1, x1 = regiao.bbox
    lado = int(2.4 * mm)
    cy, cx = (y0 + y1 - 1) / 2, (x0 + x1 - 1) / 2
    oy, ox = int(round(cy - lado / 2)), int(round(cx - lado / 2))
    janela = np.zeros((lado, lado), tinta.dtype)  # a mancha tem menos de 2 mm: cabe na janela
    janela[y0 - oy:y1 - oy, x0 - ox:x1 - ox] = tinta[y0:y1, x0:x1] * regiao.image
    melhor = (0, None, 0, 0, 0)
    for nome, partes in modelos.items():
        passo = SIMETRIA[nome]
        angulos = range(0, passo, 6) if passo else (0,)

        def nota(x, y, a):
            m = _desenhar(partes, mm, lado, (x - ox, y - oy), np.radians(a))
            return np.minimum(m, janela).sum() / max(np.maximum(m, janela).sum(), 1)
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


def extrair_triangulos(rgb, mm):
    """Triângulos pretos cheios, como os das passagens inferiores: (anéis, máscara).

    Os maiores, com 1,2 mm de lado, são grupos de blocos de pedra (207): o `converter` separa-os.
    """
    preto = (rgb.max(axis=2) < 110).astype(np.uint8)
    lado = max(3, int(round(0.24 * mm)))
    grosso = cv2.morphologyEx(preto, cv2.MORPH_OPEN, cv2.getStructuringElement(cv2.MORPH_ELLIPSE, (lado, lado)))
    escuro = np.clip(1 - rgb.max(axis=2).astype(np.float32) / 200, 0, 1)
    ocupado = np.zeros(preto.shape, bool)
    triangulos = []
    for regiao in regionprops(label(grosso, connectivity=1)):
        if not 0.08 < regiao.area / mm ** 2 < 0.75:
            continue
        y0, x0, y1, x1 = regiao.bbox
        if min(y0, x0) < 4 or y1 > preto.shape[0] - 4 or x1 > preto.shape[1] - 4:
            continue
        yy, xx = np.nonzero(regiao.image)
        pontos = np.column_stack([xx + x0, yy + y0]).astype(np.float32)
        area, cantos = cv2.minEnclosingTriangle(pontos)
        if cantos is None or regiao.area < 0.72 * area:
            continue
        cantos = _afinar_triangulo(escuro, cantos.reshape(3, 2).astype(float))
        if cantos is None:
            continue
        triangulos.append([(float(x), float(y), 0) for x, y in cantos])
        tela = np.zeros((y1 - y0 + 8, x1 - x0 + 8), np.uint8)
        cv2.fillPoly(tela, [np.round(cantos - (x0 - 4, y0 - 4)).astype(np.int32)], 1)
        ocupado[y0 - 4:y1 + 4, x0 - 4:x1 + 4] |= cv2.dilate(tela, np.ones((3, 3), np.uint8)) > 0
    return triangulos, ocupado


def _afinar_triangulo(escuro, cantos):
    """Leva os cantos para onde o triângulo desenhado coincide com a imagem; None se não coincidir."""
    a = np.floor(cantos.min(0)).astype(int) - 5
    b = np.ceil(cantos.max(0)).astype(int) + 6
    if a.min() < 0 or b[0] > escuro.shape[1] or b[1] > escuro.shape[0]:
        return None
    janela = escuro[a[1]:b[1], a[0]:b[0]]

    def desenhar(c):
        tela = np.zeros((janela.shape[0] * 4, janela.shape[1] * 4), np.uint8)
        cv2.fillPoly(tela, [np.round(((c - a + 0.5) * 4 - 0.5) * 16).astype(np.int32)], 255, shift=4)
        return cv2.resize(tela, janela.shape[::-1], interpolation=cv2.INTER_AREA) / 255

    zona = cv2.dilate((desenhar(cantos) > 0.1).astype(np.uint8), np.ones((3, 3), np.uint8)) > 0

    def erro(c):
        return float(np.abs(desenhar(c) - janela)[zona].sum())
    melhor = erro(cantos)
    for passo in (1.0, 0.5, 0.25):
        mudou = True
        while mudou:
            mudou = False
            for i in range(3):
                for d in ((passo, 0), (-passo, 0), (0, passo), (0, -passo)):
                    novo = cantos.copy()
                    novo[i] += d
                    e = erro(novo)
                    if e < melhor - 0.05:
                        cantos, melhor, mudou = novo, e, True
    lados = np.linalg.norm(cantos - np.roll(cantos, 1, axis=0), axis=1)
    cheio = desenhar(cantos).sum()
    # O símbolo é equilátero; um meio ponto de muro também lembra um triângulo, mas achatado.
    return cantos if melhor < 0.2 * cheio and lados.min() > 0.85 * lados.max() else None
