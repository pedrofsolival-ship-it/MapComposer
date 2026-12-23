"""Separação das cores de uma imagem digital limpa."""

import cv2
import numpy as np
from scipy.ndimage import distance_transform_edt
from skimage.measure import label, regionprops

# Cores (RGB) medidas numa exportação do OCAD com símbolos ISSprOM.
PALETA = {
    "branco": (255, 255, 255),
    "preto": (0, 0, 0),
    "edificio": (147, 149, 152),
    "terreno_aberto": (254, 191, 80),
    "terreno_aberto_irregular": (255, 219, 163),
    "area_interdita": (171, 166, 55),
    "pavimento": (242, 205, 171),
    "pavimento_transito": (231, 176, 125),
    "cobertura": (209, 211, 212),
    "cinzento_35": (178, 180, 182),
    "castanho": (207, 116, 24),
    "azul": (0, 174, 239),
    "azul_agua": (0, 192, 243),
    "azul_30": (185, 223, 242),
    "verde": (32, 180, 87),
    "verde_60": (142, 205, 147),
    "verde_30": (194, 228, 200),
    "roxo": (203, 156, 199),
    "roxo_escuro": (171, 74, 156),
}
NOMES = list(PALETA)
INDICE = {nome: i for i, nome in enumerate(NOMES)}
INDEFINIDO = 255
TOLERANCIA = 8

# Linhas desenhadas por cima das áreas, que as interrompem na imagem.
SOBREPOSTOS = ("castanho", "azul")


def classificar(rgb):
    """Atribui a cada píxel uma cor da paleta.

    Os píxeis de transição ficam com a cor conhecida mais próxima no espaço.
    """
    classes = np.full(rgb.shape[:2], INDEFINIDO, np.uint8)
    for i, cor in enumerate(PALETA.values()):
        baixo = [max(0, c - TOLERANCIA) for c in cor]
        alto = [min(255, c + TOLERANCIA) for c in cor]
        classes[cv2.inRange(rgb, np.array(baixo), np.array(alto)) > 0] = i
    if (classes == INDEFINIDO).all():
        raise ValueError("Nenhuma cor da imagem corresponde à paleta conhecida.")
    return preencher(classes, classes == INDEFINIDO)


def absorver_orlas(classes):
    """Riscas claras com um ou dois píxeis, ao lado de um edifício, são a orla de um traço e não uma cobertura."""
    claras = np.isin(classes, [INDICE[n] for n in ("branco", "cobertura", "cinzento_35")])
    quadrado = np.ones((3, 3), np.uint8)
    finas = claras & (cv2.morphologyEx(claras.astype(np.uint8), cv2.MORPH_OPEN, quadrado) == 0)
    # Entre um traço preto e uma curva de nível ou uma linha azul, a orla é mais larga.
    linhas = np.isin(classes, [INDICE[n] for n in SOBREPOSTOS]).astype(np.uint8)
    junto = cv2.dilate(linhas, np.ones((9, 9), np.uint8)) > 0
    finas |= junto & claras & (cv2.morphologyEx(claras.astype(np.uint8), cv2.MORPH_OPEN, np.ones((6, 6), np.uint8)) == 0)
    edificio = cv2.morphologyEx((classes == INDICE["edificio"]).astype(np.uint8), cv2.MORPH_OPEN, quadrado)
    # Só é orla se tocar no edifício; com um traço preto pelo meio é uma cobertura estreita.
    etiquetas = label(finas, connectivity=2)
    toca = np.unique(etiquetas[finas & (cv2.dilate(edificio, quadrado) > 0)])
    orla = finas & np.isin(etiquetas, toca[toca > 0])
    saida = _lascas_do_edificio(np.where(orla, INDICE["edificio"], classes).astype(np.uint8))
    # Uma faixa branca estreita junto a um edifício é uma cobertura que o avivamento clareou, e não floresta.
    branco = (classes == INDICE["branco"]).astype(np.uint8)
    estreita = (branco > 0) & (cv2.dilate(cv2.morphologyEx(branco, cv2.MORPH_OPEN, np.ones((6, 6), np.uint8)), quadrado) == 0)
    verde = np.isin(classes, [INDICE[n] for n in ("verde", "verde_60", "verde_30")]).astype(np.uint8)
    branca = estreita & ~orla & (cv2.dilate(edificio, np.ones((9, 9), np.uint8)) > 0) & (cv2.dilate(verde, np.ones((9, 9), np.uint8)) == 0)
    return np.where(branca, INDICE["cobertura"], saida).astype(np.uint8)


def _lascas_do_edificio(classes, maximo=60, voltas=9):
    """Lascas claras entre uma curva de nível e o contorno de um edifício continuam o edifício do outro lado da curva."""
    claras = np.isin(classes, [INDICE[n] for n in ("branco", "cobertura", "cinzento_35", "pavimento")])
    linhas = np.isin(classes, [INDICE[n] for n in SOBREPOSTOS]).astype(np.uint8)
    perto = cv2.dilate(linhas, np.ones((13, 13), np.uint8)) > 0
    saida = classes.copy()
    n, etiquetas, medidas, _ = cv2.connectedComponentsWithStats(claras.astype(np.uint8), connectivity=4)
    pequenas = np.nonzero(medidas[:, 4] <= maximo)[0]
    tocam = np.intersect1d(pequenas, np.unique(etiquetas[perto & claras]))
    quadrado = np.ones((3, 3), np.uint8)
    for i in tocam[tocam > 0]:
        x, y, w, h, _ = medidas[i]
        janela = np.s_[max(y - voltas, 0):y + h + voltas, max(x - voltas, 0):x + w + voltas]
        aqui, lasca = classes[janela], etiquetas[janela] == i
        livre = (aqui != INDICE["preto"]).astype(np.uint8)
        tela = lasca.astype(np.uint8)
        for _ in range(voltas):
            tela = cv2.dilate(tela, quadrado) & livre
        vizinhas = aqui[(tela > 0) & ~lasca & ~np.isin(aqui, [INDICE[n] for n in SOBREPOSTOS])]
        if len(vizinhas) and (vizinhas == INDICE["edificio"]).mean() > 0.7:
            saida[janela][lasca] = INDICE["edificio"]
    return saida


def preencher(classes, mascara):
    """Substitui os píxeis da máscara pela classe do píxel exterior mais próximo."""
    if not mascara.any() or mascara.all():
        return classes.copy()
    linhas, colunas = distance_transform_edt(
        mascara, return_distances=False, return_indices=True
    )
    return classes[linhas, colunas]


def _simbolos_de_arvore(classes, verde, maximo):
    """Junta ao anel verde de cada árvore o centro, a orla branca e a transição."""
    vizinhanca = np.ones((3, 3), np.uint8)
    junto_ao_verde = cv2.dilate(verde.astype(np.uint8), vizinhanca) > 0
    arvores = verde.copy()
    for candidatos in (classes == INDICE["branco"], classes != INDICE["verde"]):
        etiquetas = label(candidatos, connectivity=1)
        tamanhos = np.bincount(etiquetas.ravel())
        pequenos = np.zeros(len(tamanhos), bool)
        pequenos[np.unique(etiquetas[junto_ao_verde])] = True
        pequenos[0] = False
        arvores |= (pequenos & (tamanhos <= maximo))[etiquetas]
    return cv2.dilate(arvores.astype(np.uint8), vizinhanca) > 0


def retirar_sobrepostos(classes, mm, sob_arvores=None):
    """Reconstitui o que está por baixo de curvas de nível, linhas azuis e árvores.

    mm: píxeis por milímetro; sob_arvores: máscara de árvores que os traços por cima dividem.
    """

    def finos(nomes):
        # Manchas largas da mesma cor são áreas do mapa e não se retiram.
        mascara = np.isin(classes, [INDICE[n] for n in nomes])
        # As árvores são anéis com cerca de 0,3 mm; uma sebe verde pode ter pouco mais de 0,5 mm.
        lado = {"verde": 0.5, "azul": 0.6}.get(nomes[0], 0.75)
        disco = cv2.getStructuringElement(cv2.MORPH_ELLIPSE, (int(lado * mm) | 1,) * 2)
        largas = cv2.morphologyEx(mascara.astype(np.uint8), cv2.MORPH_OPEN, disco)
        # A abertura corta os cantos das manchas: devolvem-se os píxeis encostados.
        return mascara & ~(cv2.dilate(largas, np.ones((5, 5), np.uint8)) > 0)

    # Sob as árvores não se prolonga o preto: um contorno alastraria a todo o símbolo.
    arvores = _simbolos_de_arvore(classes, finos(("verde",)), 1.5 * mm * mm)
    if sob_arvores is not None:
        arvores = arvores | sob_arvores
    preto = classes == INDICE["preto"]
    # Nem os píxeis soltos de transição, que não são cor de área nenhuma.
    quadrado = np.ones((3, 3), np.uint8)
    uniforme = cv2.erode(classes, quadrado) == cv2.dilate(classes, quadrado)
    soltos = cv2.dilate(uniforme.astype(np.uint8), quadrado) == 0
    base = np.where(arvores, preencher(classes, arvores | preto | soltos), classes)
    _continuar_sob_arvores(base, arvores)
    _refazer_canteiros(base, arvores, mm)
    return _preencher_sem_atravessar(base, (finos(("castanho",)) | finos(("azul",))) & ~arvores, preto | (soltos & ~arvores))


def _continuar_sob_arvores(base, arvores, voltas=150):
    """Sob cada árvore, as cores à volta encontram-se em linhas suaves, sem bicos para o centro.

    Resolve-se a equação de Laplace para cada cor, com o que se vê em redor como fronteira;
    cada píxel fica com a cor de maior peso.
    """
    for regiao in regionprops(label(arvores, connectivity=2)):
        y0, x0, y1, x1 = regiao.bbox
        janela = (slice(max(y0 - 1, 0), y1 + 1), slice(max(x0 - 1, 0), x1 + 1))
        sob = np.zeros(base[janela].shape, bool)
        dy, dx = y0 - janela[0].start, x0 - janela[1].start
        sob[dy:dy + y1 - y0, dx:dx + x1 - x0] = regiao.image
        orla = (cv2.dilate(sob.astype(np.uint8), np.ones((3, 3), np.uint8)) > 0) & ~sob
        cores = np.unique(base[janela][orla])
        if len(cores) < 2 or regiao.area > 20000:
            continue
        nucleo = np.array([[0, 1, 0], [1, 0, 1], [0, 1, 0]], np.float32) / 4
        pesos = []
        for cor in cores:
            fixo = (base[janela] == cor).astype(np.float32)
            w = fixo.copy()
            for _ in range(voltas):
                w = np.where(sob, cv2.filter2D(w, -1, nucleo, borderType=cv2.BORDER_REPLICATE), fixo)
            pesos.append(w)
        base[janela][sob] = cores[np.argmax(pesos, axis=0)[sob]]


def _preencher_sem_atravessar(classes, mascara, barreira):
    """Alastra as cores vizinhas por baixo de uma linha fina.

    A cor avança só dentro da máscara, pelo que não passa para o outro lado de um
    contorno preto nem lhe altera a espessura.
    """
    saida = np.pad(classes, 1, constant_values=INDEFINIDO)
    falta = np.pad(mascara, 1)
    fonte = np.pad(~mascara & ~barreira, 1)
    largura = saida.shape[1]
    saida, falta, fonte = saida.ravel(), falta.ravel(), fonte.ravel()
    por_fazer = np.nonzero(falta)[0]
    passos = (-1, 1, -largura, largura, -largura - 1, -largura + 1, largura - 1, largura + 1)
    while len(por_fazer):
        feito = np.zeros(len(por_fazer), bool)
        cor = np.zeros(len(por_fazer), np.uint8)
        for passo in passos:
            novo = ~feito & fonte[por_fazer + passo]
            cor[novo] = saida[por_fazer[novo] + passo]
            feito |= novo
        if not feito.any():
            break
        saida[por_fazer[feito]] = cor[feito]
        fonte[por_fazer[feito]] = True
        por_fazer = por_fazer[~feito]
    resultado = saida.reshape(-1, largura)[1:-1, 1:-1]
    if len(por_fazer):  # bocados cercados só por preto
        resto = np.zeros(saida.size, bool)
        resto[por_fazer] = True
        resultado = preencher(resultado, resto.reshape(-1, largura)[1:-1, 1:-1])
    return resultado


def _refazer_canteiros(base, arvores, mm):
    """Uma árvore em cima da margem de um canteiro não o corta.

    Sob cada árvore, o canteiro ocupa o que fica entre os seus lados visíveis. O
    contorno preto que sai de baixo da árvore mostra até onde ele vai, cantos incluídos.
    """
    aberto = base == INDICE["terreno_aberto"]
    preto = (base == INDICE["preto"]).astype(np.uint8)
    lado = int(0.3 * mm)
    grosso = cv2.morphologyEx(preto, cv2.MORPH_OPEN, np.ones((lado, lado), np.uint8))
    contorno = (preto > 0) & (cv2.dilate(grosso, np.ones((5, 5), np.uint8)) == 0)
    margem = 4
    for regiao in regionprops(label(arvores, connectivity=1)):
        y0, x0, y1, x1 = regiao.bbox
        janela = (slice(max(y0 - margem, 0), y1 + margem), slice(max(x0 - margem, 0), x1 + margem))
        sob = np.zeros(arvores[janela].shape, np.uint8)
        dy, dx = y0 - janela[0].start, x0 - janela[1].start
        sob[dy:dy + y1 - y0, dx:dx + x1 - x0] = regiao.image
        orla = (cv2.dilate(sob, np.ones((3, 3), np.uint8), iterations=margem) > 0) & ~arvores[janela]
        visivel = aberto[janela] & orla
        if visivel.sum() < 3:
            continue
        casco = _casco(visivel)
        # O casco do contorno chega à orla exterior da linha; recua-se um píxel.
        com_contorno = cv2.erode(_casco(visivel | (contorno[janela] & orla)), np.ones((3, 3), np.uint8))
        base[janela][((casco | com_contorno) > 0) & (sob > 0)] = INDICE["terreno_aberto"]


def _casco(mascara):
    yy, xx = np.nonzero(mascara)
    tela = np.zeros(mascara.shape, np.uint8)
    cv2.fillConvexPoly(tela, cv2.convexHull(np.column_stack([xx, yy]).astype(np.int32)), 1)
    return tela


def procurar_tinta(classes):
    """Função (x, y) que diz se há traço preto num ponto.

    Uma linha ou uma árvore por cima esconde o traço: conta como se ele lá estivesse.
    """
    mapa = np.isin(classes, [INDICE[n] for n in ("preto", "verde") + SOBREPOSTOS])

    def tinta(x, y):
        lin, col = int(round(y)), int(round(x))
        return 0 <= lin < mapa.shape[0] and 0 <= col < mapa.shape[1] and mapa[lin, col]
    return tinta
