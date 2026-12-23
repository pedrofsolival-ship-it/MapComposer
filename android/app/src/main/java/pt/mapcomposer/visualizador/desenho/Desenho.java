package pt.mapcomposer.visualizador.desenho;

import java.util.ArrayList;
import java.util.List;

/** Mapa pronto a desenhar: formas ordenadas de baixo para cima, em 1/100 mm e com y para baixo. */
public final class Desenho {
    public final List<Forma> formas = new ArrayList<>();
    public float x0, y0, x1, y1;
    /** Denominador da escala, ou 0 se for desconhecida. */
    public double escala;
    /** Partes do ficheiro que não foi possível mostrar. */
    public int omitidos;
    public int mapasDeFundo;

    public boolean vazio() {
        return formas.isEmpty();
    }
}
