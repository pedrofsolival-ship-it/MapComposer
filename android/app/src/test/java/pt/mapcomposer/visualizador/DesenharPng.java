package pt.mapcomposer.visualizador;

import java.awt.BasicStroke;
import java.awt.Color;
import java.awt.Font;
import java.awt.Graphics2D;
import java.awt.RenderingHints;
import java.awt.Shape;
import java.awt.geom.AffineTransform;
import java.awt.geom.Path2D;
import java.awt.image.BufferedImage;
import java.io.File;
import java.nio.file.Files;
import java.nio.file.Paths;

import javax.imageio.ImageIO;

import pt.mapcomposer.visualizador.desenho.Construtor;
import pt.mapcomposer.visualizador.desenho.Desenho;
import pt.mapcomposer.visualizador.desenho.Forma;
import pt.mapcomposer.visualizador.desenho.Tracado;
import pt.mapcomposer.visualizador.ocd.LeitorOcd;

/**
 * Desenha um .ocd num PNG, no computador, para comparar com uma imagem de referência.
 *
 * Uso: DesenharPng mapa.ocd saida.png [pontosPorPolegada [origemX origemY largura altura]]
 * A origem é a posição, em píxeis, do canto superior esquerdo da imagem.
 */
public final class DesenharPng {

    public static void main(String[] a) throws Exception {
        long t0 = System.nanoTime();
        Desenho d = Construtor.construir(LeitorOcd.ler(Files.readAllBytes(Paths.get(a[0]))));
        System.out.printf("%d formas, %d omitidos, escala %.0f, %d ms%n", d.formas.size(),
                d.omitidos, d.escala, (System.nanoTime() - t0) / 1000000);
        double e = (a.length > 2 ? Double.parseDouble(a[2]) : 150) / 2540;
        boolean recorte = a.length > 3;
        double ox = recorte ? Double.parseDouble(a[3]) : d.x0 * e;
        double oy = recorte ? Double.parseDouble(a[4]) : d.y0 * e;
        int w = recorte ? Integer.parseInt(a[5]) : (int) Math.ceil((d.x1 - d.x0) * e);
        int h = recorte ? Integer.parseInt(a[6]) : (int) Math.ceil((d.y1 - d.y0) * e);
        BufferedImage imagem = new BufferedImage(w, h, BufferedImage.TYPE_INT_RGB);
        Graphics2D g = imagem.createGraphics();
        g.setColor(Color.WHITE);
        g.fillRect(0, 0, w, h);
        g.setRenderingHint(RenderingHints.KEY_ANTIALIASING, RenderingHints.VALUE_ANTIALIAS_ON);
        g.setRenderingHint(RenderingHints.KEY_STROKE_CONTROL, RenderingHints.VALUE_STROKE_PURE);
        g.translate(-ox, -oy);
        g.scale(e, e);
        for (Forma f : d.formas) {
            desenhar(g, f);
        }
        ImageIO.write(imagem, "png", new File(a[1]));
    }

    private static void desenhar(Graphics2D g, Forma f) {
        g.setColor(new Color(f.argb, true));
        if (f.tipo == Forma.TEXTO) {
            AffineTransform antes = g.getTransform();
            g.rotate(f.angulo, f.x, f.y);
            g.setFont(new Font(f.tipoLetra, f.negrito ? Font.BOLD : Font.PLAIN, 1)
                    .deriveFont(f.tamanho));
            float y = f.y;
            for (String linha : f.texto.split("\n")) {
                g.drawString(linha, f.x, y);
                y += f.entrelinha;
            }
            g.setTransform(antes);
            return;
        }
        Shape corte = g.getClip();
        if (f.corte != null) {
            g.clip(caminho(f.corte));
        }
        if (f.tipo == Forma.PREENCHER) {
            g.fill(caminho(f.tracado));
        } else {
            int topo = f.topo == Forma.TOPO_REDONDO ? BasicStroke.CAP_ROUND : BasicStroke.CAP_BUTT;
            int junta = f.junta == Forma.JUNTA_VIVA ? BasicStroke.JOIN_MITER
                    : f.junta == Forma.JUNTA_REDONDA ? BasicStroke.JOIN_ROUND : BasicStroke.JOIN_BEVEL;
            g.setStroke(new BasicStroke(f.largura, topo, junta, 4));
            g.draw(caminho(f.tracado));
        }
        g.setClip(corte);
    }

    private static Path2D caminho(Tracado t) {
        Path2D p = new Path2D.Float(t.parImpar ? Path2D.WIND_EVEN_ODD : Path2D.WIND_NON_ZERO);
        float[] v = t.pts;
        int i = 0;
        for (int k = 0; k < t.nOps; k++) {
            switch (t.ops[k]) {
                case Tracado.MOVER: p.moveTo(v[i], v[i + 1]); break;
                case Tracado.RETA: p.lineTo(v[i], v[i + 1]); break;
                case Tracado.CURVA:
                    p.curveTo(v[i], v[i + 1], v[i + 2], v[i + 3], v[i + 4], v[i + 5]); break;
                default: p.closePath();
            }
            i += 2 * Tracado.pontosDe(t.ops[k]);
        }
        return p;
    }
}
