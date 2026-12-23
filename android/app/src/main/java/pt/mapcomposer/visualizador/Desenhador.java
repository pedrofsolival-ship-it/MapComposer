package pt.mapcomposer.visualizador;

import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.Typeface;

import java.util.ArrayList;
import java.util.List;

import pt.mapcomposer.visualizador.desenho.Desenho;
import pt.mapcomposer.visualizador.desenho.Forma;
import pt.mapcomposer.visualizador.desenho.Tracado;

/** Desenha um mapa num Canvas. Usar sempre a mesma instância na mesma linha de execução. */
final class Desenhador {

    /** Formas mais pequenas do que isto, em píxeis, não se distinguem. */
    private static final float MINIMO_VISIVEL = 0.3f;

    private final Desenho desenho;
    private final Paint tinta = new Paint(Paint.ANTI_ALIAS_FLAG | Paint.SUBPIXEL_TEXT_FLAG
            | Paint.LINEAR_TEXT_FLAG);

    Desenhador(Desenho desenho) {
        this.desenho = desenho;
        tinta.setStrokeMiter(4);
    }

    /** Desenha a parte do mapa que cabe em largura × altura, com ecrã = mapa × escala + (dx, dy). */
    void desenhar(Canvas canvas, float escala, float dx, float dy, int largura, int altura) {
        float x0 = -dx / escala, y0 = -dy / escala;
        float x1 = (largura - dx) / escala, y1 = (altura - dy) / escala;
        float minimo = MINIMO_VISIVEL / escala;
        canvas.save();
        canvas.translate(dx, dy);
        canvas.scale(escala, escala);
        for (Forma f : desenho.formas) {
            if (f.visivel(x0, y0, x1, y1) && Math.max(f.x1 - f.x0, f.y1 - f.y0) >= minimo) {
                desenhar(canvas, f);
            }
        }
        canvas.restore();
    }

    private void desenhar(Canvas canvas, Forma f) {
        tinta.setColor(f.argb);
        if (f.tipo == Forma.TEXTO) {
            texto(canvas, f);
            return;
        }
        if (f.nativo == null) {
            f.nativo = caminho(f.tracado);
        }
        if (f.corte != null) {
            if (f.corteNativo == null) {
                f.corteNativo = caminho(f.corte);
            }
            canvas.save();
            canvas.clipPath((Path) f.corteNativo);
        }
        if (f.tipo == Forma.PREENCHER) {
            tinta.setStyle(Paint.Style.FILL);
        } else {
            tinta.setStyle(Paint.Style.STROKE);
            tinta.setStrokeWidth(f.largura);
            tinta.setStrokeCap(f.topo == Forma.TOPO_REDONDO ? Paint.Cap.ROUND : Paint.Cap.BUTT);
            tinta.setStrokeJoin(f.junta == Forma.JUNTA_VIVA ? Paint.Join.MITER
                    : f.junta == Forma.JUNTA_REDONDA ? Paint.Join.ROUND : Paint.Join.BEVEL);
        }
        canvas.drawPath((Path) f.nativo, tinta);
        if (f.corte != null) {
            canvas.restore();
        }
    }

    private static Path caminho(Tracado t) {
        Path p = new Path();
        p.setFillType(t.parImpar ? Path.FillType.EVEN_ODD : Path.FillType.WINDING);
        float[] v = t.pts;
        int i = 0;
        for (int k = 0; k < t.nOps; k++) {
            switch (t.ops[k]) {
                case Tracado.MOVER:
                    p.moveTo(v[i], v[i + 1]);
                    break;
                case Tracado.RETA:
                    p.lineTo(v[i], v[i + 1]);
                    break;
                case Tracado.CURVA:
                    p.cubicTo(v[i], v[i + 1], v[i + 2], v[i + 3], v[i + 4], v[i + 5]);
                    break;
                default:
                    p.close();
            }
            i += 2 * Tracado.pontosDe(t.ops[k]);
        }
        return p;
    }

    private void texto(Canvas canvas, Forma f) {
        int estilo = (f.negrito ? Typeface.BOLD : 0) | (f.italico ? Typeface.ITALIC : 0);
        tinta.setTypeface(Typeface.create(f.tipoLetra, estilo));
        tinta.setTextSize(f.tamanho);
        tinta.setTextAlign(f.alinhamento == 1 ? Paint.Align.CENTER
                : f.alinhamento == 2 ? Paint.Align.RIGHT : Paint.Align.LEFT);
        tinta.setStyle(f.largura > 0 ? Paint.Style.FILL_AND_STROKE : Paint.Style.FILL);
        tinta.setStrokeWidth(f.largura);
        tinta.setStrokeJoin(Paint.Join.ROUND);

        if (f.tracado != null) {
            if (f.nativo == null) {
                f.nativo = caminho(f.tracado);
            }
            canvas.drawTextOnPath(f.texto, (Path) f.nativo, 0, 0, tinta);
            return;
        }
        List<String> linhas = linhas(f);
        // A altura das maiúsculas é cerca de 0,72 do tamanho da letra.
        float maiuscula = 0.72f * f.tamanho;
        float y = f.y;
        if (f.alinhamentoVertical == 1) {
            y += (maiuscula - (linhas.size() - 1) * f.entrelinha) / 2;
        } else if (f.alinhamentoVertical == 2) {
            y -= tinta.ascent();
        }
        canvas.save();
        canvas.rotate((float) Math.toDegrees(f.angulo), f.x, f.y);
        for (String linha : linhas) {
            canvas.drawText(linha, f.x, y, tinta);
            y += f.entrelinha;
        }
        canvas.restore();
    }

    private List<String> linhas(Forma f) {
        List<String> linhas = new ArrayList<>();
        for (String paragrafo : f.texto.split("\n", -1)) {
            if (f.larguraCaixa <= 0) {
                linhas.add(paragrafo);
                continue;
            }
            String atual = "";
            for (String palavra : paragrafo.split(" ")) {
                String tentativa = atual.isEmpty() ? palavra : atual + " " + palavra;
                if (!atual.isEmpty() && tinta.measureText(tentativa) > f.larguraCaixa) {
                    linhas.add(atual);
                    atual = palavra;
                } else {
                    atual = tentativa;
                }
            }
            linhas.add(atual);
        }
        return linhas;
    }
}
