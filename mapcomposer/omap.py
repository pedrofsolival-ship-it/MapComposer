"""Gravação de mapas no formato OMAP (OpenOrienteering Mapper).

Usa como modelo um conjunto de símbolos .omap, do qual conserva cores e símbolos.
"""

import copy
import re
import xml.etree.ElementTree as ET

NS = "http://openorienteering.org/apps/mapper/xml/v2"
PILAR_ALONGADO = "522.2"  # não existe na norma: criado a partir do muro (515)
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
    if any(codigo == PILAR_ALONGADO for codigo, _, _ in objetos):
        _criar_pilar_alongado(raiz)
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


def _criar_pilar_alongado(raiz):
    """Acrescenta ao mapa um símbolo linear igual ao muro, mas identificado como pilar."""
    simbolos = next(raiz.iter(_n("symbols")))
    lista = simbolos.findall(_n("symbol"))
    if any(s.get("code") == PILAR_ALONGADO for s in lista):
        return
    muro = next((s for s in lista if s.get("code") == "515"), None)
    if muro is None:
        raise ValueError("Símbolos inexistentes no modelo: 515")
    novo = copy.deepcopy(muro)
    novo.set("id", str(max(int(s.get("id")) for s in lista) + 1))
    novo.set("code", PILAR_ALONGADO)
    novo.set("name", "Pillar, elongated")
    descricao = novo.find(_n("description"))
    if descricao is not None:
        descricao.text = "Pilar alongado sob uma cobertura. Símbolo auxiliar, fora da norma."
    simbolos.append(novo)
    simbolos.set("count", str(len(lista) + 1))


def ler(ficheiro):
    """Lê os objetos: lista de (código, anéis em milésimos de mm).

    Cada ponto é (x, y, marca), com as marcas de curva de `formas`.."""
    raiz = ET.parse(ficheiro).getroot()
    codigos = {s.get("id"): s.get("code") for s in raiz.iter(_n("symbol")) if s.get("id")}
    objetos = []
    for o in raiz.iter(_n("object")):
        if o.get("type") not in ("0", "1") or o.get("symbol") not in codigos:
            continue
        aneis, atual = [], []
        for item in re.findall(r"[^;]+", o.find(_n("coords")).text or ""):
            v = [int(n) for n in item.split()]
            atual.append((v[0], v[1], v[2] & 1 if len(v) > 2 else 0))
            if len(v) > 2 and v[2] & 16:
                aneis.append(atual)
                atual = []
        if atual:
            aneis.append(atual)
        objetos.append((codigos[o.get("symbol")], aneis))
    return objetos
