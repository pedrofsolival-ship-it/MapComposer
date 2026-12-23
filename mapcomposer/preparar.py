"""Prepara imagens de outras origens: cores de outra exportação, contornos avivados e baixa resolução."""

from collections import Counter

import cv2
import numpy as np
from scipy.ndimage import distance_transform_edt

from .cores import PALETA

PPP_DE_TRABALHO = 495  # resolução para que as medidas do reconhecimento foram afinadas
# Cores que só aparecem em traços finos ou sobrepostas a outras: medidas noutras exportações.
VARIANTES = {(54, 134, 0): "verde", (68, 169, 76): "verde", (198, 113, 43): "castanho", (0, 159, 214): "azul"}
TINTAS_FINAS = ((198, 113, 43), (54, 134, 0), (0, 159, 214))  # castanho, verde e azul, como nas variantes


def preparar(rgb, ppp, recorte=None):
    """Imagem pronta a reconhecer: (imagem, ppp, cores sem correspondência).

    As imagens que já têm as cores e a resolução de trabalho ficam como estão. O recorte faz-se
    depois de acertar as cores, que se medem na imagem inteira.
    """
    if tem_ruido_de_jpeg(rgb):
        rgb = limpar_jpeg(rgb)
    estranha, sem_par = precisa_de_adaptacao(rgb), []
    if estranha:
        rgb, sem_par = adaptar_cores(rgb)
    if recorte:
        x, y, largura, altura = recorte
        rgb = rgb[y:y + altura, x:x + largura]
        if not rgb.size:
            raise ValueError("O recorte fica fora da imagem.")
    rgb, novo = ampliar(rgb, ppp)
    if novo != ppp:
        rgb = reforcar_tracos(rgb, novo / 25.4)
    return rgb, novo, sem_par


def tem_ruido_de_jpeg(rgb):
    """A compressão JPEG deixa ondas fracas em volta dos traços; uma imagem PNG só tem passagens bruscas."""
    q = np.ones((3, 3), np.uint8)
    salto = (cv2.dilate(rgb, q).astype(np.int16) - cv2.erode(rgb, q)).max(axis=2)
    return ((salto > 2) & (salto < 15)).mean() > 0.08


def limpar_jpeg(rgb):
    """Devolve as áreas à sua cor lisa e os traços à cor da tinta, que a compressão espalha à volta."""
    cores = cores_lisas(cv2.medianBlur(rgb, 5), 400)[0][:14]
    suave = cv2.bilateralFilter(rgb, 5, 30, 1.5).astype(np.float32)
    saida, erro = suave.copy(), np.full(rgb.shape[:2], 1e9, np.float32)
    for cor, _ in cores:
        d = np.abs(suave - np.array(cor, np.float32)).max(axis=2)
        certo = (d < erro) & (d < 26)
        saida[certo] = cor
        erro = np.where(certo, d, erro)
    # Num traço preto fino a cor é a do lado, mas a claridade está certa.
    claridade = cv2.cvtColor(rgb, cv2.COLOR_RGB2GRAY).astype(np.float32)
    r, g, b = (saida[:, :, i] for i in range(3))
    preto = (claridade < 95) & ~((r - b > 75) | (g - r > 25) | (b - r > 45))
    saida[preto] = np.maximum(claridade - 15, 0)[preto][:, None]
    # Os grãos soltos são da área onde estão.
    lisa = erro < 26
    _, etiquetas, medidas, _ = cv2.connectedComponentsWithStats((~lisa).astype(np.uint8), connectivity=8)
    grao = ~lisa & (medidas[etiquetas, 4] <= 5)
    y, x = distance_transform_edt(~lisa, return_distances=False, return_indices=True)
    fundo = saida[y, x]
    saida[grao] = fundo[grao]
    # Cada píxel de um traço é uma mistura do fundo com uma tinta: procura-se a que o explica melhor.
    diferenca, tintas = suave - fundo, [(0, 0, 0), *TINTAS_FINAS, (255, 255, 255)]
    restos, partes = [], []
    for tinta in tintas:
        v = np.array(tinta, np.float32) - fundo
        parte = np.clip((diferenca * v).sum(axis=2) / np.maximum((v * v).sum(axis=2), 1), 0, 1)
        resto = np.abs(diferenca - parte[:, :, None] * v).max(axis=2)
        restos.append(np.where(np.abs(v).max(axis=2) < 40, 255, resto))
        partes.append(parte)
    melhor = np.argmin(restos, axis=0)
    for k, minimo in enumerate((0.2, 0.3, 0.3), 1):
        saida[~lisa & ~grao & (melhor == k) & (partes[k] > minimo) & (restos[k] < 36)] = tintas[k]
    return saida.round().astype(np.uint8)


def cores_lisas(rgb, minimo=30):
    """Cores das zonas uniformes, da mais para a menos frequente: [(cor, píxeis)], e a máscara dessas zonas."""
    q = np.ones((3, 3), np.uint8)
    lisa = (cv2.dilate(rgb, q).astype(np.int16) - cv2.erode(rgb, q)).max(axis=2) <= 2
    contagem = Counter(map(tuple, rgb[lisa].tolist()))
    achadas = []
    for cor, n in contagem.most_common():
        if n < minimo:
            break
        if all(np.abs(np.subtract(cor, c)).max() > 6 for c, _ in achadas):
            achadas.append((cor, n))
    return achadas, lisa


def corresponder(cores, limite=36):
    """Correspondência das cores da imagem com a paleta: {cor: nome}. Cada nome serve uma só cor lisa."""
    pares = sorted((float(np.linalg.norm(np.subtract(c, p))), c, nome) for c, _ in cores for nome, p in PALETA.items())
    saida = {}
    for d, cor, nome in pares:
        if d <= limite and cor not in saida and nome not in saida.values():
            saida[cor] = nome
    return saida


def corresponder_a_parecida(cores, limite=60):
    """Para as cores sem par: a cor de área mais próxima na paleta."""
    areas = [n for n in PALETA if n not in ("preto", "castanho", "cinzento_35", "roxo_escuro", "azul_agua")]
    saida = {}
    for cor, _ in cores:
        nome = min(areas, key=lambda n: np.linalg.norm(np.subtract(PALETA[n], cor)))
        # Entre dois amarelos conta o tom: o pavimento é mais acastanhado.
        if cor[0] > 245 and cor[2] < 150:
            nome = "terreno_aberto"
        if np.linalg.norm(np.subtract(PALETA[nome], cor)) < limite:
            saida[cor] = nome
    return saida


def precisa_de_adaptacao(rgb):
    """Verdadeiro se alguma cor frequente da imagem se afastar da paleta conhecida."""
    cores, _ = cores_lisas(rgb)
    total = sum(n for _, n in cores)
    return any(n > 0.005 * total and min(np.abs(np.subtract(c, p)).max() for p in PALETA.values()) > 6
               for c, n in cores)


def adaptar_cores(rgb):
    """Devolve a imagem com as cores da paleta e a lista das cores sem correspondência."""
    cores, lisa = cores_lisas(rgb)
    pares = corresponder(cores)
    sem_par = [(c, n) for c, n in cores if c not in pares and not any(
        np.abs(np.subtract(c, v)).max() < 20 for v in VARIANTES)]
    rgb, lisa = _limpar_recantos(rgb, lisa, [c for c, _ in cores])
    rgb = _retirar_halos(rgb, lisa)
    # Uma cor de área sem par fica com a mais parecida, e é assinalada; as muito diferentes não se tocam.
    pares.update(corresponder_a_parecida(sem_par))
    ancoras = {**{c: PALETA[n] for c, n in pares.items()}, **{c: PALETA[n] for c, n in VARIANTES.items()}}
    de = np.array(list(ancoras), float)
    mudanca = np.array(list(ancoras.values()), float) - de
    unicas, inverso = np.unique(rgb.reshape(-1, 3), axis=0, return_inverse=True)
    distancias = ((unicas[:, None].astype(float) - de) ** 2).sum(2)
    pesos = 1 / (distancias + 0.5) ** 2
    novas = np.clip(unicas + (pesos[:, :, None] * mudanca).sum(1) / pesos.sum(1)[:, None], 0, 255)
    # O avivamento altera os traços coloridos, que não têm zonas lisas: ficam com a cor certa.
    for nome in set(VARIANTES.values()):
        novas[np.abs(novas - np.array(PALETA[nome])).max(axis=1) < 42] = PALETA[nome]
    # Uma curva de nível impressa sobre o verde fica quase preta, mas avermelhada.
    r, g, b = unicas.T.astype(float)
    novas[(r > 30) & (r < 170) & (g < 0.56 * r) & (b < 0.3 * r)] = PALETA["castanho"]
    return np.clip(np.round(novas), 0, 255).astype(np.uint8)[inverso.reshape(-1)].reshape(rgb.shape), sem_par


def _limpar_recantos(rgb, lisa, cores, maximo=3000):
    """Manchas pequenas cercadas de preto: o avivamento chega-lhes a todo o lado e não têm zona lisa.

    A cor certa é a dos seus píxeis mais escuros. Devolve a imagem e a máscara das zonas certas.
    """
    claro = rgb.max(axis=2) > 150
    n, etiquetas, medidas, _ = cv2.connectedComponentsWithStats(claro.astype(np.uint8), connectivity=4)
    tem_lisa = np.bincount(etiquetas[lisa], minlength=n) > 0
    rgb, lisa, cores = rgb.copy(), lisa.copy(), np.array(cores, float)
    for i in np.nonzero((medidas[:, 4] >= 6) & (medidas[:, 4] <= maximo) & ~tem_lisa)[0]:
        x, y, w, h, _ = medidas[i]
        if i == 0:
            continue
        janela = np.s_[y:y + h, x:x + w]
        dentro = etiquetas[janela] == i
        pixeis = rgb[janela][dentro].astype(float)
        # Os da orla misturam-se com o traço preto; contam os do meio.
        meio = cv2.erode(np.pad(dentro, 1).astype(np.uint8), np.ones((3, 3), np.uint8))[1:-1, 1:-1][dentro] > 0
        amostra = pixeis[meio] if meio.sum() >= 3 else pixeis
        brilho = amostra.sum(axis=1)
        tipica = np.median(amostra[brilho <= np.percentile(brilho, 50)], axis=0)
        if tipica.min() > 215:  # numa faixa cinzenta clara, o avivamento chega ao branco
            tipica = np.minimum(tipica, np.array(PALETA["cobertura"], float))
        d = np.abs(cores - tipica).max(axis=1)
        if d.min() > 16:
            continue
        cor = cores[d.argmin()]
        excesso = pixeis - cor
        serve = (excesso.min(axis=1) > -14) & (excesso.max(axis=1) < 60)
        if serve.mean() < 0.6:
            continue
        onde = dentro.copy()
        onde[dentro] = serve
        rgb[janela][onde] = cor
        lisa[janela] |= onde
    return rgb, lisa


def _retirar_halos(rgb, lisa, maximo=48):
    """O avivamento deixa uma orla mais clara junto aos traços: volta à cor da zona lisa ao lado."""
    d, (y, x) = distance_transform_edt(~lisa, return_indices=True)
    vizinha = rgb[y, x].astype(np.int16)
    excesso = rgb.astype(np.int16) - vizinha
    halo = (d < 5) & (excesso.min(axis=2) >= -1) & (excesso.max(axis=2) <= maximo) & (excesso.max(axis=2) > 0)
    return np.where(halo[:, :, None], vizinha, rgb).astype(np.uint8)


def ampliar(rgb, ppp):
    """Leva as imagens de menor resolução para a de trabalho: (imagem, ppp)."""
    if ppp > 0.85 * PPP_DE_TRABALHO:
        return rgb, ppp
    k = PPP_DE_TRABALHO / ppp
    tamanho = tuple(int(round(v * k)) for v in rgb.shape[1::-1])
    maior = cv2.resize(rgb, tamanho, interpolation=cv2.INTER_CUBIC)
    # A interpolação cúbica também passa dos limites: fica entre o mínimo e o máximo dos vizinhos.
    q = np.ones((3, 3), np.uint8)
    baixo = cv2.resize(cv2.erode(rgb, q), tamanho, interpolation=cv2.INTER_NEAREST)
    alto = cv2.resize(cv2.dilate(rgb, q), tamanho, interpolation=cv2.INTER_NEAREST)
    return np.clip(maior, baixo, alto), ppp * k


def reforcar_tracos(rgb, mm):
    """Os traços com cerca de um píxel saem acinzentados: devolve-se-lhes o preto no eixo."""
    _, lisa = cores_lisas(rgb)
    y, x = distance_transform_edt(~lisa, return_distances=False, return_indices=True)
    fundo = np.maximum(rgb[y, x].astype(np.float32), 1)
    cor = rgb.astype(np.float32)
    # Mistura do fundo com preto: as três componentes descem na mesma proporção.
    brilho = (cor * fundo).sum(axis=2) / (fundo ** 2).sum(axis=2)
    mistura = np.abs(cor - brilho[:, :, None] * fundo).max(axis=2) < 22
    escuro = np.where(mistura & ~lisa & (fundo.max(axis=2) > 100), np.clip(1 - brilho, 0, 1), 0).astype(np.float32)
    # Entre duas cores diferentes, o traço mistura-se com ambas: compara-se com a mais escura delas.
    claridade = rgb.max(axis=2)
    vizinha = cv2.erode(np.where(lisa, claridade, 255).astype(np.uint8), np.ones((9, 9), np.uint8)).astype(np.float32)
    contraste = np.clip(1 - claridade / np.maximum(vizinha, 1), 0, 1)
    escuro = np.where((contraste > 0.4) & ~lisa, np.maximum(escuro, contraste), escuro)
    escuro[contraste < 0.08] = 0  # passagem de uma cor clara para outra mais escura
    # Uma curva de nível sobre o verde de uma árvore é escura, mas continua castanha.
    verde = np.abs(cor - np.array(PALETA["verde"], np.float32)).max(axis=2) < 60
    perto = cv2.dilate(verde.astype(np.uint8), np.ones((9, 9), np.uint8)) > 0
    acastanhado = perto & (cor[:, :, 0] - cor[:, :, 2] > 18) & (cor[:, :, 0] >= cor[:, :, 1] - 6)
    escuro[acastanhado] = 0
    # Uma faixa cinzenta estreita também não tem zona lisa, mas não é um traço.
    cinzento = np.abs(cor - np.array(PALETA["edificio"], np.float32)).max(axis=2) < 16
    escuro[cinzento & (cv2.blur(cinzento.astype(np.float32), (3, 3)) > 0.5)] = 0
    escuro[(claridade < 60) & ~acastanhado] = 1
    lado = max(3, int(round(0.13 * mm)) | 1)
    maximo = cv2.dilate(escuro, np.ones((lado, lado), np.uint8))
    fraco = (escuro > 0) & (maximo > 0.45) & (maximo < 0.98)
    # Um traço repartido por dois píxeis fica com a espessura de um: apaga-se o que se afasta do eixo.
    suave = cv2.GaussianBlur(escuro, (0, 0), 1.2)
    eixo = suave / np.maximum(cv2.dilate(suave, np.ones((5, 5), np.uint8)), 1e-3)
    fino = np.clip((eixo - 0.6) / 0.3, 0, 1)
    novo = np.where(fraco, np.minimum(escuro / np.maximum(maximo, 0.01), 1) * fino, escuro)
    saida = np.where(fraco[:, :, None], fundo * (1 - novo[:, :, None]), cor).round().astype(np.uint8)
    # Numa faixa amarela ou verde-azeitona estreita entre dois traços, o avivamento altera a cor mas não o tom.
    r, g, b = (saida[:, :, i].astype(np.float32) for i in range(3))
    saida[(r > 200) & (g > 0.72 * r) & (g < 0.9 * r) & (b < 105) & ~lisa] = PALETA["terreno_aberto"]
    saida[(r > 150) & (g > 0.92 * r) & (g < r) & (b < 0.45 * r) & ~lisa] = PALETA["area_interdita"]
    saida[(saida.max(axis=2) < 75) & ~lisa & ~acastanhado] = 0
    return saida
