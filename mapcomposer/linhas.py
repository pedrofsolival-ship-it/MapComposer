"""Reconhecimento de linhas pretas grossas (muros intransponíveis)."""

import cv2
import numpy as np
from scipy.ndimage import binary_erosion, binary_fill_holes, distance_transform_edt, map_coordinates
from skimage.measure import label, regionprops
from skimage.morphology import skeletonize

from .cores import INDICE
from .ajuste import Comparador, encostar_quinas, fundo_visivel
from .curvas import ajustar_linha, centrar, quinas_vivas, tinta_no_ponto
from .formas import CURVA, achatar, regularizar

MURO_ESPESSO_MM = 0.70  # muralhas: medido em mapas com muros de duas espessuras (0,40 e 0,70 mm)
ESPESSO_MM = 0.58  # largura a partir da qual um muro é uma muralha
VIZINHOS = [(-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (-1, 1), (1, -1), (1, 1)]


def extrair_muros(classes, mm, largura_min_mm=0.3, comprimento_min_mm=0.8, tinta=None, rgb=None):
    """Devolve linhas (pontos em píxeis) no eixo dos traços pretos grossos."""
    preto = (classes == INDICE["preto"]).astype(np.uint8)
    if rgb is not None:  # a classificação junta dois traços vizinhos; os meios-tons separam-nos
        preto &= rgb.max(axis=2) < 165
    aneis = _aneis_redondos(preto, mm)
    lado = max(3, int(round(largura_min_mm * mm)))
    disco = cv2.getStructuringElement(cv2.MORPH_ELLIPSE, (lado, lado))
    grosso = cv2.morphologyEx(preto, cv2.MORPH_OPEN, disco)
    raio = distance_transform_edt(np.pad(grosso, 1))[1:-1, 1:-1]
    caminhos = tracar(skeletonize(grosso > 0))
    caminhos = [(*t, k) for k, c in enumerate(juntar(podar(caminhos, raio), raio))
                for t in _dividir_por_espessura(c, raio, mm)]

    # A abertura arredonda os bicos dos traços: devolve-se o preto encostado a eles.
    traco = cv2.dilate(grosso, np.ones((5, 5), np.uint8)) & preto
    fundo = fundo_visivel(classes)
    if rgb is not None:
        escuridao = np.clip(1 - rgb.max(axis=2).astype(np.float32) / 145, 0, 1)
        no_bico = tinta_no_ponto(rgb, (0, 0, 0), 0.2 * mm)
        alheio = ~fundo & (preto == 0)
    linhas = aneis
    anterior = None  # o troço de outra espessura que acaba onde este começa
    for caminho, soltas, origem in caminhos:
        pontos = np.array(caminho, np.float32)[:, ::-1]
        fechado = len(pontos) > 3 and np.abs(pontos[0] - pontos[-1]).max() <= 1
        if fechado:
            pontos = _comecar_num_lado(pontos, int(0.8 * mm))
        if not fechado:
            todos = prolongar(pontos, raio)
            pontos = np.vstack([(todos if soltas[0] else pontos)[:1], pontos[1:-1], (todos if soltas[1] else pontos)[-1:]])
        comprimento = np.linalg.norm(np.diff(pontos, axis=0), axis=1).sum()
        if comprimento < comprimento_min_mm * mm:
            continue
        # Um ponto de muro é mais largo do que um muro e quase tão comprido como largo.
        if all(soltas) and comprimento < 1.3 * mm and max(raio[int(y), int(x)] for y, x in caminho) > 0.26 * mm:
            continue
        # Um muro de linha média só resiste à abertura aos bocados, sobretudo nas quinas: fica para os traços finos.
        if rgb is not None and _largura_medida(pontos, escuridao, mm) < (0.33 if comprimento < 1.5 * mm else 0.31):
            continue
        linha = regularizar(pontos, mm, fechado=False, tinta=tinta)
        largura = MURO_ESPESSO_MM if _espesso([raio[p] for p in caminho], mm) else 0.4
        linha = encostar_quinas(linha, traco, fundo, mm, largura)
        if rgb is not None and len(pontos) > 12:
            centrados, _, _, validos = centrar(pontos, rgb, (0, 0, 0))
            outra = ajustar_linha(centrados, mm, validos, fechado=fechado, tinta=no_bico,
                                  sugeridos=quinas_vivas(linha, False))
            comparador = Comparador(pontos, escuridao, alheio, mm, largura, False)
            linha = comparador.arredondar(comparador.preferir([linha, outra]), centrados)
            if not fechado:
                for _ in range(2):  # as duas pontas
                    linha = _endireitar_ponta(linha, comparador, mm)[::-1] if not any(p[2] for p in linha) else linha
                linha = _acertar_reta(linha, centrados, comparador, mm)
        if not soltas[0] and anterior and anterior[0] == origem:
            linhas[-1], linha = _fechar_quina(linhas[-1], linha, (anterior[1], largura), mm)
        linhas.append(linha)
        anterior = origem, largura
    return linhas


def _endireitar_ponta(linha, comparador, mm, curta_mm=1.0, viragem_max=50, folga=2.0):
    """Um traço fino que sai da ponta de um muro desvia-lhe o eixo: a ponta segue o lado reto de onde vem."""
    p = np.array([q[:2] for q in linha], float)
    tamanhos = np.linalg.norm(np.diff(p, axis=0), axis=1)
    resto = np.cumsum(tamanhos[::-1])[::-1]  # do início de cada lado até à ponta
    curtos = np.nonzero(resto < curta_mm * mm)[0]
    if not len(curtos) or curtos[0] == 0 or tamanhos[curtos[0] - 1] < mm:
        return linha
    k = curtos[0]
    u, v = (p[k] - p[k - 1]) / tamanhos[k - 1], p[-1] - p[k]
    if u @ v < np.cos(np.radians(viragem_max)) * np.linalg.norm(v):
        return linha
    ate = (p[-1] - p[k - 1]) @ u
    retas = [[*linha[:k], (*(p[k - 1] + u * (ate + d)), 0)] for d in np.arange(-0.2 * mm, 0.3 * mm, 0.5)]
    erros = [float(comparador.diferencas(r).sum()) for r in retas]
    melhor = int(np.argmin(erros))
    return retas[melhor] if erros[melhor] < float(comparador.diferencas(linha).sum()) + folga else linha


def _acertar_reta(linha, eixo, comparador, mm, curta_mm=4.0, desvio_mm=0.15, folga=2.0):
    """Num muro curto e reto, o esqueleto desvia-se nas pontas e inclina-o: a reta segue só o meio do traço.

    eixo: pontos no meio do traço.
    """
    p = np.array([q[:2] for q in linha], float)
    corda = p[-1] - p[0]
    comprimento = np.linalg.norm(corda)
    if len(p) > 3 or any(q[2] for q in linha) or not mm < comprimento < curta_mm * mm:
        return linha
    if np.abs((p - p[0]) @ np.array([-corda[1], corda[0]]) / comprimento).max() > desvio_mm * mm:
        return linha
    t = (eixo - p[0]) @ corda / comprimento
    meio = eixo[(t > 0.35 * mm) & (t < comprimento - 0.35 * mm)]
    if len(meio) < 6:
        return linha
    centro = meio.mean(0)
    u = np.linalg.svd(meio - centro)[2][0]
    u = u if u @ corda > 0 else -u
    ate = [(p[0] - centro) @ u, (p[-1] - centro) @ u]
    for k in (0, 1):
        def reta(d, k=k):
            return [(*(centro + u * (a + (d if i == k else 0))), 0) for i, a in enumerate(ate)]
        passos = np.arange(-0.3 * mm, 0.3 * mm, 0.5)
        ate[k] += passos[int(np.argmin([comparador.diferencas(reta(d)).sum() for d in passos]))]
    nova = [(*map(float, centro + u * a), 0) for a in ate]
    antes, depois = (float(comparador.diferencas(l).sum()) for l in (linha, nova))
    return nova if depois < antes + (folga if len(p) == 3 else 0) else linha


def _fechar_quina(antes, depois, larguras, mm, viragem_min=20, alcance_mm=1.0):
    """Dois troços de espessuras diferentes que se encontram numa quina: cada um vai até ao lado de fora do outro."""
    juntos = _ligar(antes, depois)
    if any(p[2] & CURVA for p in (*antes[-4:-1], *depois[:1])):
        return juntos
    a, b = (np.array([p[:2] for p in q], float) for q in (antes[-2:], depois[1::-1]))
    u, v = ((q[1] - q[0]) / max(np.linalg.norm(q[1] - q[0]), 1e-9) for q in (a, b))
    seno = u[0] * v[1] - u[1] * v[0]
    if abs(seno) < np.sin(np.radians(viragem_min)):
        return juntos
    d = b[1] - a[1]
    quina = a[1] + u * (d[0] * v[1] - d[1] * v[0]) / seno
    if max(np.linalg.norm(quina - q[1]) for q in (a, b)) > alcance_mm * mm:
        return juntos
    pontas = [quina + w * min(outra / 2 / abs(seno), 0.4) * mm for w, outra in zip((u, v), larguras[::-1])]
    return [*antes[:-1], (*map(float, pontas[0]), antes[-1][2])], [(*map(float, pontas[1]), depois[0][2]), *depois[1:]]


def _ligar(antes, depois, folga=1.0):
    """Leva as pontas de dois troços seguidos a um mesmo ponto, se tiver ficado um espaço entre elas."""
    p, q = (np.array(x[:2], float) for x in (antes[-1], depois[0]))
    if np.linalg.norm(q - p) <= folga:
        return antes, depois
    meio = (*map(float, (p + q) / 2), 0)
    return [*antes, meio], [meio, *depois]


def _comecar_num_lado(pontos, alcance):
    """Roda uma linha fechada para que não comece numa quina, que assim ficaria por acertar."""
    volta = pontos[:-1]
    if len(volta) < 4 * alcance:
        return pontos
    corda = np.linalg.norm(np.roll(volta, -alcance, axis=0) - np.roll(volta, alcance, axis=0), axis=1)
    i = int(corda.argmax())
    return np.vstack([volta[i:], volta[:i], volta[i:i + 1]])


def _largura_medida(pontos, escuridao, mm):
    """Largura mediana do traço, em mm, pela soma do preto de um lado ao outro do eixo, com os meios-tons."""
    p = np.asarray(pontos, float)
    lado = max(3, int(0.3 * mm))
    k = np.arange(lado, len(p) - lado, 2) if len(p) > 3 * lado else np.arange(len(p))
    d = p[np.minimum(k + lado, len(p) - 1)] - p[np.maximum(k - lado, 0)]
    n = np.stack([-d[:, 1], d[:, 0]], axis=1) / np.maximum(np.linalg.norm(d, axis=1), 1e-9)[:, None]
    passo = 0.25
    s = np.arange(0, 0.6 * mm, passo)
    total = 0
    for sinal in (1, -1):
        x, y = (p[k, i][:, None] + sinal * n[:, i][:, None] * s for i in (0, 1))
        v = map_coordinates(escuridao, [y, x], order=1, mode="nearest")
        total = total + (v * np.logical_and.accumulate(v > 0.1, axis=1)).sum(1) * passo
    return float(np.median(total)) / mm


def _largura(raio):
    """Largura de um traço, em píxeis, pela distância do seu eixo ao primeiro píxel de fora."""
    return 2 * raio - 1


def _espesso(raios, mm):
    return _largura(np.median(raios)) > ESPESSO_MM * mm


def _aneis_redondos(preto, mm, folga=0.09):
    """Muros em circunferência, como os de uma torre: linhas fechadas em quatro curvas (apaga-os da máscara)."""
    circulos = []
    for r in regionprops(label(preto, connectivity=2)):
        altura, largura = r.bbox[2] - r.bbox[0], r.bbox[3] - r.bbox[1]
        if not 1.2 * mm < max(altura, largura) < 5 * mm or min(altura, largura) < 0.85 * max(altura, largura):
            continue
        volta = binary_fill_holes(r.image)
        buraco = volta & ~r.image
        dentro, fora = np.sqrt(buraco.sum() / np.pi), np.sqrt(volta.sum() / np.pi)
        if not 0.24 * mm < fora - dentro < 0.6 * mm or dentro < 0.35 * mm:
            continue
        centro = np.argwhere(volta).mean(axis=0)
        orlas = [np.linalg.norm(np.argwhere(m & ~binary_erosion(np.pad(m, 1))[1:-1, 1:-1]) - centro, axis=1)
                 for m in (volta, buraco)]
        if any(np.ptp(np.percentile(d, (4, 96))) > 2 * folga * fora + 1 for d in orlas):
            continue
        x, y = centro[1] + r.bbox[1], centro[0] + r.bbox[0]
        raio, linha = (dentro + fora) / 2, []
        for a in range(4):
            u = np.round([np.cos(a * np.pi / 2), np.sin(a * np.pi / 2)])
            v = np.array([-u[1], u[0]])
            for p, tipo in ((u, CURVA), (u + 0.5523 * v, 0), (v + 0.5523 * u, 0)):
                linha.append((float(x + raio * p[0]), float(y + raio * p[1]), tipo))
        circulos.append(linha + [(*linha[0][:2], 0)])
        preto[r.slice][r.image] = 0
    return circulos


def _dividir_por_espessura(caminho, raio, mm, minimo_mm=1.2):
    """Separa os troços de muralha espessa: [(caminho, (a ponta inicial é livre, a final é livre))]."""
    espesso = np.array([_largura(raio[p]) > ESPESSO_MM * mm for p in caminho])
    limites = [0, *(np.nonzero(np.diff(espesso.astype(int)))[0] + 1), len(caminho)]
    # Um cruzamento ou uma quina alargam o traço num espaço curto: não mudam a espessura.
    while len(limites) > 2:
        tamanhos = np.diff(limites)
        i = int(tamanhos.argmin())
        if tamanhos[i] >= minimo_mm * mm:
            break
        limites = [l for k, l in enumerate(limites) if k in (0, len(limites) - 1) or k not in (i, i + 1)]
    # Junto a uma quina o eixo já se desvia para o outro troço: não serve para acertar os lados.
    longe, perto = int(1.2 * mm), int(0.4 * mm)
    folga = {l: perto if _vira(caminho, l, perto, longe) else 0 for l in limites[1:-1]}
    return [(caminho[a + folga.get(a, 0):b + 1 - folga.get(b, 0)], (a == 0, b == len(caminho)))
            for a, b in zip(limites, limites[1:])]


def _vira(caminho, i, perto, longe, angulo_min=30):
    """Diz se o caminho faz uma quina junto do ponto i."""
    p = np.array(caminho, float)
    a = p[max(i - perto, 0)] - p[max(i - longe, 0)]
    b = p[min(i + longe, len(p) - 1)] - p[min(i + perto, len(p) - 1)]
    return a @ b < np.cos(np.radians(angulo_min)) * np.linalg.norm(a) * np.linalg.norm(b)


def muros_espessos(linhas, classes, mm):
    """Diz, para cada linha de muro, se o traço preto que ela segue é o de uma muralha espessa."""
    raio = distance_transform_edt(np.pad(classes == INDICE["preto"], 1))[1:-1, 1:-1]
    # O eixo pode passar a um píxel do centro do traço.
    raio = cv2.dilate(raio.astype(np.float32), np.ones((3, 3), np.uint8))
    saida = []
    for linha in linhas:
        p = np.array(achatar(linha), float)[:, :2]
        t = np.concatenate([[0], np.cumsum(np.linalg.norm(np.diff(p, axis=0), axis=1))])
        s = np.linspace(0, t[-1], max(int(t[-1]), 3))
        x, y = (np.clip(np.round(np.interp(s, t, p[:, k])).astype(int), 0, classes.shape[1 - k] - 1) for k in (0, 1))
        saida.append(bool(t[-1] > 1.2 * mm and _espesso(raio[y, x], mm)))
    return saida


def tracar(esqueleto):
    """Divide um esqueleto em caminhos entre extremos e cruzamentos."""
    pontos = set(zip(*(eixo.tolist() for eixo in np.nonzero(esqueleto))))

    def vizinhos(p):
        todos = [(p[0] + a, p[1] + b) for a, b in VIZINHOS]
        todos = [q for q in todos if q in pontos]
        retos = [q for q in todos if q[0] == p[0] or q[1] == p[1]]
        # Uma diagonal já ligada por um vizinho reto não é outro ramo.
        return retos + [q for q in todos if q not in retos and not any(
            abs(q[0] - r[0]) + abs(q[1] - r[1]) == 1 for r in retos)]

    grafo = {p: vizinhos(p) for p in pontos}
    nos = [p for p in sorted(pontos) if len(grafo[p]) != 2]
    vistos, caminhos = set(), []

    def seguir(a, b):
        caminho = [a, b]
        vistos.update({(a, b), (b, a)})
        while len(grafo[b]) == 2:
            seguinte = next((q for q in grafo[b] if q != a), None)
            if seguinte is None or (b, seguinte) in vistos:
                break
            a, b = b, seguinte
            vistos.update({(a, b), (b, a)})
            caminho.append(b)
        return caminho

    for no in nos + sorted(pontos):
        for q in grafo[no]:
            if (no, q) not in vistos:
                caminhos.append(seguir(no, q))
    return caminhos


def podar(caminhos, raio):
    """Retira os ramos curtos que o esqueleto cria nos cantos dos traços."""
    grau = {}
    for c in caminhos:
        for p in (c[0], c[-1]):
            grau[p] = grau.get(p, 0) + 1
    ficam = []
    for c in caminhos:
        a, b = grau[c[0]], grau[c[-1]]
        solto = (a == 1) != (b == 1)
        cruzamento = c[-1] if a == 1 else c[0]
        if not (solto and len(c) <= 1.6 * raio[cruzamento] + 1):
            ficam.append(c)
    return ficam


def juntar(caminhos, raio, alcance=8, angulo_max=50):
    """Une, em cada cruzamento, os pares de caminhos que melhor se continuam."""
    def direcao(c, inicio):
        d = np.subtract(c[min(alcance, len(c) - 1)], c[0]) if inicio else np.subtract(
            c[max(-1 - alcance, -len(c))], c[-1])
        return d / max(np.linalg.norm(d), 1e-9)

    # Um cruzamento largo dá vários nós ligados por troços mínimos: contam como um só.
    grau = {}
    for c in caminhos:
        for p in (c[0], c[-1]):
            grau[p] = grau.get(p, 0) + 1
    grupo = {}

    def no(p):
        while p in grupo:
            p = grupo[p]
        return p

    restantes = []
    for c in caminhos:
        if grau[c[0]] > 1 and grau[c[-1]] > 1 and len(c) <= 2 * raio[c[0]] + 1 and c[0] != c[-1]:
            if no(c[0]) != no(c[-1]):
                grupo[no(c[0])] = no(c[-1])
        else:
            restantes.append(c)
    caminhos = restantes

    pontas = {}
    for i, c in enumerate(caminhos):
        for inicio in (True, False):
            pontas.setdefault(no(c[0] if inicio else c[-1]), []).append((i, inicio))
    par = {}
    for lista in pontas.values():
        candidatos = []
        for m, x in enumerate(lista):
            for y in lista[m + 1:]:
                if x[0] == y[0]:
                    continue
                cosseno = np.dot(direcao(caminhos[x[0]], x[1]), direcao(caminhos[y[0]], y[1]))
                desvio = 180 - np.degrees(np.arccos(np.clip(cosseno, -1, 1)))
                # Só dois caminhos no nó: é um canto do mesmo muro.
                if len(lista) == 2 or desvio <= angulo_max:
                    candidatos.append((desvio, x, y))
        for _, x, y in sorted(candidatos):
            if x not in par and y not in par:
                par[x], par[y] = y, x

    usados, resultado = set(), []

    def percorrer(i, inicio):
        total = []
        while i not in usados:
            usados.add(i)
            total += (caminhos[i] if inicio else caminhos[i][::-1])[1 if total else 0:]
            seguinte = par.get((i, not inicio))
            if seguinte is None:
                break
            i, inicio = seguinte
        return total

    livres = [(i, s) for i in range(len(caminhos)) for s in (True, False) if (i, s) not in par]
    for i, s in livres + [(i, True) for i in range(len(caminhos))]:
        if i not in usados:
            resultado.append(percorrer(i, s))
    return resultado


def prolongar(pontos, raio, alcance=8):
    """O esqueleto encolhe nas pontas; repõe o comprimento até ao fim do traço."""
    def ponta(p):
        d = p[0] - p[min(alcance, len(p) - 1)]
        x, y = np.clip(p[0], 0, (raio.shape[1] - 1, raio.shape[0] - 1)).astype(int)
        return p[0] + d / max(np.linalg.norm(d), 1e-9) * raio[y, x]
    return np.vstack([ponta(pontos), pontos[1:-1], ponta(pontos[::-1])]).astype(np.float32)
