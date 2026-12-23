package pt.mapcomposer.visualizador.desenho;

import java.util.Arrays;

/** Contorno feito de retas e curvas de Bézier, em 1/100 mm e com y para baixo. */
public final class Tracado {

    public static final byte MOVER = 0, RETA = 1, CURVA = 2, FECHAR = 3;
    /** Afastamento dos pontos de controlo que aproxima um quarto de círculo. */
    private static final float KAPPA = 0.5523f;

    public byte[] ops = new byte[8];
    public float[] pts = new float[16];
    public int nOps, nPts;
    /** Preencher pela regra par-ímpar (necessária quando há buracos). */
    public boolean parImpar;

    public float x0 = Float.MAX_VALUE, y0 = Float.MAX_VALUE;
    public float x1 = -Float.MAX_VALUE, y1 = -Float.MAX_VALUE;

    public void mover(float x, float y) {
        op(MOVER);
        ponto(x, y);
    }

    public void reta(float x, float y) {
        op(RETA);
        ponto(x, y);
    }

    public void curva(float ax, float ay, float bx, float by, float x, float y) {
        op(CURVA);
        ponto(ax, ay);
        ponto(bx, by);
        ponto(x, y);
    }

    public void fechar() {
        op(FECHAR);
    }

    public void circulo(float cx, float cy, float r) {
        float k = KAPPA * r;
        mover(cx + r, cy);
        curva(cx + r, cy + k, cx + k, cy + r, cx, cy + r);
        curva(cx - k, cy + r, cx - r, cy + k, cx - r, cy);
        curva(cx - r, cy - k, cx - k, cy - r, cx, cy - r);
        curva(cx + k, cy - r, cx + r, cy - k, cx + r, cy);
        fechar();
    }

    /** Junta outro traçado rodado (radianos, no ecrã), ampliado e deslocado. */
    public void juntar(Tracado t, double angulo, float escala, float dx, float dy) {
        float c = (float) Math.cos(angulo) * escala, s = (float) Math.sin(angulo) * escala;
        int p = 0;
        for (int i = 0; i < t.nOps; i++) {
            op(t.ops[i]);
            for (int j = pontosDe(t.ops[i]); j > 0; j--, p += 2) {
                float x = t.pts[p], y = t.pts[p + 1];
                ponto(c * x - s * y + dx, s * x + c * y + dy);
            }
        }
        parImpar |= t.parImpar;
    }

    public boolean vazio() {
        return nPts == 0;
    }

    public static int pontosDe(byte op) {
        return op == CURVA ? 3 : op == FECHAR ? 0 : 1;
    }

    private void op(byte op) {
        if (nOps == ops.length) {
            ops = Arrays.copyOf(ops, 2 * nOps);
        }
        ops[nOps++] = op;
    }

    private void ponto(float x, float y) {
        if (nPts + 2 > pts.length) {
            pts = Arrays.copyOf(pts, 2 * pts.length);
        }
        pts[nPts++] = x;
        pts[nPts++] = y;
        x0 = Math.min(x0, x);
        y0 = Math.min(y0, y);
        x1 = Math.max(x1, x);
        y1 = Math.max(y1, y);
    }
}
