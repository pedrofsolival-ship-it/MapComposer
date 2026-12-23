package pt.mapcomposer.visualizador.desenho;

/** Peça do desenho com uma só cor. */
public final class Forma {

    public static final int PREENCHER = 0, TRACAR = 1, TEXTO = 2;
    public static final int TOPO_RETO = 0, TOPO_REDONDO = 1;
    public static final int JUNTA_BISEL = 0, JUNTA_REDONDA = 1, JUNTA_VIVA = 2;

    public final int tipo;
    /** Posição na tabela de cores do ficheiro: 0 fica por cima de todas. */
    public final int cor;
    public final int argb;

    /** Contorno a preencher ou a traçar; em texto, a linha que o texto segue (ou null). */
    public Tracado tracado;
    public float largura;
    public int topo, junta;
    /** Se não for null, só se desenha dentro deste contorno. */
    public Tracado corte;

    // Texto
    public String texto;
    public String tipoLetra;
    public boolean negrito, italico;
    public float x, y, tamanho, entrelinha;
    /** Largura da caixa em que o texto muda de linha, ou 0. */
    public float larguraCaixa;
    /** Radianos, no sentido dos ponteiros do relógio. */
    public double angulo;
    /** 0 esquerda, 1 centro, 2 direita. */
    public int alinhamento;
    /** 0 linha de base em y, 1 centrado em y, 2 topo em y. */
    public int alinhamentoVertical;

    public float x0, y0, x1, y1;

    /** Representação já convertida pela plataforma de desenho. */
    public Object nativo, corteNativo;

    Forma(int tipo, int cor, int argb) {
        this.tipo = tipo;
        this.cor = cor;
        this.argb = argb;
    }

    void calcularLimites() {
        if (tipo == TEXTO && tracado == null) {
            limitesDoTexto();
            return;
        }
        // Folga para quinas vivas, que ultrapassam metade da largura.
        float folga = tipo == TEXTO ? 2 * tamanho : tipo == TRACAR ? 2 * largura : 0;
        limites(tracado.x0 - folga, tracado.y0 - folga, tracado.x1 + folga, tracado.y1 + folga);
        if (corte != null) {
            limites(Math.max(x0, corte.x0), Math.max(y0, corte.y0),
                    Math.min(x1, corte.x1), Math.min(y1, corte.y1));
        }
    }

    /** Estimativa, porque a largura exata depende do tipo de letra do dispositivo. */
    private void limitesDoTexto() {
        float maior = 0;
        int nLinhas = 0;
        for (String linha : texto.split("\n", -1)) {
            float comprimento = 0.65f * tamanho * linha.length();
            if (larguraCaixa > 0) {
                nLinhas += (int) (comprimento / larguraCaixa);
                comprimento = larguraCaixa;
            }
            nLinhas++;
            maior = Math.max(maior, comprimento);
        }
        float altura = (nLinhas - 1) * entrelinha;
        float esquerda = -maior * alinhamento / 2;
        float topo = alinhamentoVertical == 2 ? 0
                : alinhamentoVertical == 1 ? -(altura + tamanho) / 2 : -tamanho;
        Tracado caixa = new Tracado();
        caixa.mover(esquerda, topo);
        caixa.reta(esquerda + maior, topo);
        caixa.reta(esquerda + maior, topo + altura + 1.3f * tamanho);
        caixa.reta(esquerda, topo + altura + 1.3f * tamanho);
        Tracado noMapa = new Tracado();
        noMapa.juntar(caixa, angulo, 1, x, y);
        limites(noMapa.x0, noMapa.y0, noMapa.x1, noMapa.y1);
    }

    private void limites(float x0, float y0, float x1, float y1) {
        this.x0 = x0;
        this.y0 = y0;
        this.x1 = x1;
        this.y1 = y1;
    }

    public boolean visivel(float ex0, float ey0, float ex1, float ey1) {
        return x1 >= ex0 && x0 <= ex1 && y1 >= ey0 && y0 <= ey1;
    }
}
