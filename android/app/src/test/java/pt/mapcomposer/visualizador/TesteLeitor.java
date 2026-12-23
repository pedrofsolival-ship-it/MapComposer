package pt.mapcomposer.visualizador;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;

import pt.mapcomposer.visualizador.desenho.Construtor;
import pt.mapcomposer.visualizador.desenho.Desenho;
import pt.mapcomposer.visualizador.desenho.Forma;
import pt.mapcomposer.visualizador.ocd.ErroOcd;
import pt.mapcomposer.visualizador.ocd.LeitorOcd;

/** Testes com um ficheiro mínimo criado aqui, para não publicar mapas reais. Executar o main. */
public final class TesteLeitor {

    private static final int INDICE_SIMBOLOS = 100, INDICE_OBJETOS = 2000, INDICE_TEXTOS = 13000;
    private static final int LINHA = 18000, AREA = 20000, OBJETO_LINHA = 22000, OBJETO_AREA = 22200;

    public static void main(String[] args) throws Exception {
        for (int versao : new int[] {9, 10, 11, 12, 2018}) {
            mapaMinimo(versao);
        }
        erro(new byte[100], ErroOcd.Motivo.NAO_E_OCD);
        erro(new byte[3], ErroOcd.Motivo.NAO_E_OCD);
        erro(ficheiro(8), ErroOcd.Motivo.VERSAO_NAO_SUPORTADA);
        erro(Arrays.copyOf(ficheiro(12), 12000), ErroOcd.Motivo.DANIFICADO);
        System.out.println("Testes aprovados");
    }

    /** Uma linha tracejada de 10 mm por cima de uma área com um buraco. */
    private static void mapaMinimo(int versao) throws ErroOcd {
        Desenho d = Construtor.construir(LeitorOcd.ler(ficheiro(versao)));
        String v = "versão " + versao + ": ";
        igual(v + "escala", 4000, (int) d.escala);
        igual(v + "omitidos", 0, d.omitidos);
        igual(v + "formas", 2, d.formas.size());

        Forma area = d.formas.get(0), linha = d.formas.get(1);
        igual(v + "a área fica por baixo", Forma.PREENCHER, area.tipo);
        igual(v + "cor da área", 0xFFFFFFFF, area.argb);
        // Dois contornos: 2 × (mover + 2 retas + fechar).
        igual(v + "operações da área", 8, area.tracado.nOps);
        igual(v + "y cresce para baixo", -1000, (int) area.y0);

        igual(v + "cor da linha", 0xFF000000, linha.argb);
        igual(v + "largura", 20, (int) linha.largura);
        // 100 + 100 nas pontas e 2 × 200 no meio, com 3 intervalos de 100, ajustados a 1000.
        igual(v + "traços", 4, linha.tracado.nOps / 2);
        igual(v + "fim da linha", 1000, Math.round(linha.tracado.x1));
    }

    private static byte[] ficheiro(int versao) {
        ByteBuffer b = ByteBuffer.allocate(24000).order(ByteOrder.LITTLE_ENDIAN);
        b.putShort(0, (short) 0x0CAD).putShort(4, (short) versao);
        b.putInt(8, INDICE_SIMBOLOS).putInt(12, INDICE_OBJETOS).putInt(32, INDICE_TEXTOS);

        texto(b, 0, 9, "Preto\tn1\tc0\tm0\ty0\tk100");
        texto(b, 1, 9, "Branco\tn2\tc0\tm0\ty0\tk0");
        texto(b, 2, 1039, "\tm4000\tg50");

        b.putInt(INDICE_SIMBOLOS + 4, LINHA).putInt(INDICE_SIMBOLOS + 8, AREA);
        int corpo = versao >= 11 ? 796 : 572;
        b.putInt(LINHA + 4, 101000).put(LINHA + 8, (byte) 2);
        curtos(b, LINHA + corpo, 1, 20, 0, 0, 0, 200, 100, 100);
        b.putInt(AREA + 4, 401000).put(AREA + 8, (byte) 3);
        b.putShort(AREA + corpo + 4, (short) 2).put(AREA + corpo + 18, (byte) 1);

        objeto(b, versao, 0, OBJETO_LINHA, 101000, 2, new int[] {0, 0, 1000 << 8, 0});
        int buraco = 2;
        objeto(b, versao, 1, OBJETO_AREA, 401000, 3, new int[] {
            0, 0, 1000 << 8, 0, 0, 1000 << 8,
            100 << 8, 100 << 8 | buraco, 200 << 8, 100 << 8, 100 << 8, 200 << 8});
        return b.array();
    }

    private static void texto(ByteBuffer b, int i, int tipo, String valor) {
        byte[] v = valor.getBytes(StandardCharsets.UTF_8);
        int pos = 17200 + 100 * i, entrada = INDICE_TEXTOS + 4 + 16 * i;
        b.putInt(entrada, pos).putInt(entrada + 4, 100).putInt(entrada + 8, tipo);
        System.arraycopy(v, 0, b.array(), pos, v.length);
    }

    private static void objeto(ByteBuffer b, int versao, int i, int pos, int simbolo, int tipo,
            int[] coords) {
        int entrada = INDICE_OBJETOS + 4 + 40 * i;
        b.putInt(entrada + 16, pos).put(entrada + 30, (byte) 1);
        b.putInt(pos, simbolo).put(pos + 4, (byte) tipo);
        b.putInt(pos + (versao >= 12 ? 44 : 8), coords.length / 2);
        for (int k = 0; k < coords.length; k++) {
            b.putInt(pos + (versao >= 12 ? 56 : 40) + 4 * k, coords[k]);
        }
    }

    private static void curtos(ByteBuffer b, int pos, int... valores) {
        for (int i = 0; i < valores.length; i++) {
            b.putShort(pos + 2 * i, (short) valores[i]);
        }
    }

    private static void erro(byte[] dados, ErroOcd.Motivo esperado) {
        try {
            LeitorOcd.ler(dados);
        } catch (ErroOcd e) {
            igual("motivo do erro", esperado, e.motivo);
            return;
        }
        throw new AssertionError("devia ter falhado: " + esperado);
    }

    private static void igual(String nome, Object esperado, Object obtido) {
        if (!esperado.equals(obtido)) {
            throw new AssertionError(nome + ": esperado " + esperado + ", obtido " + obtido);
        }
    }
}
