"""Regularização de contornos: lados retos com quinas vivas e curvas suaves.

Um contorno tirado de píxeis tem as quinas comidas e as curvas aos degraus. Aqui
cada contorno é dividido em lados retos e curvas; os lados são ajustados a retas,
cujas interseções repõem as quinas, e as curvas passam a curvas de Bézier.

Os contornos resultantes são listas de (x, y, marca). A marca 1 indica que os dois
pontos seguintes são os pontos de controlo de uma curva até ao terceiro.
"""

import cv2
import numpy as np

CURVA = 1


def regularizar(pontos, mm, fechado=True, esquadria=False, tolerancia_mm=0.055,
                tinta=None):
    """pontos: contorno denso, em píxeis. mm: píxeis por milímetro.

    esquadria: alinha os lados quase perpendiculares, como nos edifícios.
    tinta: função (x, y) que diz se há traço nesse ponto; confirma as quinas vivas.
    """
    pontos = np.asarray(pontos, np.float64)
    if fechado and esquadria:
        retangulo = _retangulo(pontos, mm)
        if retangulo is not None:
            return [(x, y, 0) for x, y in retangulo]
    tolerancia = tolerancia_mm * mm
    indices = _vertices(pontos, tolerancia, fechado)
    if len(indices) < (3 if fechado else 2):
        return [(x, y, 0) for x, y in pontos[indices]]
    lados = _retirar_ruido(_lados(pontos, indices, fechado), mm, fechado)
    retas = [_ajustar(lado, mm) for lado in lados]
    # O eixo de um traço grosso corta mais as quinas do que o limite de uma área.
    lados, retas = _repor_quinas(lados, retas, mm, fechado, 0.13 if fechado else 0.2, tinta)
    curvos = _lados_curvos(lados, tolerancia, fechado)
    retas = [None if c else r for c, r in zip(curvos, retas)]
    if esquadria:
        _por_em_esquadria(retas, lados, mm)
    return _sem_colineares(_montar(lados, curvos, retas, mm, fechado), mm, fechado)


def achatar(anel, passos=8):
    """Converte as curvas em segmentos: lista de (x, y)."""
    saida, i = [], 0
    while i < len(anel):
        x, y = anel[i][:2]
        saida.append((x, y))
        if len(anel[i]) > 2 and anel[i][2] & CURVA:
            p = [np.array(anel[(i + k) % len(anel)][:2], float) for k in range(4)]
            for t in np.arange(1, passos) / passos:
                q = ((1 - t) ** 3 * p[0] + 3 * t * (1 - t) ** 2 * p[1]
                     + 3 * t * t * (1 - t) * p[2] + t ** 3 * p[3])
                saida.append((q[0], q[1]))
            i += 3
        else:
            i += 1
    return saida


def _vertices(pontos, tolerancia, fechado):
    """Índices dos vértices de Douglas-Peucker, começando num canto se for fechado."""
    if fechado:
        # O ponto inicial é arbitrário: começa-se no mais afastado do centro.
        inicio = int(np.argmax(np.linalg.norm(pontos - pontos.mean(0), axis=1)))
        rodados = np.roll(pontos, -inicio, axis=0)
        cadeia = np.vstack([rodados, rodados[:1]])
    else:
        inicio, cadeia = 0, pontos
    ficam = np.zeros(len(cadeia), bool)
    ficam[[0, -1]] = True
    pilha = [(0, len(cadeia) - 1)]
    if fechado:
        meio = int(np.argmax(np.linalg.norm(cadeia - cadeia[0], axis=1)))
        ficam[meio] = True
        pilha = [(0, meio), (meio, len(cadeia) - 1)]
    while pilha:
        a, b = pilha.pop()
        if b - a < 2:
            continue
        corda = cadeia[b] - cadeia[a]
        v = cadeia[a + 1:b] - cadeia[a]
        n = np.linalg.norm(corda)
        d = np.abs(corda[0] * v[:, 1] - corda[1] * v[:, 0]) / n if n else np.linalg.norm(v, axis=1)
        k = int(np.argmax(d))
        if d[k] > tolerancia:
            k += a + 1
            ficam[k] = True
            pilha += [(a, k), (k, b)]
    indices = np.nonzero(ficam)[0]
    if fechado:
        indices = indices[:-1]
    return (indices + inicio) % len(pontos)


def _lados(pontos, indices, fechado):
    lados = []
    n = len(pontos)
    for i in range(len(indices) if fechado else len(indices) - 1):
        a, b = indices[i], indices[(i + 1) % len(indices)]
        lados.append(pontos[np.arange(a, b + 1 if b > a else b + n + 1) % n])
    return lados


def _comprimento(lado):
    return float(np.linalg.norm(lado[-1] - lado[0]))


def _flecha(lado):
    """Maior afastamento do contorno à corda do lado."""
    corda, v = lado[-1] - lado[0], lado - lado[0]
    return float(np.abs(corda[0] * v[:, 1] - corda[1] * v[:, 0]).max() / max(np.linalg.norm(corda), 1e-9))


def _viragem(a, b):
    """Ângulo, em graus, entre dois lados consecutivos."""
    u, v = a[-1] - a[0], b[-1] - b[0]
    return float(np.degrees(np.arctan2(u[0] * v[1] - u[1] * v[0], u @ v)))


def _retangulo(pontos, mm):
    """O retângulo que envolve o contorno, se este for um retângulo de quinas comidas."""
    contorno = pontos.astype(np.float32)
    caixa = cv2.minAreaRect(contorno)
    cheio = cv2.contourArea(contorno) / max(caixa[1][0] * caixa[1][1], 1e-9)
    if cheio < 0.86 or min(caixa[1]) < 0.3 * mm:  # um círculo enche 0,79
        return None
    cantos = cv2.boxPoints(caixa).astype(np.float64)
    if max(np.linalg.norm(pontos - c, axis=1).min() for c in cantos) > 0.2 * mm:
        return None
    if max(-cv2.pointPolygonTest(contorno, tuple(map(float, (a + b) / 2)), True)
           for a, b in zip(cantos, np.roll(cantos, 1, axis=0))) > 0.08 * mm:
        return None
    afastamento = max(cv2.pointPolygonTest(cantos.astype(np.float32), tuple(map(float, p)), True)
                      for p in pontos)
    if afastamento >= 0.13 * mm:
        return None
    # A caixa toca nas saliências: cada lado recua até à posição mediana do contorno.
    retas = []
    centro = cantos.mean(0)
    for a, b in zip(cantos, np.roll(cantos, -1, axis=0)):
        comprido = np.linalg.norm(b - a)
        u = (b - a) / comprido
        dentro = np.array([-u[1], u[0]])
        if dentro @ (centro - a) < 0:
            dentro = -dentro
        ao_longo, fundo = (pontos - a) @ u, (pontos - a) @ dentro
        junto = (ao_longo > 0.2 * comprido) & (ao_longo < 0.8 * comprido) & (fundo < 0.13 * mm)
        retas.append((a + dentro * (np.median(fundo[junto]) if junto.any() else 0), u))
    return np.array([_intersecao(retas[i - 1], retas[i]) for i in range(4)])


def _retirar_ruido(lados, mm, fechado):
    """Funde lados seguidos que são um só lado reto com uma saliência ou um degrau mínimos.

    Numa curva as viragens têm todas o mesmo sentido; no ruído, o contorno sai da reta
    e volta a ela, com viragens nos dois sentidos.
    """
    lados = list(lados)
    for extensao in (6, 5, 4, 3, 2):
        i = 0
        while i < len(lados):
            n = len(lados)
            if n - extensao < (2 if fechado else 0) or not fechado and i + extensao > n:
                break
            grupo = [lados[(i + k) % n] for k in range(extensao)]
            if not _e_reta(grupo, mm):
                i += 1
                continue
            unido = np.vstack([grupo[0]] + [g[1:] for g in grupo[1:]])
            indices = {(i + k) % n for k in range(extensao)}
            resto = [l for k, l in enumerate(lados) if k not in indices]
            posicao = i - max(0, i + extensao - n)
            lados = resto[:posicao] + [unido] + resto[posicao:]
            i = posicao
    return lados


def _e_reta(grupo, mm):
    viragens = [_viragem(a, b) for a, b in zip(grupo, grupo[1:])]
    if len(grupo) > 2 and not (min(viragens) < 0 < max(viragens)):
        return False
    if len(grupo) == 2 and abs(viragens[0]) > 4:
        return False
    pontos = np.vstack(grupo)
    corda = pontos[-1] - pontos[0]
    comprido = np.linalg.norm(corda)
    # O ruído é pequeno face ao lado: não se apagam reentrâncias em lados curtos.
    if comprido < 1.0 * mm:
        return False
    ao_longo = (pontos - pontos[0]) @ corda / comprido
    if ao_longo.min() < -0.1 * mm or ao_longo.max() > comprido + 0.1 * mm:
        return False
    d = (pontos - pontos[0]) @ np.array([-corda[1], corda[0]]) / comprido
    # Reta robusta: a saliência não deve inclinar a referência.
    perto = np.abs(d - np.median(d)) <= 0.13 * mm
    d = d - np.polyval(np.polyfit(ao_longo[perto], d[perto], 1), ao_longo)
    return np.abs(d).max() < 0.13 * mm and np.mean(np.abs(d) > 0.06 * mm) < 0.25


def _repor_quinas(lados, retas, mm, fechado, folga_mm, tinta=None):
    """Retira os troços curtos que cortam uma quina entre dois lados retos.

    Uma quina cortada e um canto arredondado dão contornos parecidos. Distingue-os o
    ponto onde os lados se encontram: se o traço desenhado lá chega, a quina é viva.
    Sem essa prova, só se repõe a quina se o ponto ficar junto ao contorno.
    """
    lados, retas = list(lados), list(retas)
    # Num traço grosso, o eixo começa a cortar a quina mais longe dela.
    curto_mm, vao_mm = (0.5, 0.6) if fechado else (0.6, 1.0)

    def quina(i, quantos, sem_prova):
        """Ponto onde se encontram os lados antes e depois do grupo, se for quina."""
        n = len(lados)
        a, b = (i - 1) % n, (i + quantos) % n
        grupo = [(i + k) % n for k in range(quantos)]
        if not fechado and (i == 0 or i + quantos >= n) or retas[a] is None or retas[b] is None:
            return None
        limite = min(curto_mm * mm, _comprimento(lados[a]), _comprimento(lados[b]))
        if any(_comprimento(lados[k]) >= limite and retas[k] is not None for k in grupo):
            return None
        if np.linalg.norm(lados[grupo[-1]][-1] - lados[grupo[0]][0]) > vao_mm * mm:
            return None
        cadeia = [lados[k] for k in [a] + grupo + [b]]
        viragens = [_viragem(x, y) for x, y in zip(cadeia, cadeia[1:])]
        if min(viragens) < 0 < max(viragens):
            return None  # um degrau, e não uma quina cortada
        p = _intersecao(retas[a], retas[b])
        if p is None:
            return None
        distancia = min(np.linalg.norm(lados[k] - p, axis=1).min() for k in grupo)
        if (sem_prova and quantos == 1 and distancia < folga_mm * mm
                and (retas[i] is None or _comprimento(lados[i]) < 0.4 * mm)):
            return p
        provada = (tinta is not None and distancia < 0.4 * mm
                   and _chega_a_quina(p, retas[a][1], retas[b][1], tinta, 0 if fechado else 0.2 * mm))
        return p if provada else None

    # Primeiro os grupos maiores: um troço curto não serve de apoio a uma quina.
    # Sem prova na imagem, só na primeira volta: repetir acabaria por desfazer arcos.
    mudou = primeira = True
    while mudou:
        mudou = False
        for quantos in (3, 2, 1):
            i = 0
            while i < len(lados) and len(lados) > quantos + 2:
                p = quina(i, quantos, primeira)
                if p is None:
                    i += 1
                    continue
                n = len(lados)
                a, b = (i - 1) % n, (i + quantos) % n
                lados[a] = np.vstack([lados[a], p])
                lados[b] = np.vstack([p, lados[b]])
                for k in sorted(((i + k) % n for k in range(quantos)), reverse=True):
                    del lados[k], retas[k]
                mudou = True
        primeira = False
    return lados, retas


def _chega_a_quina(p, u, v, tinta, meia_largura):
    """Há traço na quina? Num traço grosso, vê-se no bico exterior, que um arco não tem."""
    if meia_largura:
        fora = u - v
        fora = fora / max(np.linalg.norm(fora), 1e-9)
        # Com viragem t, o bico fica a meia_largura / cos(t / 2) do eixo.
        meio = np.sqrt(max((1 + u @ v) / 2, 0.05))
        bico = meia_largura / meio
        if bico < 1.15 * meia_largura:
            return False  # viragem pequena: o bico não se distingue de um arco
        # Um píxel de folga para o erro das retas; num arco continua a não haver traço.
        p = p + fora * (meia_largura + 0.5 * (bico - meia_largura) - 1)
        return bool(tinta(p[0], p[1]))
    # Contorno fino: a posição estimada pode falhá-lo por um píxel.
    return any(tinta(p[0] + dx, p[1] + dy) for dx, dy in ((0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)))


def _previsto(lados, viragem, i):
    """Flecha que o lado teria se as viragens nas pontas fossem de um arco."""
    j = (i + 1) % len(lados)
    return _comprimento(lados[i]) * np.radians(abs(viragem[i]) + abs(viragem[j])) / 16


def _lados_curvos(lados, tolerancia, fechado):
    """Marca os lados que pertencem a uma curva: viragens pequenas e seguidas."""
    n = len(lados)
    curvos = [False] * n
    viragem = {i: _viragem(lados[i - 1], lados[i]) for i in (range(n) if fechado else range(1, n))}

    def candidato(i):
        """O lado tem de arquear o que as viragens nas pontas fazem prever (c·θ/8)."""
        j = (i + 1) % n
        if i not in viragem or j not in viragem:
            return False
        v, w = viragem[i], viragem[j]
        if v * w <= 0 or min(abs(v), abs(w)) < 5 or max(abs(v), abs(w)) > 60:
            return False
        previsto = _previsto(lados, viragem, i)
        return previsto < 0.5 * tolerancia or _flecha(lados[i]) > 0.5 * previsto

    marcas = [candidato(i) for i in range(n)]
    if fechado and all(marcas):
        return [n >= 5] * n
    for i in range(n):
        if not marcas[i] or (marcas[i - 1] and (fechado or i > 0)):
            continue
        serie = [i]
        while marcas[(serie[-1] + 1) % n]:
            serie.append((serie[-1] + 1) % n)
        # Um só lado só é curva se arquear claramente.
        k = serie[0]
        if len(serie) >= 2 or _flecha(lados[k]) > 0.6 * max(tolerancia, _previsto(lados, viragem, k)):
            for k in serie:
                curvos[k] = True
    return curvos


def _ajustar(lado, mm):
    """Reta (ponto, direção) ajustada ao lado, ou None se for curto de mais."""
    if _comprimento(lado) < 0.25 * mm:
        return None
    corte = max(1, min(int(0.12 * mm), len(lado) // 5))
    miolo = lado[corte:-corte]
    if len(miolo) < 4:
        miolo = lado
    for _ in range(3):
        centro = miolo.mean(0)
        direcao = np.linalg.svd(miolo - centro, full_matrices=False)[2][0]
        # Os píxeis mais desviados vêm de símbolos vizinhos e inclinariam a reta.
        d = np.abs((miolo - centro) @ np.array([-direcao[1], direcao[0]]))
        bons = d <= 2 * np.median(d) + 0.3
        if bons.all() or bons.sum() < 4:
            break
        miolo = miolo[bons]
    if direcao @ (lado[-1] - lado[0]) < 0:
        direcao = -direcao
    return centro, direcao


def _por_em_esquadria(retas, lados, mm, desvio_max=6.0):
    """Roda ligeiramente os lados quase paralelos ou perpendiculares ao principal."""
    dados = [(i, np.degrees(np.arctan2(r[1][1], r[1][0])), _comprimento(l))
             for i, (r, l) in enumerate(zip(retas, lados)) if r is not None]
    if len(dados) < 3:
        return

    def diferenca(a, b):
        return (a - b + 45) % 90 - 45

    def apoio(ref):
        return sum(c for _, a, c in dados if abs(diferenca(a, ref)) < 3)

    principal = max((a for _, a, _ in dados), key=apoio)
    perto = [(diferenca(a, principal), c) for _, a, c in dados if abs(diferenca(a, principal)) < 3]
    if len(perto) < 3:
        return
    principal += sum(d * c for d, c in perto) / sum(c for _, c in perto)
    for i, angulo, comprimento in dados:
        d = diferenca(angulo, principal)
        # Nunca desloca as pontas do lado mais do que 0,06 mm.
        if abs(d) < desvio_max and np.sin(np.radians(abs(d))) * comprimento / 2 < 0.06 * mm:
            novo = np.radians(angulo - d)
            retas[i] = (retas[i][0], np.array([np.cos(novo), np.sin(novo)]))


def _intersecao(r, s):
    (p, u), (q, v) = r, s
    det = u[0] * v[1] - u[1] * v[0]
    if abs(det) < np.sin(np.radians(12)):
        return None
    d = q - p
    return p + u * (d[0] * v[1] - d[1] * v[0]) / det


def _montar(lados, curvos, retas, mm, fechado):
    n = len(lados)
    vertices = []
    for i, lado in enumerate(lados):
        original, reta = lado[0], retas[i]
        anterior = retas[i - 1] if fechado or i else None
        if anterior is None or reta is None:
            vertices.append(_projetar(original, anterior if reta is None else reta))
            continue
        p = _intersecao(anterior, reta)
        perto = p is not None and np.linalg.norm(p - original) <= 0.2 * mm
        vertices.append(p if perto else original)
    if not fechado:
        vertices.append(_projetar(lados[-1][-1], retas[-1]))

    total = len(vertices)
    saida = []
    for k in range(n):
        p, q = vertices[k], vertices[(k + 1) % total]
        if not curvos[k]:
            saida.append((p[0], p[1], 0))
            continue
        corda = np.linalg.norm(q - p)
        t0 = _tangente(vertices, curvos, k, fechado)
        t1 = _tangente(vertices, curvos, k + 1, fechado)
        volta = np.arccos(np.clip(t0 @ t1, -1, 1))
        braco = corda / (3 * max(np.cos(volta / 4) ** 2, 0.3))
        c0, c1 = p + t0 * braco, q - t1 * braco
        curva = achatar([(*p, CURVA), (*c0, 0), (*c1, 0), (*q, 0)])
        afastamento = max(np.linalg.norm(lados[k] - c, axis=1).min() for c in curva)
        if afastamento > 0.1 * mm:  # a curva não segue o contorno: fica o lado reto
            saida.append((p[0], p[1], 0))
            continue
        saida += [(p[0], p[1], CURVA), (c0[0], c0[1], 0), (c1[0], c1[1], 0)]
    if not fechado:
        saida.append((vertices[-1][0], vertices[-1][1], 0))
    return saida


def _sem_colineares(anel, mm, fechado):
    """Retira vértices a meio de um lado reto, que não lhe alteram a forma."""
    trocos = []  # um por vértice: (vértice, pontos de controlo da curva que dele parte)
    i = 0
    while i < len(anel):
        passo = 3 if anel[i][2] & CURVA else 1
        trocos.append(anel[i:i + passo])
        i += passo
    i = 0
    while i < len(trocos) and len(trocos) > 3:
        n = len(trocos)
        antes, este, depois = trocos[i - 1], trocos[i], trocos[(i + 1) % n]
        if (fechado or 0 < i < n - 1) and len(antes) == len(este) == 1:
            a, p, b = (np.array(t[0][:2]) for t in (antes, este, depois))
            corda = b - a
            comprido = max(np.linalg.norm(corda), 1e-9)
            desvio = abs(corda[0] * (p - a)[1] - corda[1] * (p - a)[0]) / comprido
            if desvio < 0.03 * mm and 0 < (p - a) @ corda < comprido ** 2:
                del trocos[i]
                continue
        i += 1
    return [p for t in trocos for p in t]


def _projetar(p, reta):
    if reta is None:
        return p
    centro, direcao = reta
    return centro + direcao * ((p - centro) @ direcao)


def _tangente(vertices, curvos, k, fechado):
    """Direção no vértice k: a do lado reto vizinho ou a média numa curva."""
    n, total = len(curvos), len(vertices)

    def direcao(j):
        d = vertices[(j + 1) % total] - vertices[j % total]
        return d / max(np.linalg.norm(d), 1e-9)

    if not fechado and k == 0:
        return direcao(0)
    if not fechado and k == n:
        return direcao(n - 1)
    antes, depois = (k - 1) % n, k % n
    if not curvos[antes]:
        return direcao(antes)
    if not curvos[depois]:
        return direcao(depois)
    a, b = direcao(antes), direcao(depois)
    ca = np.linalg.norm(vertices[(antes + 1) % total] - vertices[antes])
    cb = np.linalg.norm(vertices[(depois + 1) % total] - vertices[depois])
    t = a * cb + b * ca  # o lado mais curto pesa mais
    return t / max(np.linalg.norm(t), 1e-9)


def area(anel):
    return abs(cv2.contourArea(np.array(achatar(anel), np.float32)))
