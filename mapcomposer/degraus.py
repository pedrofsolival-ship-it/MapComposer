"""Fachadas com pequenos degraus: troços paralelos ligados por ressaltos perpendiculares.

Um ressalto de poucos píxeis perde-se quando a fachada é ajustada a uma só reta, que fica
inclinada entre os troços. Aqui cada fachada é descrita por uma direção e por uma sequência
de afastamentos constantes; só fica se, desenhada, se parecer mais com a imagem.
"""

import numpy as np

from .formas import CURVA, _intersecao, _vertices


def repor_degraus(anel, eixo, validos, comparador, mm, ressalto_mm=0.09, ganho_min=5.0):
    """anel: contorno fechado já ajustado. eixo: pontos densos no meio do traço, e quais são de fiar."""
    eixo, validos = np.asarray(eixo, float), np.asarray(validos, bool)
    if np.linalg.norm(eixo[0] - eixo[-1]) < 1.5:
        eixo, validos = eixo[:-1], validos[:-1]
    if len(eixo) < 2 * mm:
        return anel
    direcoes = _direcoes(eixo, mm)
    # Um recorte grande separa fachadas numa volta e faz parte da mesma noutra.
    for tolerancia in (0.3, 0.5, 0.18):
        cantos = _vertices(eixo, tolerancia * mm, True)
        for k in range(len(cantos)):
            a, b = int(cantos[k]), int(cantos[(k + 1) % len(cantos)])
            indices = np.arange(a, b + 1 if b > a else b + len(eixo) + 1) % len(eixo)
            if np.linalg.norm(eixo[b] - eixo[a]) < 0.7 * mm:
                continue
            troco = _fachada(eixo[indices], validos[indices], direcoes, mm, ressalto_mm * mm)
            if troco is None:
                continue
            zona = _zona(comparador, eixo[indices], mm)
            antes = comparador.diferencas(anel, zona).sum()
            melhor = None
            # Um décimo de píxel ao longo de uma parede comprida pesa tanto como um ressalto.
            for desvio in (0.0, -0.15, 0.15, -0.3, 0.3):
                novo = _inserir(anel, eixo[a], eixo[b], troco[0], [(i, f, h + desvio) for i, f, h in troco[1]], mm)
                if novo is None:
                    break
                ganho = antes - comparador.diferencas(novo, zona).sum()
                if melhor is None or ganho > melhor[0]:
                    melhor = ganho, novo
            if melhor is None:
                continue
            ganho, novo = melhor
            a_mais = len(novo) - len(anel)
            # Com os mesmos lados, a direção do edifício vale mais do que acompanhar o ruído.
            folga = 0.05 * np.linalg.norm(eixo[b] - eixo[a]) if a_mais == 0 else 2.0
            if ganho > (ganho_min + 0.5 * a_mais if a_mais > 0 else -folga):
                anel = novo
    return anel


def _fachada(pontos, validos, direcoes, mm, ressalto):
    """Direção e troços [(início, fim, afastamento)] da fachada; None se não se conseguir ler."""
    base = np.degrees(np.arctan2(*(pontos[-1] - pontos[0])[::-1]))
    # As pontas pertencem aos cantos, que o contorno come.
    ao_longo = (pontos - pontos[0]) @ _vetor(base)
    serve = validos & (ao_longo > 0.12 * mm) & (ao_longo < ao_longo[-1] - 0.12 * mm)
    if serve.sum() < 0.45 * mm:
        return None
    melhor = None
    # Os ressaltos inclinam a corda: vale a direção do resto do edifício, se houver uma parecida.
    desvios = (direcoes - base + 45) % 90 - 45
    provavel = desvios[np.abs(desvios) < 24]
    inicio, folga = (base + min(provavel, key=abs), 2) if len(provavel) else (base, 10)
    for passo, alcance in ((1.0, folga), (0.25, 1)):
        centro = inicio if melhor is None else melhor[1]
        for angulo in np.arange(centro - alcance, centro + alcance + 1e-6, passo):
            custo, trocos = _em_trocos(pontos[serve], angulo, mm, ressalto)
            if melhor is None or custo < melhor[0]:
                melhor = custo, angulo, trocos
    _, angulo, trocos = melhor
    return (angulo, trocos) if len(trocos) > 1 or len(provavel) else None


def _direcoes(eixo, mm, passo=0.5):
    """Direções principais do contorno, em graus de 0 a 90: as dos lados e as suas perpendiculares.

    Vistos ao longo da direção certa, os pontos de cada troço juntam-se todos no mesmo afastamento.
    """
    angulos = np.arange(0, 90, passo)
    pontos = eixo - eixo.mean(0)
    notas = np.zeros(len(angulos))
    for k, angulo in enumerate(angulos):
        u = _vetor(angulo)
        for normal in (u, np.array([-u[1], u[0]])):
            conta = np.bincount(np.round((pontos @ normal + 4 * mm) - (pontos @ normal).min()).astype(int))
            notas[k] += (conta.astype(float) ** 2).sum()
    notas = (notas - np.median(notas)) / max(notas.max() - np.median(notas), 1e-9)
    saida = []
    for k in np.argsort(-notas):
        if notas[k] < 0.4 or len(saida) == 3:
            break
        if all(abs((angulos[k] - o + 45) % 90 - 45) > 8 for o in saida):
            saida.append(float(angulos[k]))
    return np.array(saida)


def _vetor(angulo):
    t = np.radians(angulo)
    return np.array([np.cos(t), np.sin(t)])


def _em_trocos(pontos, angulo, mm, ressalto, multa=14.0):
    """Divide a fachada em troços de afastamento constante: (custo, troços)."""
    u = _vetor(angulo)
    s, h = pontos @ u, pontos @ np.array([-u[1], u[0]])
    inicio = s.min()
    casa = (s - inicio).astype(int)
    n = casa.max() + 1
    ordem = np.lexsort((h, casa))
    contas = np.bincount(casa, minlength=n)
    fins = np.cumsum(contas)
    meio = np.full(n, np.nan)
    ha = contas > 0
    meio[ha] = h[ordem][(fins - contas + (contas - 1) // 2)[ha]]
    peso = ha.astype(float)
    valor = np.where(ha, meio, 0.0)
    valor[ha] -= (referencia := np.median(meio[ha]))
    s0, s1, s2 = (np.concatenate([[0], np.cumsum(peso * valor ** p)]) for p in (0, 1, 2))
    minimo = max(int(0.2 * mm), 4)
    if n < minimo:
        return np.inf, [(inicio, inicio + n, referencia)]
    custo, vem = np.full(n + 1, np.inf), np.zeros(n + 1, int)
    custo[0] = -multa
    for j in range(minimo, n + 1):
        i = np.arange(0, j - minimo + 1)
        w = s0[j] - s0[i]
        erro = s2[j] - s2[i] - (s1[j] - s1[i]) ** 2 / np.maximum(w, 1)
        c = custo[i] + erro + multa
        vem[j] = i[c.argmin()]
        custo[j] = c.min()
    trocos, j = [], n
    while j > 0:
        i = vem[j]
        w = s0[j] - s0[i]
        trocos.insert(0, [inicio + i, inicio + j, referencia + (s1[j] - s1[i]) / max(w, 1), w])
        j = i
    # Um ressalto mais pequeno do que um píxel da imagem não se distingue do ruído.
    k = 1
    while k < len(trocos):
        a, b = trocos[k - 1], trocos[k]
        if abs(a[2] - b[2]) < ressalto or min(a[3], b[3]) < 1:
            w = max(a[3] + b[3], 1)
            trocos[k - 1:k + 1] = [[a[0], b[1], (a[2] * a[3] + b[2] * b[3]) / w, a[3] + b[3]]]
            k = max(k - 1, 1)
        else:
            k += 1
    return custo[n], [tuple(t[:3]) for t in trocos]


def _inserir(anel, p, q, angulo, trocos, mm):
    """Troca o que está entre os cantos p e q pela fachada com ressaltos."""
    n = len(anel)
    pontos = np.array([v[:2] for v in anel], float)
    quina = [k for k in range(n) if not anel[k - 1][2] & CURVA and not anel[k - 2][2] & CURVA]
    if len(quina) < 3:
        return None
    i, j = (min(quina, key=lambda k: np.linalg.norm(pontos[k] - c)) for c in (p, q))
    if i == j or max(np.linalg.norm(pontos[i] - p), np.linalg.norm(pontos[j] - q)) > 0.45 * mm:
        return None
    u = _vetor(angulo)
    v = np.array([-u[1], u[0]])
    novos = []
    for a, b in zip(trocos, trocos[1:]):
        s = a[1]
        novos += [u * s + v * a[2], u * s + v * b[2]]

    def canto(k, vizinho, curvo, afastamento):
        """Onde a fachada encontra o lado seguinte, ou a projeção do canto antigo."""
        d = pontos[vizinho] - pontos[k]
        reta = (u * trocos[0][0] + v * afastamento, u)
        projetado = u * (pontos[k] @ u) + v * afastamento
        if curvo or np.linalg.norm(d) < 1e-6:
            return projetado
        cruza = _intersecao((pontos[k], d / np.linalg.norm(d)), reta)
        return cruza if cruza is not None and np.linalg.norm(cruza - pontos[k]) < 0.35 * mm else projetado
    primeiro = canto(i, (i - 1) % n, bool(anel[i - 3][2] & CURVA), trocos[0][2])
    ultimo = canto(j, (j + 1) % n, bool(anel[j][2] & CURVA), trocos[-1][2])
    todos = [primeiro, *novos, ultimo]
    if any((b - a) @ u < -0.5 for a, b in zip(todos, todos[1:])):
        return None
    fica = [anel[(j + 1 + k) % n] for k in range((i - j - 1) % n)]
    return ([(*map(float, t), 0) for t in todos[:-1]] + [(float(ultimo[0]), float(ultimo[1]), anel[j][2])]
            + fica)


def _zona(comparador, pontos, mm):
    altura, largura = comparador.conta.shape
    a = np.maximum(np.floor(pontos.min(0) - comparador.canto - 0.6 * mm).astype(int), 0)
    b = np.minimum(np.ceil(pontos.max(0) - comparador.canto + 0.6 * mm).astype(int) + 1, (largura, altura))
    b = np.maximum(b, a + 1)
    return int(a[0]), int(a[1]), int(b[0]), int(b[1])
