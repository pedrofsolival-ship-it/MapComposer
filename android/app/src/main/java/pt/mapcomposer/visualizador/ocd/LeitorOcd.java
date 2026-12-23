package pt.mapcomposer.visualizador.ocd;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.Charset;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Set;

import pt.mapcomposer.visualizador.ocd.MapaOcd.Coordenadas;
import pt.mapcomposer.visualizador.ocd.MapaOcd.Cor;
import pt.mapcomposer.visualizador.ocd.MapaOcd.Elemento;
import pt.mapcomposer.visualizador.ocd.MapaOcd.Objeto;
import pt.mapcomposer.visualizador.ocd.MapaOcd.Simbolo;

/**
 * Lê ficheiros .ocd das versões 9 a 12 e 2018 ou posteriores.
 *
 * Um símbolo ou objeto danificado é ignorado e contado em {@link MapaOcd#ilegiveis}; só um
 * cabeçalho ou um índice inválido impede a abertura.
 */
public final class LeitorOcd {

    private static final int MARCA = 0x0CAD;
    private static final int TAMANHO_CABECALHO = 48;
    private static final int ENTRADAS_POR_BLOCO = 256;

    private static final int TEXTO_COR = 9;
    private static final int TEXTO_FUNDO = 8;
    private static final int TEXTO_ESCALA = 1039;

    private static final int OBJETO_NORMAL = 1;
    private static final int SIMBOLO_OCULTO = 2;

    private static final Charset UTF_8 = Charset.forName("UTF-8");
    private static final Charset WINDOWS_1252 = Charset.forName("windows-1252");

    private final ByteBuffer b;
    private final MapaOcd mapa = new MapaOcd();

    private LeitorOcd(byte[] dados) {
        b = ByteBuffer.wrap(dados).order(ByteOrder.LITTLE_ENDIAN);
    }

    public static MapaOcd ler(byte[] dados) throws ErroOcd {
        return new LeitorOcd(dados).ler();
    }

    private MapaOcd ler() throws ErroOcd {
        if (b.capacity() < TAMANHO_CABECALHO || (b.getShort(0) & 0xFFFF) != MARCA) {
            throw new ErroOcd(ErroOcd.Motivo.NAO_E_OCD, 0);
        }
        mapa.versao = b.getShort(4);
        if (mapa.versao < 9 || mapa.versao > 12 && mapa.versao < 2018) {
            throw new ErroOcd(ErroOcd.Motivo.VERSAO_NAO_SUPORTADA, mapa.versao);
        }
        try {
            lerTextos(b.getInt(32));
            lerSimbolos(b.getInt(8));
            lerObjetos(b.getInt(12));
        } catch (IndexOutOfBoundsException e) {
            throw new ErroOcd(ErroOcd.Motivo.DANIFICADO, mapa.versao);
        }
        return mapa;
    }

    /** Posições dos blocos de um índice encadeado. */
    private List<Integer> blocos(int primeiro) {
        List<Integer> blocos = new ArrayList<>();
        Set<Integer> vistos = new HashSet<>();
        for (int pos = primeiro; pos > 0 && vistos.add(pos); pos = b.getInt(pos)) {
            blocos.add(pos);
        }
        return blocos;
    }

    // Textos de parâmetros: cores, escala, mapas de fundo

    private void lerTextos(int primeiro) {
        for (int bloco : blocos(primeiro)) {
            for (int i = 0; i < ENTRADAS_POR_BLOCO; i++) {
                int entrada = bloco + 4 + 16 * i;
                int tipo = b.getInt(entrada + 8);
                if (tipo != TEXTO_COR && tipo != TEXTO_ESCALA && tipo != TEXTO_FUNDO) {
                    continue;
                }
                if (tipo == TEXTO_FUNDO) {
                    mapa.mapasDeFundo++;
                    continue;
                }
                try {
                    String[] campos = textoAteZero(b.getInt(entrada), b.getInt(entrada + 4),
                            mapa.versao >= 11 ? UTF_8 : WINDOWS_1252).split("\t");
                    if (tipo == TEXTO_COR) {
                        lerCor(campos);
                    } else {
                        mapa.escala = campo(campos, 'm', 0);
                    }
                } catch (IndexOutOfBoundsException e) {
                    mapa.ilegiveis++;
                }
            }
        }
    }

    private void lerCor(String[] campos) {
        Cor cor = new Cor();
        cor.nome = campos[0];
        cor.numero = (int) campo(campos, 'n', -1);
        cor.argb = CorCmyk.argb(campo(campos, 'c', 0) / 100, campo(campos, 'm', 0) / 100,
                campo(campos, 'y', 0) / 100, campo(campos, 'k', 0) / 100,
                campo(campos, 't', 100) / 100);
        mapa.cores.add(cor);
    }

    private static double campo(String[] campos, char codigo, double omissao) {
        for (int i = 1; i < campos.length; i++) {
            if (!campos[i].isEmpty() && campos[i].charAt(0) == codigo) {
                try {
                    return Double.parseDouble(campos[i].substring(1).trim());
                } catch (NumberFormatException e) {
                    return omissao;
                }
            }
        }
        return omissao;
    }

    // Símbolos

    private void lerSimbolos(int primeiro) {
        for (int bloco : blocos(primeiro)) {
            for (int i = 0; i < ENTRADAS_POR_BLOCO; i++) {
                int pos = b.getInt(bloco + 4 + 4 * i);
                if (pos <= 0) {
                    continue;
                }
                try {
                    Simbolo s = lerSimbolo(pos);
                    mapa.simbolos.put(s.numero, s);
                } catch (IndexOutOfBoundsException e) {
                    mapa.ilegiveis++;
                }
            }
        }
    }

    private Simbolo lerSimbolo(int pos) {
        Simbolo s = new Simbolo();
        s.numero = b.getInt(pos + 4);
        s.tipo = b.get(pos + 8);
        s.oculto = (b.get(pos + 11) & SIMBOLO_OCULTO) != 0;
        int corpo = pos + (mapa.versao >= 11 ? 796 : 572);
        switch (s.tipo) {
            case MapaOcd.PONTO:
                s.elementos = lerElementos(corpo + 4, u16(corpo));
                break;
            case MapaOcd.LINHA:
                lerLinha(s, corpo);
                break;
            case MapaOcd.AREA:
                lerArea(s, corpo);
                break;
            case MapaOcd.TEXTO:
                lerLetra(s, corpo);
                s.entrelinha = u16(corpo + 32 + 14);
                lerContornoTexto(s, corpo + 32 + 14 + 148);
                break;
            case MapaOcd.TEXTO_LINHA:
                lerLetra(s, corpo);
                lerContornoTexto(s, corpo + 32 + 14);
                break;
            case MapaOcd.RETANGULO:
                s.cor = u16(corpo);
                s.largura = i16(corpo + 2);
                s.raio = i16(corpo + 4);
                s.grelhaOpcoes = u16(corpo + 6);
                s.celulaLargura = i16(corpo + 8);
                s.celulaAltura = i16(corpo + 10);
                s.celulasSemNumero = i16(corpo + 16);
                s.textoSemNumero = textoPascal(corpo + 18, 3);
                break;
            default:
                mapa.ilegiveis++;
        }
        return s;
    }

    private void lerLinha(Simbolo s, int p) {
        s.cor = u16(p);
        s.largura = i16(p + 2);
        s.estilo = i16(p + 4);
        s.distInicio = i16(p + 6);
        s.distFim = i16(p + 8);
        s.compPrincipal = i16(p + 10);
        s.compExtremo = i16(p + 12);
        s.intervalo = i16(p + 14);
        s.intervaloSec = i16(p + 16);
        s.intervaloExtremo = i16(p + 18);
        s.minSimbolos = i16(p + 20);
        s.numPrimarios = i16(p + 22);
        s.distPrimarios = i16(p + 24);
        s.duplaModo = u16(p + 26);
        s.duplaOpcoes = u16(p + 28);
        s.duplaCor = u16(p + 30);
        s.duplaCorEsq = u16(p + 32);
        s.duplaCorDir = u16(p + 34);
        s.duplaLargura = i16(p + 36);
        s.duplaLargEsq = i16(p + 38);
        s.duplaLargDir = i16(p + 40);
        s.duplaComp = i16(p + 42);
        s.duplaIntervalo = i16(p + 44);
        s.reducaoModo = u16(p + 52);
        s.reducaoTamanho = i16(p + 54);
        s.molduraCor = u16(p + 58);
        s.molduraLargura = i16(p + 60);
        s.molduraEstilo = i16(p + 62);
        int elementos = p + 76;
        Elemento[][] grupos = new Elemento[5][];
        for (int i = 0; i < 5; i++) {
            int tamanho = u16(p + 64 + 2 * i);
            grupos[i] = lerElementos(elementos, tamanho);
            elementos += 8 * tamanho;
        }
        s.primarios = grupos[0];
        s.secundarios = grupos[1];
        s.cantos = grupos[2];
        s.inicio = grupos[3];
        s.fim = grupos[4];
    }

    private void lerArea(Simbolo s, int p) {
        s.simboloContorno = b.getInt(p);
        s.cor = u16(p + 4);
        s.tramaModo = u16(p + 6);
        s.tramaCor = u16(p + 8);
        s.tramaLargura = i16(p + 10);
        s.tramaDist = i16(p + 12);
        s.tramaAngulo1 = i16(p + 14);
        s.tramaAngulo2 = i16(p + 16);
        s.preenchida = b.get(p + 18) != 0;
        s.comContorno = b.get(p + 19) != 0;
        s.padraoModo = b.get(p + 20);
        s.padraoCorte = mapa.versao >= 12 ? b.get(p + 21) : 0;
        s.padraoLargura = i16(p + 22);
        s.padraoAltura = i16(p + 24);
        s.padraoAngulo = i16(p + 26);
        int fim = p + (mapa.versao >= 12 ? 34 : 30);
        s.elementos = lerElementos(fim + 2, u16(fim));
    }

    private void lerLetra(Simbolo s, int p) {
        s.tipoLetra = textoPascal(p, 31);
        s.cor = u16(p + 32);
        s.tamanho = u16(p + 34);
        s.negrito = u16(p + 36) >= 550;
        s.italico = b.get(p + 38) != 0;
        s.alinhamento = u16(p + 44);
    }

    private void lerContornoTexto(Simbolo s, int p) {
        s.contornoModo = b.get(p);
        s.contornoCor = u16(p + 34);
        s.contornoLargura = i16(p + 36);
        s.contornoDx = i16(p + 42);
        s.contornoDy = i16(p + 44);
    }

    /** O tamanho vem em unidades de 8 octetos: 2 para o cabeçalho e 1 por ponto. */
    private Elemento[] lerElementos(int pos, int tamanho) {
        List<Elemento> elementos = new ArrayList<>();
        int fim = pos + 8 * tamanho;
        while (pos + 16 <= fim) {
            Elemento e = new Elemento();
            e.tipo = i16(pos);
            e.estilo = u16(pos + 2);
            e.cor = u16(pos + 4);
            e.largura = i16(pos + 6);
            e.diametro = i16(pos + 8);
            int n = u16(pos + 10);
            pos += 16;
            if (pos + 8L * n > fim) {
                mapa.ilegiveis++;
                break;
            }
            e.coords = lerCoordenadas(pos, n);
            pos += 8 * n;
            elementos.add(e);
        }
        return elementos.toArray(new Elemento[0]);
    }

    // Objetos

    private void lerObjetos(int primeiro) {
        for (int bloco : blocos(primeiro)) {
            for (int i = 0; i < ENTRADAS_POR_BLOCO; i++) {
                int entrada = bloco + 4 + 40 * i;
                int pos = b.getInt(entrada + 16);
                if (pos <= 0 || b.get(entrada + 30) != OBJETO_NORMAL) {
                    continue;
                }
                boolean cifrado = mapa.versao >= 11 && b.get(entrada + 29) != 0;
                if (cifrado) {
                    mapa.ilegiveis++;
                    continue;
                }
                try {
                    mapa.objetos.add(lerObjeto(pos));
                } catch (IndexOutOfBoundsException e) {
                    mapa.ilegiveis++;
                }
            }
        }
    }

    private Objeto lerObjeto(int pos) {
        boolean v12 = mapa.versao >= 12;
        Objeto o = new Objeto();
        o.simbolo = b.getInt(pos);
        o.tipo = b.get(pos + 4);
        o.angulo = i16(pos + 6);
        int n = b.getInt(pos + (v12 ? 44 : 8));
        int blocosTexto = u16(pos + (v12 ? 48 : 12));
        int inicio = pos + (v12 ? 56 : 40);
        o.coords = lerCoordenadas(inicio, n);
        if (blocosTexto > 0) {
            o.texto = textoUtf16(inicio + 8 * n, 4 * blocosTexto);
        }
        return o;
    }

    private Coordenadas lerCoordenadas(int pos, int n) {
        if (n < 0 || pos < 0 || pos + 8L * n > b.capacity()) {
            throw new IndexOutOfBoundsException();
        }
        int[] c = new int[2 * n];
        for (int i = 0; i < c.length; i++) {
            c[i] = b.getInt(pos + 4 * i);
        }
        return new Coordenadas(c);
    }

    // Tipos básicos

    private int i16(int pos) {
        return b.getShort(pos);
    }

    private int u16(int pos) {
        return b.getShort(pos) & 0xFFFF;
    }

    private String textoPascal(int pos, int maximo) {
        int n = Math.min(b.get(pos) & 0xFF, maximo);
        return texto(pos + 1, n, mapa.versao >= 11 ? UTF_8 : WINDOWS_1252);
    }

    private String textoAteZero(int pos, int maximo, Charset codificacao) {
        int n = 0;
        while (n < maximo && b.get(pos + n) != 0) {
            n++;
        }
        return texto(pos, n, codificacao);
    }

    private String texto(int pos, int n, Charset codificacao) {
        if (pos < 0 || pos + (long) n > b.capacity()) {
            throw new IndexOutOfBoundsException();
        }
        return new String(b.array(), pos, n, codificacao);
    }

    private String textoUtf16(int pos, int maximo) {
        StringBuilder texto = new StringBuilder();
        for (int i = 0; i < maximo && pos + 2 * i + 2 <= b.capacity(); i++) {
            char c = b.getChar(pos + 2 * i);
            if (c == 0) {
                break;
            }
            texto.append(c);
        }
        String t = texto.toString().replace("\r\n", "\n").replace('\r', '\n');
        return t.startsWith("\n") ? t.substring(1) : t;
    }
}
