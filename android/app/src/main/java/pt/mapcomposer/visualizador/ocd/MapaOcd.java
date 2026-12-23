package pt.mapcomposer.visualizador.ocd;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

/** Conteúdo de um ficheiro .ocd. Coordenadas em 1/100 mm no papel, com y para cima. */
public final class MapaOcd {

    public int versao;
    /** Denominador da escala, ou 0 se o ficheiro não a indicar. */
    public double escala;
    /** Cores pela ordem do ficheiro: a primeira é desenhada por cima de todas. */
    public final List<Cor> cores = new ArrayList<>();
    public final Map<Integer, Simbolo> simbolos = new HashMap<>();
    public final List<Objeto> objetos = new ArrayList<>();
    /** Símbolos e objetos que não foi possível ler. */
    public int ilegiveis;
    /** Mapas de fundo referidos pelo ficheiro (não vêm dentro dele). */
    public int mapasDeFundo;

    public static final class Cor {
        public int numero;
        public String nome;
        public int argb;
    }

    public static final int PONTO = 1;
    public static final int LINHA = 2;
    public static final int AREA = 3;
    public static final int TEXTO = 4;
    public static final int TEXTO_CAIXA = 5;
    public static final int TEXTO_LINHA = 6;
    public static final int RETANGULO = 7;

    /** Definição de símbolo. Só estão preenchidos os campos do respetivo tipo. */
    public static final class Simbolo {
        public int numero;
        public int tipo;
        public boolean oculto;

        /** Elementos do ponto, ou do padrão de pontos da área. */
        public Elemento[] elementos = {};

        // Linha
        public int cor, largura, estilo, distInicio, distFim;
        public int compPrincipal, compExtremo, intervalo, intervaloSec, intervaloExtremo;
        public int minSimbolos, numPrimarios, distPrimarios;
        public int duplaModo, duplaOpcoes, duplaCor, duplaCorEsq, duplaCorDir;
        public int duplaLargura, duplaLargEsq, duplaLargDir, duplaComp, duplaIntervalo;
        public int reducaoModo, reducaoTamanho;
        public int molduraCor, molduraLargura, molduraEstilo;
        public Elemento[] primarios = {}, secundarios = {}, cantos = {}, inicio = {}, fim = {};

        // Área
        public boolean preenchida, comContorno;
        public int simboloContorno;
        public int tramaModo, tramaCor, tramaLargura, tramaDist, tramaAngulo1, tramaAngulo2;
        public int padraoModo, padraoCorte, padraoLargura, padraoAltura, padraoAngulo;

        // Texto
        public String tipoLetra = "";
        /** Tamanho em décimos de ponto tipográfico. */
        public int tamanho;
        public boolean negrito, italico;
        public int alinhamento, entrelinha;
        public int contornoModo, contornoCor, contornoLargura, contornoDx, contornoDy;

        // Retângulo
        public int raio, grelhaOpcoes, celulaLargura, celulaAltura, celulasSemNumero;
        public String textoSemNumero = "";
    }

    /** Parte gráfica de um símbolo. */
    public static final class Elemento {
        public static final int LINHA = 1;
        public static final int AREA = 2;
        public static final int CIRCUNFERENCIA = 3;
        public static final int CIRCULO = 4;

        public int tipo, estilo, cor, largura, diametro;
        public Coordenadas coords;
    }

    public static final class Objeto {
        public int simbolo;
        public int tipo;
        /** Décimos de grau, no sentido contrário ao dos ponteiros do relógio. */
        public int angulo;
        public Coordenadas coords;
        public String texto = "";
    }

    /** Sequência de pontos com os sinalizadores que o formato guarda nos 8 bits inferiores. */
    public static final class Coordenadas {
        private static final int X_CONTROLO_1 = 1, X_SEM_ESQUERDA = 4, X_VIRTUAL = 8;
        private static final int Y_CANTO = 1, Y_BURACO = 2, Y_SEM_DIREITA = 4, Y_TRACO = 8;

        private final int[] brutas;

        Coordenadas(int[] brutas) {
            this.brutas = brutas;
        }

        public int n() {
            return brutas.length / 2;
        }

        public float x(int i) {
            return brutas[2 * i] >> 8;
        }

        public float y(int i) {
            return brutas[2 * i + 1] >> 8;
        }

        /** O ponto i é o primeiro de dois pontos de controlo de uma curva de Bézier. */
        public boolean curva(int i) {
            return (brutas[2 * i] & X_CONTROLO_1) != 0 && i > 0 && i + 2 < n();
        }

        public boolean semEsquerda(int i) {
            return (brutas[2 * i] & X_SEM_ESQUERDA) != 0;
        }

        public boolean semDireita(int i) {
            return (brutas[2 * i + 1] & Y_SEM_DIREITA) != 0;
        }

        /** O segmento que começa em i não é desenhado. */
        public boolean virtual(int i) {
            return (brutas[2 * i] & X_VIRTUAL) != 0;
        }

        public boolean canto(int i) {
            return (brutas[2 * i + 1] & Y_CANTO) != 0;
        }

        public boolean traco(int i) {
            return (brutas[2 * i + 1] & Y_TRACO) != 0;
        }

        /** O ponto i inicia um buraco da área. */
        public boolean buraco(int i) {
            return i > 0 && (brutas[2 * i + 1] & Y_BURACO) != 0;
        }
    }
}
