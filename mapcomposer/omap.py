"""Gravação de mapas no formato OMAP (OpenOrienteering Mapper).

Usa como modelo um conjunto de símbolos .omap, do qual conserva cores e símbolos.
"""

import copy
import math
import re
import xml.etree.ElementTree as ET

NS = "http://openorienteering.org/apps/mapper/xml/v2"
PILAR_ALONGADO = "522.2"  # não existe na norma: criado a partir do muro (515)
MURO_LISO, PONTO_DE_MURO, MEIO_PONTO_DE_MURO = "513.7", "513.8", "513.9"  # idem, a partir de 513.1 e 513.2
TRIANGULO = "512.9"  # idem, a partir do interior dos edifícios (521.3)
PONTOS_CINZENTOS = "501.30"  # idem, a partir do pavimento com árvores dispersas (501.3)
PONTO_REDONDO = "204.9"  # idem, a partir da pedra (204), mais pequeno
MURALHA = "515.9"  # idem, a partir do muro (515), com a espessura medida nas muralhas
AUXILIARES = {
    MURALHA: ("515", "Impassable wall, thick (0.70 mm)", "Muralha intransponível, desenhada com 0,70 mm."),
    PONTO_REDONDO: ("204", "Small round object, meaning to be confirmed", "Ponto preto redondo, de significado por confirmar."),
    PONTOS_CINZENTOS: ("501.3", "Paved area with gray dots", "Pavimento com uma trama de pontos cinzentos."),
    TRIANGULO: ("521.3", "Bridge or tunnel entrance (ISSprOM 2019-2: 512.1)", "Triângulo da entrada de uma ponte ou de um túnel."),
    PILAR_ALONGADO: ("515", "Pillar, elongated", "Pilar alongado sob uma cobertura."),
    MURO_LISO: ("513.1", "Passable wall, without dots", "Muro transponível sem os pontos."),
    PONTO_DE_MURO: ("513.1", "Passable wall, dot", "Ponto de um muro transponível."),
    MEIO_PONTO_DE_MURO: ("513.2", "Passable retained wall, dot", "Meio ponto de um muro de suporte."),
}
ESCADA = "532."  # seguido da largura em centésimos de milímetro; derivado de 532.7
PASSAGEM = "512.8"  # seguido da inclinação das riscas, em múltiplos de 5 graus; derivado de 709
FECHO = 2 | 16  # ponto de fecho e fim de anel


def _n(nome):
    return f"{{{NS}}}{nome}"


def escrever(modelo, destino, objetos, ppp, escala):
    """Grava os objetos: lista de (código do símbolo, "area", "linha" ou "ponto", anéis em píxeis).

    Num ponto, o anel é [(x, y, ângulo em radianos)].
    """
    ET.register_namespace("", NS)
    arvore = ET.parse(modelo)
    raiz = arvore.getroot()
    geo = raiz.find(_n("georeferencing"))
    if geo is None or geo.get("scale") != str(escala):
        raise ValueError(f"O conjunto de símbolos não está na escala 1:{escala}.")
    # O modelo identifica as coordenadas locais com um nome antigo, que alguns programas recusam.
    projecao = geo.find(_n("projected_crs"))
    if projecao is not None and projecao.get("id") == "Local coordinates":
        projecao.set("id", "Local")
    _acertar_cores(raiz)
    usados = {codigo for codigo, _, _ in objetos}
    for codigo in AUXILIARES:
        if codigo in usados:
            _criar_auxiliar(raiz, codigo)
    for codigo in sorted(c for c in usados if e_escada(c)):
        _criar_escada(raiz, codigo)
    for codigo in sorted(c for c in usados if c.startswith(PASSAGEM) and len(c) == len(PASSAGEM) + 2):
        _criar_passagem(raiz, codigo)
    ids = {s.get("code"): s.get("id") for s in raiz.iter(_n("symbol")) if s.get("id") is not None}
    em_falta = sorted({codigo for codigo, _, _ in objetos} - ids.keys())
    if em_falta:
        raise ValueError(f"Símbolos inexistentes no modelo: {', '.join(em_falta)}")

    partes = list(raiz.iter(_n("objects")))
    for parte in partes:
        parte.clear()
        parte.set("count", "0")
    parte = partes[0]
    parte.set("count", str(len(objetos)))
    for codigo, tipo, aneis in objetos:
        if tipo == "ponto":
            x, y, angulo = aneis[0][0]
            objeto = ET.SubElement(parte, _n("object"), type="0", symbol=ids[codigo])
            if angulo:  # no Mapper, o sentido positivo é o contrário ao dos ponteiros
                objeto.set("rotation", f"{-angulo:.4f}")
            ET.SubElement(objeto, _n("coords"), count="1").text = (
                f"{round(x * 25400 / ppp)} {round(y * 25400 / ppp)};")
            continue
        coords = []
        for anel in aneis:
            pontos = [(int(round(p[0] * 25400 / ppp)), int(round(p[1] * 25400 / ppp)),
                       int(p[2]) if len(p) > 2 else 0) for p in anel]
            if tipo == "area" and (pontos[0][:2] != pontos[-1][:2] or pontos[-3][2]):
                pontos.append(pontos[0][:2] + (0,))
            if tipo == "area":
                pontos[-1] = pontos[-1][:2] + (FECHO,)
            coords += [f"{x} {y} {m}" if m else f"{x} {y}" for x, y, m in pontos]
        objeto = ET.SubElement(parte, _n("object"), type="1", symbol=ids[codigo])
        ET.SubElement(objeto, _n("coords"), count=str(len(coords))).text = ";".join(coords) + ";"
        padrao = ET.SubElement(objeto, _n("pattern"), rotation="0")
        ET.SubElement(padrao, _n("coord"), x="0", y="0")
    arvore.write(destino, encoding="UTF-8", xml_declaration=True)


def _acertar_cores(raiz):
    """Ajusta cores e medidas do modelo do Mapper às que o OCAD usa por omissão."""
    cores = {c.get("name"): c.get("priority") for c in raiz.iter(_n("color"))}
    # Raio interior e espessura dos anéis, em milésimos de mm, medidos numa exportação do OCAD.
    aneis = {"417": (350, 250), "530": (280, 220)}
    for simbolo in raiz.iter(_n("symbol")):
        area = simbolo.find(_n("area_symbol"))
        if simbolo.get("code") == "521.3" and area is not None and "Black 50%" in cores:
            area.set("inner_color", cores["Black 50%"])  # o modelo tem 60%
        if simbolo.get("code") in aneis and simbolo.find(_n("point_symbol")) is not None:
            raio, largura = aneis[simbolo.get("code")]
            simbolo.find(_n("point_symbol")).set("inner_radius", str(raio))
            simbolo.find(_n("point_symbol")).set("outer_width", str(largura))
        # As sebes estreitas têm 0,26 mm nas exportações medidas; o modelo tem 0,40 mm.
        if simbolo.get("code") in ("410.1", "408.3"):
            simbolo.find(_n("line_symbol")).set("line_width", "260")
        # Riscas da zona proibida: 0,20 mm a cada 1,25 mm, medidas em duas exportações.
        if simbolo.get("code") == "709":
            for padrao in simbolo.iter(_n("pattern")):
                padrao.set("line_spacing", "1250")
                padrao.set("line_width", "200")
        # O branco das árvores tapa o pavimento e as áreas, e não só o verde.
        if simbolo.get("code") in ("417", "418") and "White for railway" in cores:
            for ponto in simbolo.iter(_n("point_symbol")):
                if ponto.get("inner_radius") == "600":
                    ponto.set("inner_radius", "700")
                if ponto.get("inner_color", "-1") == cores.get("White over green"):
                    ponto.set("inner_color", cores["White for railway"])


def _criar_auxiliar(raiz, codigo):
    """Acrescenta ao mapa um símbolo fora da norma, tirado de um símbolo da norma."""
    base, nome, texto = AUXILIARES[codigo]
    simbolos = next(raiz.iter(_n("symbols")))
    lista = simbolos.findall(_n("symbol"))
    if any(s.get("code") == codigo for s in lista):
        return
    origem = next((s for s in lista if s.get("code") == base), None)
    if origem is None:
        raise ValueError(f"Símbolos inexistentes no modelo: {base}")
    novo = copy.deepcopy(origem)
    linha = novo.find(_n("line_symbol"))
    meio = linha.find(_n("mid_symbol")) if linha is not None else None
    if codigo == MURO_LISO and meio is not None:
        linha.remove(meio)
    elif codigo in (PONTO_DE_MURO, MEIO_PONTO_DE_MURO) and meio is not None:
        novo.set("type", "1")
        posicao = list(novo).index(linha)
        novo.remove(linha)
        novo.insert(posicao, meio.find(_n("symbol")).find(_n("point_symbol")))
        novo.find(_n("point_symbol")).set("rotatable", "true")
    elif codigo == MURALHA:
        linha.set("line_width", "700")
    elif codigo == PONTO_REDONDO:
        novo.find(_n("point_symbol")).set("inner_radius", "240")
    elif codigo == PONTOS_CINZENTOS:
        cinzento = next(c.get("priority") for c in raiz.iter(_n("color")) if c.get("name") == "Black 50%")
        next(novo.iter(_n("point_symbol"))).set("inner_color", cinzento)
    elif codigo == TRIANGULO:
        muro = next(s for s in lista if s.get("code") == "515")
        novo.find(_n("area_symbol")).set("inner_color", muro.find(_n("line_symbol")).get("color"))
    for icone in novo.findall(_n("icon")):
        novo.remove(icone)
    novo.set("id", str(max(int(s.get("id")) for s in lista) + 1))
    novo.set("code", codigo)
    novo.set("name", nome)
    descricao = novo.find(_n("description"))
    if descricao is not None:
        descricao.text = texto + " Símbolo auxiliar, fora da norma."
    simbolos.append(novo)
    simbolos.set("count", str(len(lista) + 1))


def codigo_da_escada(largura_mm):
    """Símbolo da escada com esta largura entre os eixos dos bordos, arredondada a 0,05 mm."""
    return f"{ESCADA}{5 * round(largura_mm * 20):03d}"


def e_escada(codigo):
    return codigo.startswith(ESCADA) and len(codigo) == len(ESCADA) + 3


def codigo_da_passagem(graus):
    """Símbolo da faixa de riscas brancas com esta inclinação (y para baixo), arredondada a 5 graus."""
    return f"{PASSAGEM}{round(graus / 5) % 36:02d}"


def _criar_passagem(raiz, codigo):
    """Acrescenta uma área de riscas brancas com a inclinação indicada no código."""
    simbolos = next(raiz.iter(_n("symbols")))
    lista = simbolos.findall(_n("symbol"))
    origem = next((s for s in lista if s.get("code") == "709"), None)
    if origem is None:
        raise ValueError("Símbolos inexistentes no modelo: 709")
    novo = copy.deepcopy(origem)
    graus = 5 * int(codigo[len(PASSAGEM):])
    area = novo.find(_n("area_symbol"))
    area.set("min_area", "0")
    riscas = area.findall(_n("pattern"))
    for r in riscas[1:]:
        area.remove(r)
    area.set("patterns", "1")
    branco = next(c.get("priority") for c in raiz.iter(_n("color")) if c.get("name") == "White for railway")
    for nome, valor in (("angle", f"{math.radians(-graus % 180):.6f}"), ("line_spacing", "710"), ("line_width", "360"), ("color", branco)):
        riscas[0].set(nome, valor)
    for icone in novo.findall(_n("icon")):
        novo.remove(icone)
    novo.set("id", str(max(int(s.get("id")) for s in lista) + 1))
    novo.set("code", codigo)
    novo.set("name", f"Two-level passage, white stripes at {-graus % 180} degrees")
    descricao = novo.find(_n("description"))
    if descricao is not None:
        descricao.text = "Faixa de riscas brancas de uma passagem a dois níveis. Símbolo auxiliar, fora da norma."
    simbolos.append(novo)
    simbolos.set("count", str(len(lista) + 1))


def _criar_escada(raiz, codigo):
    """Acrescenta uma escada com a largura indicada no código, sem fundo próprio."""
    simbolos = next(raiz.iter(_n("symbols")))
    lista = simbolos.findall(_n("symbol"))
    if any(s.get("code") == codigo for s in lista):
        return
    origem = next((s for s in lista if s.get("code") == "532.7"), None)
    if origem is None:
        raise ValueError("Símbolos inexistentes no modelo: 532.7")
    novo = copy.deepcopy(origem)
    largura = int(codigo[len(ESCADA):]) * 10  # milésimos de milímetro
    linha = novo.find(_n("line_symbol"))
    linha.set("color", "-1")
    linha.set("line_width", str(largura - 100))
    linha.set("minimum_mid_symbol_count", "0")
    for borda in linha.iter(_n("border")):
        borda.set("width", "100")
        borda.set("shift", "0")
    degrau = next(linha.find(_n("mid_symbol")).iter(_n("coords")))
    degrau.text = f"0 {largura // 2};0 {-largura // 2};"
    for icone in novo.findall(_n("icon")):
        novo.remove(icone)
    novo.set("id", str(max(int(s.get("id")) for s in lista) + 1))
    novo.set("code", codigo)
    texto = f"{largura / 1000:.2f}"
    novo.set("name", f"Stairway, {texto} mm wide")
    descricao = novo.find(_n("description"))
    if descricao is not None:
        descricao.text = f"Escada com {texto.replace('.', ',')} mm de largura. Símbolo derivado do 532 da norma."
    simbolos.append(novo)
    simbolos.set("count", str(len(lista) + 1))


def ler(ficheiro):
    """Lê os objetos: lista de (código, anéis em milésimos de mm).

    Cada ponto é (x, y, marca), com as marcas de curva de `formas`.
    """
    raiz = ET.parse(ficheiro).getroot()
    codigos = {s.get("id"): s.get("code") for s in raiz.iter(_n("symbol")) if s.get("id")}
    objetos = []
    for o in raiz.iter(_n("object")):
        if o.get("type") not in ("0", "1") or o.get("symbol") not in codigos:
            continue
        aneis = ler_coordenadas(o.find(_n("coords")).text)
        objetos.append((codigos[o.get("symbol")], aneis))
    return objetos


def ler_coordenadas(texto, marcas=1):
    """Divide o texto das coordenadas de um objeto em anéis de (x, y, marca); `marcas`: as que ficam."""
    aneis, atual = [], []
    for item in re.findall(r"[^;]+", texto or ""):
        v = [int(n) for n in item.split()]
        atual.append((v[0], v[1], v[2] & marcas if len(v) > 2 else 0))
        if len(v) > 2 and v[2] & 16:
            aneis.append(atual)
            atual = []
    if atual:
        aneis.append(atual)
    return aneis
