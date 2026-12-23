package pt.mapcomposer.visualizador.desenho;

import java.util.Arrays;

import pt.mapcomposer.visualizador.ocd.MapaOcd.Coordenadas;

/** Linha poligonal obtida de um caminho do ficheiro, com y para baixo. */
final class Linha {

    private static final int CANTO = 1, TRACO = 2, SEM_ESQUERDA = 4, SEM_DIREITA = 8, VIRTUAL = 16;
    private static final int DO_SEGMENTO = SEM_ESQUERDA | SEM_DIREITA | VIRTUAL;

    float[] x = new float[16], y = new float[16];
    private int[] sinais = new int[16];
    /** Distância de cada ponto ao início. */
    float[] dist;
    int n;
    boolean temVirtuais;

    /** Converte os pontos [de, ate) do caminho. */
    static Linha de(Coordenadas c, int de, int ate, boolean fechar) {
        Linha l = new Linha();
        for (int i = de; i < ate; i++) {
            if (i > de && i + 2 < ate && c.curva(i)) {
                int segmento = l.sinais[l.n - 1] & DO_SEGMENTO;
                float ax = l.x[l.n - 1], ay = l.y[l.n - 1];
                float bx = c.x(i), by = -c.y(i), cx = c.x(i + 1), cy = -c.y(i + 1);
                float dx = c.x(i + 2), dy = -c.y(i + 2);
                double comp = Math.hypot(bx - ax, by - ay) + Math.hypot(cx - bx, cy - by)
                        + Math.hypot(dx - cx, dy - cy);
                int passos = (int) Math.max(4, Math.min(32, Math.sqrt(comp)));
                for (int k = 1; k < passos; k++) {
                    float t = (float) k / passos, u = 1 - t;
                    float p = u * u * u, q = 3 * u * u * t, r = 3 * u * t * t, s = t * t * t;
                    l.juntar(p * ax + q * bx + r * cx + s * dx,
                            p * ay + q * by + r * cy + s * dy, segmento);
                }
                i += 2;
            }
            l.juntar(c.x(i), -c.y(i), (c.canto(i) ? CANTO : 0) | (c.traco(i) ? TRACO : 0)
                    | (c.semEsquerda(i) ? SEM_ESQUERDA : 0) | (c.semDireita(i) ? SEM_DIREITA : 0)
                    | (c.virtual(i) ? VIRTUAL : 0));
        }
        if (fechar && l.n > 0 && !l.fechada()) {
            l.juntar(l.x[0], l.y[0], l.sinais[0] & ~DO_SEGMENTO);
        }
        l.medir();
        return l;
    }

    private void juntar(float px, float py, int s) {
        if (n > 0 && x[n - 1] == px && y[n - 1] == py) {
            sinais[n - 1] |= s;
            return;
        }
        if (n == x.length) {
            x = Arrays.copyOf(x, 2 * n);
            y = Arrays.copyOf(y, 2 * n);
            sinais = Arrays.copyOf(sinais, 2 * n);
        }
        x[n] = px;
        y[n] = py;
        sinais[n++] = s;
        temVirtuais |= (s & VIRTUAL) != 0;
    }

    private void medir() {
        dist = new float[Math.max(1, n)];
        for (int i = 1; i < n; i++) {
            dist[i] = dist[i - 1] + (float) Math.hypot(x[i] - x[i - 1], y[i] - y[i - 1]);
        }
    }

    boolean fechada() {
        return n > 2 && x[0] == x[n - 1] && y[0] == y[n - 1];
    }

    float comprimento() {
        return dist[Math.max(0, n - 1)];
    }

    boolean canto(int i) {
        return (sinais[i] & CANTO) != 0;
    }

    /** O padrão recomeça nos cantos e, só nas linhas tracejadas, também nos pontos de traço. */
    boolean quebraPadrao(int i, boolean tracejada) {
        return (sinais[i] & (tracejada ? CANTO | TRACO : CANTO)) != 0;
    }

    private boolean virtual(int i) {
        return (sinais[i] & VIRTUAL) != 0;
    }

    /** Direção do segmento i, em radianos. */
    double direcao(int i) {
        i = Math.max(0, Math.min(n - 2, i));
        return Math.atan2(y[i + 1] - y[i], x[i + 1] - x[i]);
    }

    /** Direção média das duas arestas que se encontram no ponto i. */
    double direcaoNoPonto(int i) {
        boolean fechada = fechada();
        double antes = direcao(i > 0 ? i - 1 : fechada ? n - 2 : 0);
        double depois = direcao(i < n - 1 ? i : fechada ? 0 : n - 2);
        return Math.atan2(Math.sin(antes) + Math.sin(depois), Math.cos(antes) + Math.cos(depois));
    }

    /** Segmento que contém a distância d. */
    int segmento(float d) {
        int i = Arrays.binarySearch(dist, 0, n, d);
        i = i >= 0 ? i : -i - 2;
        return Math.max(0, Math.min(n - 2, i));
    }

    float xEm(int seg, float d) {
        return x[seg] + (x[seg + 1] - x[seg]) * fracao(seg, d);
    }

    float yEm(int seg, float d) {
        return y[seg] + (y[seg + 1] - y[seg]) * fracao(seg, d);
    }

    private float fracao(int seg, float d) {
        float t = (d - dist[seg]) / (dist[seg + 1] - dist[seg]);
        return Math.max(0, Math.min(1, t));
    }

    /** Junta a t o troço entre duas distâncias, saltando os segmentos virtuais. */
    void troco(Tracado t, float de, float ate) {
        if (n < 2 || ate <= de) {
            return;
        }
        if (fechada() && !temVirtuais && de <= 0 && ate >= comprimento()) {
            t.mover(x[0], y[0]);
            for (int i = 1; i < n - 1; i++) {
                t.reta(x[i], y[i]);
            }
            t.fechar();
            return;
        }
        boolean aberto = false;
        for (int i = segmento(de); i < n - 1 && dist[i] < ate; i++) {
            if (virtual(i)) {
                aberto = false;
                continue;
            }
            if (!aberto) {
                float d = Math.max(de, dist[i]);
                t.mover(xEm(i, d), yEm(i, d));
                aberto = true;
            }
            float d = Math.min(ate, dist[i + 1]);
            t.reta(xEm(i, d), yEm(i, d));
        }
    }

    /** Paralela à distância dada, com quinas vivas: positiva para a direita do sentido da linha. */
    Linha paralela(float afastamento) {
        int esconder = afastamento > 0 ? SEM_DIREITA : SEM_ESQUERDA;
        Linha p = new Linha();
        p.x = new float[Math.max(1, n)];
        p.y = new float[Math.max(1, n)];
        p.sinais = new int[Math.max(1, n)];
        boolean fechada = fechada();
        for (int i = 0; i < n; i++) {
            double antes = direcao(i > 0 ? i - 1 : fechada ? n - 2 : 0);
            double depois = direcao(i < n - 1 ? i : fechada ? 0 : n - 2);
            double meio = (depois - antes) / 2;
            double cos = Math.cos(meio);
            double normal = antes + meio + Math.PI / 2;
            // A quina viva cresce sem limite nos ângulos muito fechados.
            double r = afastamento / (Math.abs(cos) < 0.35 ? Math.copySign(0.35, cos) : cos);
            int s = sinais[i] & ~DO_SEGMENTO;
            if ((sinais[i] & (esconder | VIRTUAL)) != 0) {
                s |= VIRTUAL;
            }
            p.juntar(x[i] + (float) (r * Math.cos(normal)), y[i] + (float) (r * Math.sin(normal)), s);
        }
        p.medir();
        return p;
    }
}
