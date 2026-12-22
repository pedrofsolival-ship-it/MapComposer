"""Gravação de mapas no formato OMAP (OpenOrienteering Mapper).

Usa como modelo um conjunto de símbolos .omap, do qual conserva cores e símbolos.
"""

import re
import xml.etree.ElementTree as ET

NS = "http://openorienteering.org/apps/mapper/xml/v2"
FECHO = 2 | 16  # ponto de fecho e fim de anel


def _n(nome):
    return f"{{{NS}}}{nome}"


def escrever(modelo, destino, objetos, ppp, escala):
    """Grava os objetos: lista de (código do símbolo, "area" ou "linha", anéis em píxeis)."""
    ET.register_namespace("", NS)
    arvore = ET.parse(modelo)
    raiz = arvore.getroot()
    geo = raiz.find(_n("georeferencing"))
    if geo is None or geo.get("scale") != str(escala):
        raise ValueError(f"O conjunto de símbolos não está na escala 1:{escala}.")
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
        coords = []
        for anel in aneis:
            pontos = [tuple(int(round(v * 25400 / ppp)) for v in p) for p in anel]
            if tipo == "area" and pontos[0] != pontos[-1]:
                pontos.append(pontos[0])
            coords += [f"{x} {y}" for x, y in pontos[:-1]]
            fim = f"{pontos[-1][0]} {pontos[-1][1]}"
            coords.append(f"{fim} {FECHO}" if tipo == "area" else fim)
        objeto = ET.SubElement(parte, _n("object"), type="1", symbol=ids[codigo])
        ET.SubElement(objeto, _n("coords"), count=str(len(coords))).text = ";".join(coords) + ";"
        padrao = ET.SubElement(objeto, _n("pattern"), rotation="0")
        ET.SubElement(padrao, _n("coord"), x="0", y="0")
    arvore.write(destino, encoding="UTF-8", xml_declaration=True)


def ler(ficheiro):
    """Lê os objetos lineares e de área: lista de (código, anéis em milésimos de mm)."""
    raiz = ET.parse(ficheiro).getroot()
    codigos = {s.get("id"): s.get("code") for s in raiz.iter(_n("symbol")) if s.get("id")}
    objetos = []
    for o in raiz.iter(_n("object")):
        if o.get("type") != "1" or o.get("symbol") not in codigos:
            continue
        aneis, atual = [], []
        for item in re.findall(r"[^;]+", o.find(_n("coords")).text or ""):
            v = [int(n) for n in item.split()]
            atual.append((v[0], v[1]))
            if len(v) > 2 and v[2] & 16:
                aneis.append(atual)
                atual = []
        if atual:
            aneis.append(atual)
        objetos.append((codigos[o.get("symbol")], aneis))
    return objetos
