# MapComposer

Converte a imagem de um mapa de orientação num mapa vetorial editável, com os objetos ligados aos símbolos corretos. O resultado é um rascunho para revisão por um cartógrafo.

## Estado

Piloto (fase 1), para imagens digitais limpas com símbolos de sprint. Reconhece estes símbolos:

| Código | Símbolo |
| --- | --- |
| 401 | Terreno aberto |
| 515 | Muro intransponível |
| 521 | Edifício |
| 522 | Cobertura |
| 522.1 | Pilar (quadrado preto dentro de uma cobertura cinzenta) |
| 522.2 | Pilar alongado (símbolo auxiliar, fora da norma, com o aspeto do muro) |

## Utilização

```
pip install -r requirements.txt
python -m mapcomposer.converter mapa.png mapa.omap --simbolos "ISSprOM 2019_4000.omap" --ppp 500
```

- `--simbolos`: conjunto de símbolos incluído na instalação do OpenOrienteering Mapper (pasta `symbol sets/4000`).
- `--ppp`: resolução da imagem, em pontos por polegada. Dela dependem as dimensões do mapa.
- `--recorte X Y LARGURA ALTURA`: converte apenas uma parte da imagem.

Para obter um ficheiro OCAD, abrir o `.omap` no OpenOrienteering Mapper e gravar como "OCAD version 12".

## Medir a qualidade

Com o ficheiro OCAD original (versão 12 ou 2018) do mesmo mapa:

```
python -m mapcomposer.avaliar mapa.omap original.ocd --ppp 500 --desvio X Y --recorte X Y LARGURA ALTURA
```

## Limitações conhecidas

- As cores estão definidas para uma exportação do OCAD; outras paletas ainda não são reconhecidas.
- Traços pretos grossos de outros símbolos podem ser tomados por muros.
- O que está tapado por outros símbolos só é reconstituído sob linhas finas e árvores.
- Reentrâncias e quinas com menos de cerca de 0,2 mm na imagem podem perder-se.

## Testes

```
python -m pytest
```

Os mapas têm autor: não juntar imagens nem ficheiros de mapas a este repositório.
