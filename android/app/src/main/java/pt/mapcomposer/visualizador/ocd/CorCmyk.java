package pt.mapcomposer.visualizador.ocd;

/**
 * Conversão de CMYK para RGB próxima da que o OCAD usa ao exportar imagens.
 *
 * Interpola entre as cores das sobreposições de tintas. As constantes foram ajustadas a 14 cores
 * lidas num mapa exportado pelo OCAD 2018, com desvios até 8 níveis em 255.
 */
final class CorCmyk {

    /** RGB de cada combinação de tintas: bit 0 ciano, bit 1 magenta, bit 2 amarelo. */
    private static final double[][] TINTAS = {
        {255, 255, 255}, {-156, 173, 240}, {228, -4, 141}, {1, 49, 146},
        {255, 240, 37}, {-60, 162, 81}, {229, 48, 29}, {55, 52, 53},
    };
    /** Ganho de cada tinta (ciano, magenta, amarelo) em cada canal (R, G, B). */
    private static final double[][] EXPOENTES = {
        {1.361, .850, .937}, {1.146, 1.046, 1.081}, {.882, 1.112, 1.042},
    };

    private static final double[] PRETO = {0, .05, .20, .35, .50, 1};
    private static final double[] LUZ = {1, .970, .8235, .7059, .584, 0};

    private CorCmyk() {
    }

    /** Componentes de 0 a 1. */
    static int argb(double c, double m, double y, double k, double opacidade) {
        double[] tinta = {limitar(c), limitar(m), limitar(y)};
        double luz = luz(limitar(k));
        int argb = (int) Math.round(255 * limitar(opacidade));
        for (int canal = 0; canal < 3; canal++) {
            double soma = 0;
            for (int i = 0; i < 8; i++) {
                double peso = 1;
                for (int j = 0; j < 3; j++) {
                    double t = Math.pow(tinta[j], EXPOENTES[j][canal]);
                    peso *= (i >> j & 1) == 1 ? t : 1 - t;
                }
                soma += peso * TINTAS[i][canal];
            }
            argb = argb << 8 | (int) Math.round(255 * limitar(soma * luz / 255));
        }
        return argb;
    }

    private static double luz(double k) {
        int i = 1;
        while (k > PRETO[i]) {
            i++;
        }
        double t = (k - PRETO[i - 1]) / (PRETO[i] - PRETO[i - 1]);
        return LUZ[i - 1] + t * (LUZ[i] - LUZ[i - 1]);
    }

    private static double limitar(double v) {
        return Math.max(0, Math.min(1, v));
    }
}
