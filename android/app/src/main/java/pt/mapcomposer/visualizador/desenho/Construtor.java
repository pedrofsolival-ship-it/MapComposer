package pt.mapcomposer.visualizador.desenho;

import java.util.ArrayList;
import java.util.Collections;
import java.util.Comparator;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

import pt.mapcomposer.visualizador.ocd.MapaOcd;
import pt.mapcomposer.visualizador.ocd.MapaOcd.Coordenadas;
import pt.mapcomposer.visualizador.ocd.MapaOcd.Elemento;
import pt.mapcomposer.visualizador.ocd.MapaOcd.Objeto;
import pt.mapcomposer.visualizador.ocd.MapaOcd.Simbolo;

/** Aplica os símbolos aos objetos de um mapa e obtém as formas a desenhar. */
public final class Construtor {

    /** Limites contra ficheiros com padrões absurdamente densos. */
    private static final int MAX_LINHAS_TRAMA = 20000;
    private static final int MAX_CELULAS_PADRAO = 100000;

    private static final int DUPLA_COM_ENCHIMENTO = 1;
    private static final int DUPLA_ESQUERDA_TRACEJADA = 2, DUPLA_LADOS_TRACEJADOS = 3,
            DUPLA_TODA_TRACEJADA = 4;
    private static final int TRAMA_CRUZADA = 2;
    private static final int PADRAO_DESENCONTRADO = 2;
    private static final int CORTAR_NO_LIMITE = 0, SO_INTEIROS = 1, CENTRO_DENTRO = 2;
    private static final int CONTORNO_SOMBRA = 1, CONTORNO_LINHA = 2;

    private final MapaOcd mapa;
    private final Desenho desenho = new Desenho();
    /** Número da cor para a sua posição na tabela. */
    private final Map<Integer, Integer> ordemDasCores = new HashMap<>();

    private Construtor(MapaOcd mapa) {
        this.mapa = mapa;
        for (int i = 0; i < mapa.cores.size(); i++) {
            ordemDasCores.put(mapa.cores.get(i).numero, i);
        }
    }

    public static Desenho construir(MapaOcd mapa) {
        return new Construtor(mapa).construir();
    }

    private Desenho construir() {
        desenho.escala = mapa.escala;
        desenho.omitidos = mapa.ilegiveis;
        desenho.mapasDeFundo = mapa.mapasDeFundo;
        for (Objeto o : mapa.objetos) {
            Simbolo s = mapa.simbolos.get(o.simbolo);
            if (s == null || o.coords.n() == 0) {
                desenho.omitidos++;
            } else if (!s.oculto) {
                objeto(o, s);
            }
        }
        Collections.sort(desenho.formas, new Comparator<Forma>() {
            @Override
            public int compare(Forma a, Forma b) {
                return Integer.compare(b.cor, a.cor);
            }
        });
        limites();
        return desenho;
    }

    private void limites() {
        desenho.x0 = desenho.y0 = Float.MAX_VALUE;
        desenho.x1 = desenho.y1 = -Float.MAX_VALUE;
        for (Forma f : desenho.formas) {
            desenho.x0 = Math.min(desenho.x0, f.x0);
            desenho.y0 = Math.min(desenho.y0, f.y0);
            desenho.x1 = Math.max(desenho.x1, f.x1);
            desenho.y1 = Math.max(desenho.y1, f.y1);
        }
    }

    private void objeto(Objeto o, Simbolo s) {
        Coordenadas c = o.coords;
        double angulo = -Math.toRadians(o.angulo / 10.0);
        switch (s.tipo) {
            case MapaOcd.PONTO:
                Marcas marcas = new Marcas(s.elementos);
                marcas.por(c.x(0), -c.y(0), angulo, 1);
                marcas.juntarAoDesenho(null);
                break;
            case MapaOcd.LINHA:
                linha(Linha.de(c, 0, c.n(), false), c, s);
                break;
            case MapaOcd.AREA:
                area(c, s, angulo);
                break;
            case MapaOcd.TEXTO:
                texto(o, s, angulo);
                break;
            case MapaOcd.TEXTO_LINHA:
                textoEmLinha(o, s);
                break;
            case MapaOcd.RETANGULO:
                retangulo(c, s);
                break;
            default:
                desenho.omitidos++;
        }
    }

    // Formas simples

    private Forma nova(int tipo, int numeroCor) {
        Integer ordem = ordemDasCores.get(numeroCor);
        return ordem == null ? null : new Forma(tipo, ordem, mapa.cores.get(ordem).argb);
    }

    private void juntar(Forma f) {
        f.calcularLimites();
        desenho.formas.add(f);
    }

    private void preencher(Tracado t, int cor, Tracado corte) {
        Forma f = nova(Forma.PREENCHER, cor);
        if (f != null && !t.vazio()) {
            f.tracado = t;
            f.corte = corte;
            juntar(f);
        }
    }

    /** estilo: 0 bisel e topo reto, 1 redondo, 4 quina viva e topo reto (códigos do formato). */
    private void tracar(Tracado t, int cor, float largura, int estilo, Tracado corte) {
        Forma f = nova(Forma.TRACAR, cor);
        if (f != null && !t.vazio() && largura > 0) {
            f.tracado = t;
            f.largura = largura;
            f.topo = estilo == 1 ? Forma.TOPO_REDONDO : Forma.TOPO_RETO;
            f.junta = estilo == 4 ? Forma.JUNTA_VIVA
                    : estilo == 0 ? Forma.JUNTA_BISEL : Forma.JUNTA_REDONDA;
            f.corte = corte;
            juntar(f);
        }
    }

    /** Traçado exato, com as curvas do ficheiro. */
    private static Tracado tracado(Coordenadas c, boolean area) {
        Tracado t = new Tracado();
        t.parImpar = area;
        int inicio = 0;
        for (int i = 0; i < c.n(); i++) {
            float x = c.x(i), y = -c.y(i);
            if (i == 0) {
                t.mover(x, y);
            } else if (area && c.buraco(i)) {
                t.fechar();
                t.mover(x, y);
                inicio = i;
            } else if (c.curva(i)) {
                t.curva(x, y, c.x(i + 1), -c.y(i + 1), c.x(i + 2), -c.y(i + 2));
                i += 2;
            } else {
                t.reta(x, y);
            }
        }
        int fim = c.n() - 1;
        if (area || fim > 1 && c.x(fim) == c.x(inicio) && c.y(fim) == c.y(inicio)) {
            t.fechar();
        }
        return t;
    }

    // Símbolos pontuais

    /** Reúne repetições dos mesmos elementos, para não criar uma forma por cada uma. */
    private final class Marcas {
        private final Elemento[] elementos;
        private final Tracado[] modelos;
        private final Tracado[] reunidos;
        final float raio;

        Marcas(Elemento[] elementos) {
            this.elementos = elementos;
            modelos = new Tracado[elementos.length];
            reunidos = new Tracado[elementos.length];
            float maior = 0;
            for (int i = 0; i < elementos.length; i++) {
                Tracado m = modelo(elementos[i]);
                modelos[i] = m;
                reunidos[i] = new Tracado();
                if (!m.vazio()) {
                    float folga = contorno(elementos[i]) ? elementos[i].largura / 2f : 0;
                    maior = Math.max(maior, folga + Math.max(Math.max(-m.x0, m.x1),
                            Math.max(-m.y0, m.y1)));
                }
            }
            raio = maior;
        }

        private boolean contorno(Elemento e) {
            return e.tipo == Elemento.LINHA || e.tipo == Elemento.CIRCUNFERENCIA;
        }

        private Tracado modelo(Elemento e) {
            boolean circular = e.tipo == Elemento.CIRCULO || e.tipo == Elemento.CIRCUNFERENCIA;
            if (!circular) {
                return tracado(e.coords, e.tipo == Elemento.AREA);
            }
            Tracado t = new Tracado();
            // Na circunferência, o diâmetro mede-se pelo meio do traço.
            float r = e.diametro / 2f;
            if (r > 0) {
                boolean centrado = e.coords.n() == 0;
                t.circulo(centrado ? 0 : e.coords.x(0), centrado ? 0 : -e.coords.y(0), r);
            }
            return t;
        }

        void por(float x, float y, double angulo, float escala) {
            for (int i = 0; i < modelos.length; i++) {
                reunidos[i].juntar(modelos[i], angulo, escala, x, y);
            }
        }

        /** Põe só os elementos que cumprem a regra; cada um é avaliado em separado, como no OCAD. */
        void porDentro(float x, float y, double angulo, List<Linha> aneis, int corte) {
            float cos = (float) Math.cos(angulo), sin = (float) Math.sin(angulo);
            for (int i = 0; i < modelos.length; i++) {
                Tracado m = modelos[i];
                if (m.vazio()) {
                    continue;
                }
                float mx = (m.x0 + m.x1) / 2, my = (m.y0 + m.y1) / 2;
                float r = Math.max(m.x1 - m.x0, m.y1 - m.y0) / 2;
                if (aceitar(aneis, x + mx * cos - my * sin, y + mx * sin + my * cos, r, corte)) {
                    reunidos[i].juntar(m, angulo, 1, x, y);
                }
            }
        }

        void juntarAoDesenho(Tracado corte) {
            for (int i = 0; i < elementos.length; i++) {
                Elemento e = elementos[i];
                if (contorno(e)) {
                    tracar(reunidos[i], e.cor, e.largura, e.estilo, corte);
                } else {
                    preencher(reunidos[i], e.cor, corte);
                }
            }
        }
    }

    // Linhas

    /** c é o caminho de origem, quando a linha o segue por inteiro, ou null. */
    private void linha(Linha l, Coordenadas c, Simbolo s) {
        if (l.n < 2) {
            return;
        }
        float comprimento = l.comprimento();
        if (s.molduraLargura > 0) {
            Tracado t = new Tracado();
            l.troco(t, 0, comprimento);
            tracar(t, s.molduraCor, s.molduraLargura, s.molduraEstilo, null);
        }
        if (s.duplaModo != 0) {
            linhaDupla(l, s);
        }

        boolean bicuda = s.estilo == 2 || s.estilo == 3 || s.estilo == 6;
        float de = Math.max(0, s.distInicio), ate = comprimento - Math.max(0, s.distFim);
        boolean inteira = de == 0 && ate == comprimento;
        Padrao padrao = Padrao.de(l, s);
        if (s.largura > 0) {
            boolean tracejada = s.intervalo > 0 || s.intervaloSec > 0;
            int estilo = bicuda ? 3 : s.estilo;
            Tracado t = new Tracado();
            if (!tracejada && inteira && !l.temVirtuais && c != null) {
                t = tracado(c, false);
            } else {
                float a = bicuda ? Math.min(de, comprimento / 2) : de;
                float b = bicuda ? Math.max(ate, comprimento / 2) : ate;
                for (float[] traco : padrao.tracos) {
                    l.troco(t, Math.max(a, traco[0]), Math.min(b, traco[1]));
                }
                if (bicuda && !inteira) {
                    Tracado pontas = new Tracado();
                    ponta(l, pontas, a, 0, s.largura);
                    ponta(l, pontas, b, comprimento, s.largura);
                    preencher(pontas, s.cor, null);
                }
            }
            tracar(t, s.cor, s.largura, estilo, null);
        }
        simbolosDaLinha(l, s, padrao);
    }

    /** Afunila a linha desde a distância larga até à distância do bico. */
    private static void ponta(Linha l, Tracado t, float larga, float bico, float largura) {
        float comp = Math.abs(bico - larga);
        if (comp <= 0) {
            return;
        }
        int passos = 12;
        float[] ex = new float[passos + 1], ey = new float[passos + 1];
        for (int lado = 1; lado >= -1; lado -= 2) {
            for (int k = 0; k <= passos; k++) {
                int i = lado > 0 ? k : passos - k;
                float d = larga + (bico - larga) * i / passos;
                int seg = l.segmento(d);
                double normal = l.direcao(seg) + Math.PI / 2;
                float r = lado * largura / 2 * (passos - i) / passos;
                ex[k] = l.xEm(seg, d) + r * (float) Math.cos(normal);
                ey[k] = l.yEm(seg, d) + r * (float) Math.sin(normal);
            }
            for (int k = 0; k <= passos; k++) {
                if (lado > 0 && k == 0) {
                    t.mover(ex[k], ey[k]);
                } else {
                    t.reta(ex[k], ey[k]);
                }
            }
        }
        t.fechar();
    }

    private void linhaDupla(Linha l, Simbolo s) {
        boolean enchimento = (s.duplaOpcoes & DUPLA_COM_ENCHIMENTO) != 0;
        if (enchimento) {
            lado(l, s.duplaCor, s.duplaLargura, s, s.duplaModo == DUPLA_TODA_TRACEJADA);
        }
        boolean direitaTracejada = s.duplaModo == DUPLA_LADOS_TRACEJADOS
                || s.duplaModo == DUPLA_TODA_TRACEJADA;
        if (s.duplaLargEsq > 0) {
            lado(l.paralela(-(s.duplaLargura + s.duplaLargEsq) / 2f), s.duplaCorEsq, s.duplaLargEsq,
                    s, direitaTracejada || s.duplaModo == DUPLA_ESQUERDA_TRACEJADA);
        }
        if (s.duplaLargDir > 0) {
            lado(l.paralela((s.duplaLargura + s.duplaLargDir) / 2f), s.duplaCorDir, s.duplaLargDir,
                    s, direitaTracejada);
        }
    }

    private void lado(Linha l, int cor, float largura, Simbolo s, boolean tracejado) {
        Padrao p = Padrao.simples(l.comprimento(), tracejado ? s.duplaComp : 0, s.duplaIntervalo);
        Tracado t = new Tracado();
        for (float[] traco : p.tracos) {
            l.troco(t, traco[0], traco[1]);
        }
        tracar(t, cor, largura, 4, null);
    }

    private void simbolosDaLinha(Linha l, Simbolo s, Padrao padrao) {
        float comprimento = l.comprimento();
        if (s.primarios.length > 0 && s.numPrimarios > 0) {
            Marcas m = new Marcas(s.primarios);
            for (float centro : padrao.primarios) {
                for (int k = 0; k < s.numPrimarios; k++) {
                    float d = centro + (k - (s.numPrimarios - 1) / 2f) * s.distPrimarios;
                    if (d >= 0 && d <= comprimento) {
                        porNaLinha(m, l, d, reducao(s, d / comprimento));
                    }
                }
            }
            m.juntarAoDesenho(null);
        }
        if (s.secundarios.length > 0) {
            Marcas m = new Marcas(s.secundarios);
            for (float d : padrao.secundarios) {
                porNaLinha(m, l, d, reducao(s, d / comprimento));
            }
            m.juntarAoDesenho(null);
        }
        if (s.cantos.length > 0) {
            Marcas m = new Marcas(s.cantos);
            for (int i = 0; i < l.n; i++) {
                if (l.canto(i)) {
                    m.por(l.x[i], l.y[i], l.direcaoNoPonto(i), 1);
                }
            }
            m.juntarAoDesenho(null);
        }
        if (s.inicio.length > 0) {
            Marcas m = new Marcas(s.inicio);
            m.por(l.x[0], l.y[0], l.direcao(0), 1);
            m.juntarAoDesenho(null);
        }
        if (s.fim.length > 0) {
            Marcas m = new Marcas(s.fim);
            m.por(l.x[l.n - 1], l.y[l.n - 1], l.direcao(l.n - 2), 1);
            m.juntarAoDesenho(null);
        }
    }

    private static void porNaLinha(Marcas m, Linha l, float d, float escala) {
        int seg = l.segmento(d);
        m.por(l.xEm(seg, d), l.yEm(seg, d), l.direcao(seg), escala);
    }

    /** Diminuição dos símbolos para o fim da linha (modo 1) ou para as duas pontas (modo 2). */
    private static float reducao(Simbolo s, float t) {
        float percurso = s.reducaoModo == 1 ? t : s.reducaoModo == 2 ? Math.abs(2 * t - 1) : 0;
        return 1 - percurso * (1 - Math.max(0, Math.min(100, s.reducaoTamanho)) / 100f);
    }

    // Áreas

    private void area(Coordenadas c, Simbolo s, double angulo) {
        Tracado limite = tracado(c, true);
        if (s.preenchida) {
            preencher(limite, s.cor, null);
        }
        if (s.tramaModo != 0 && s.tramaDist > 0) {
            trama(limite, s, angulo - Math.toRadians(s.tramaAngulo1 / 10.0));
            if (s.tramaModo == TRAMA_CRUZADA) {
                trama(limite, s, angulo - Math.toRadians(s.tramaAngulo2 / 10.0));
            }
        }
        boolean comPadrao = s.padraoModo != 0 && s.padraoLargura > 0 && s.padraoAltura > 0
                && s.elementos.length > 0;
        Simbolo contorno = s.comContorno ? mapa.simbolos.get(s.simboloContorno) : null;
        boolean comContorno = contorno != null && contorno.tipo == MapaOcd.LINHA && !contorno.oculto;
        if (!comPadrao && !comContorno) {
            return;
        }
        List<Linha> aneis = aneis(c);
        if (comPadrao) {
            padraoDePontos(limite, aneis, s, angulo - Math.toRadians(s.padraoAngulo / 10.0));
        }
        if (comContorno) {
            for (Linha anel : aneis) {
                linha(anel, null, contorno);
            }
        }
    }

    private static List<Linha> aneis(Coordenadas c) {
        List<Linha> aneis = new ArrayList<>();
        int inicio = 0;
        for (int i = 1; i <= c.n(); i++) {
            if (i == c.n() || c.buraco(i)) {
                aneis.add(Linha.de(c, inicio, i, true));
                inicio = i;
            }
        }
        return aneis;
    }

    /** Limites do traçado num referencial rodado: {u0, v0, u1, v1}. */
    private static double[] limitesRodados(Tracado t, double cos, double sin) {
        double[] l = {Double.MAX_VALUE, Double.MAX_VALUE, -Double.MAX_VALUE, -Double.MAX_VALUE};
        for (int i = 0; i < 4; i++) {
            float x = i % 2 == 0 ? t.x0 : t.x1, y = i < 2 ? t.y0 : t.y1;
            double u = x * cos + y * sin, v = -x * sin + y * cos;
            l[0] = Math.min(l[0], u);
            l[1] = Math.min(l[1], v);
            l[2] = Math.max(l[2], u);
            l[3] = Math.max(l[3], v);
        }
        return l;
    }

    private void trama(Tracado limite, Simbolo s, double angulo) {
        double cos = Math.cos(angulo), sin = Math.sin(angulo);
        double[] l = limitesRodados(limite, cos, sin);
        long primeira = (long) Math.ceil((l[1] - s.tramaLargura) / s.tramaDist);
        long ultima = (long) Math.floor((l[3] + s.tramaLargura) / s.tramaDist);
        if (ultima - primeira > MAX_LINHAS_TRAMA) {
            desenho.omitidos++;
            return;
        }
        Tracado t = new Tracado();
        for (long i = primeira; i <= ultima; i++) {
            double v = i * (double) s.tramaDist;
            t.mover((float) (l[0] * cos - v * sin), (float) (l[0] * sin + v * cos));
            t.reta((float) (l[2] * cos - v * sin), (float) (l[2] * sin + v * cos));
        }
        tracar(t, s.tramaCor, s.tramaLargura, 0, limite);
    }

    private void padraoDePontos(Tracado limite, List<Linha> aneis, Simbolo s, double angulo) {
        double cos = Math.cos(angulo), sin = Math.sin(angulo);
        double[] l = limitesRodados(limite, cos, sin);
        Marcas m = new Marcas(s.elementos);
        double dx = s.padraoLargura, dy = s.padraoAltura;
        long i0 = (long) Math.floor((l[0] - m.raio) / dx) - 1, i1 = (long) Math.ceil((l[2] + m.raio) / dx);
        long j0 = (long) Math.floor((l[1] - m.raio) / dy), j1 = (long) Math.ceil((l[3] + m.raio) / dy);
        if ((i1 - i0 + 1) * (j1 - j0 + 1) > MAX_CELULAS_PADRAO) {
            desenho.omitidos++;
            return;
        }
        for (long j = j0; j <= j1; j++) {
            double desvio = s.padraoModo == PADRAO_DESENCONTRADO && (j & 1) != 0 ? dx / 2 : 0;
            for (long i = i0; i <= i1; i++) {
                double u = i * dx + desvio, v = j * dy;
                float x = (float) (u * cos - v * sin), y = (float) (u * sin + v * cos);
                if (s.padraoCorte == CORTAR_NO_LIMITE) {
                    m.por(x, y, angulo, 1);
                } else {
                    m.porDentro(x, y, angulo, aneis, s.padraoCorte);
                }
            }
        }
        m.juntarAoDesenho(s.padraoCorte == CORTAR_NO_LIMITE ? limite : null);
    }

    private static boolean aceitar(List<Linha> aneis, float x, float y, float raio, int corte) {
        boolean centro = dentro(aneis, x, y);
        if (corte == CENTRO_DENTRO) {
            return centro;
        }
        boolean todos = centro, algum = centro;
        for (int i = 0; i < 8; i++) {
            boolean d = dentro(aneis, x + raio * (float) Math.cos(i * Math.PI / 4),
                    y + raio * (float) Math.sin(i * Math.PI / 4));
            todos &= d;
            algum |= d;
        }
        return corte == SO_INTEIROS ? todos : algum;
    }

    private static boolean dentro(List<Linha> aneis, float x, float y) {
        boolean dentro = false;
        for (Linha a : aneis) {
            for (int i = 1; i < a.n; i++) {
                if (a.y[i] > y != a.y[i - 1] > y && x < (a.x[i - 1] - a.x[i]) * (y - a.y[i])
                        / (a.y[i - 1] - a.y[i]) + a.x[i]) {
                    dentro = !dentro;
                }
            }
        }
        return dentro;
    }

    // Texto

    private Forma novoTexto(String texto, Simbolo s) {
        Forma f = nova(Forma.TEXTO, s.cor);
        if (f == null || texto.trim().isEmpty()) {
            return null;
        }
        f.texto = texto;
        f.tipoLetra = s.tipoLetra;
        f.negrito = s.negrito;
        f.italico = s.italico;
        // De décimos de ponto para 1/100 mm.
        f.tamanho = s.tamanho / 10f / 72 * 2540;
        f.entrelinha = f.tamanho * (s.entrelinha > 0 ? s.entrelinha / 100f : 1.2f);
        f.alinhamento = (s.alinhamento & 3) == 3 ? 0 : s.alinhamento & 3;
        f.alinhamentoVertical = s.alinhamento >> 2 & 3;
        return f;
    }

    private void texto(Objeto o, Simbolo s, double angulo) {
        Coordenadas c = o.coords;
        Forma f = novoTexto(o.texto, s);
        if (f == null) {
            return;
        }
        f.angulo = angulo;
        if (o.tipo == MapaOcd.TEXTO_CAIXA && c.n() >= 4) {
            // Cantos: inferior esquerdo, inferior direito, superior direito, superior esquerdo.
            float t = f.alinhamento / 2f;
            f.x = c.x(3) + t * (c.x(2) - c.x(3));
            f.y = -c.y(3) - t * (c.y(2) - c.y(3));
            f.larguraCaixa = (float) Math.hypot(c.x(2) - c.x(3), c.y(2) - c.y(3));
            f.alinhamentoVertical = 2;
        } else {
            f.x = c.x(0);
            f.y = -c.y(0);
        }
        juntarTexto(f, s);
    }

    private void textoEmLinha(Objeto o, Simbolo s) {
        Forma f = novoTexto(o.texto.replace('\n', ' '), s);
        if (f != null && o.coords.n() > 1) {
            f.tracado = tracado(o.coords, false);
            juntarTexto(f, s);
        }
    }

    private void juntarTexto(Forma f, Simbolo s) {
        if (s.contornoModo == CONTORNO_LINHA || s.contornoModo == CONTORNO_SOMBRA) {
            Forma fundo = nova(Forma.TEXTO, s.contornoCor);
            if (fundo != null) {
                fundo.texto = f.texto;
                fundo.tipoLetra = f.tipoLetra;
                fundo.negrito = f.negrito;
                fundo.italico = f.italico;
                fundo.tamanho = f.tamanho;
                fundo.entrelinha = f.entrelinha;
                fundo.alinhamento = f.alinhamento;
                fundo.alinhamentoVertical = f.alinhamentoVertical;
                fundo.larguraCaixa = f.larguraCaixa;
                fundo.angulo = f.angulo;
                fundo.tracado = f.tracado;
                boolean sombra = s.contornoModo == CONTORNO_SOMBRA;
                fundo.x = f.x + (sombra ? s.contornoDx : 0);
                fundo.y = f.y - (sombra ? s.contornoDy : 0);
                fundo.largura = sombra ? 0 : 2 * s.contornoLargura;
                juntar(fundo);
            }
        }
        juntar(f);
    }

    // Retângulos

    private void retangulo(Coordenadas c, Simbolo s) {
        if (c.n() < 4) {
            desenho.omitidos++;
            return;
        }
        float ox = c.x(3), oy = -c.y(3);
        float largura = (float) Math.hypot(c.x(2) - ox, -c.y(2) - oy);
        float altura = (float) Math.hypot(c.x(0) - ox, -c.y(0) - oy);
        if (largura == 0 || altura == 0) {
            return;
        }
        double angulo = Math.atan2(-c.y(2) - oy, c.x(2) - ox);
        float r = Math.min(s.raio, Math.min(largura, altura) / 2);
        // Desenhado na origem, sem rotação, e depois colocado no lugar.
        Tracado t = new Tracado();
        t.mover(r, 0);
        t.reta(largura - r, 0);
        t.curva(largura - r * .4477f, 0, largura, r * .4477f, largura, r);
        t.reta(largura, altura - r);
        t.curva(largura, altura - r * .4477f, largura - r * .4477f, altura, largura - r, altura);
        t.reta(r, altura);
        t.curva(r * .4477f, altura, 0, altura - r * .4477f, 0, altura - r);
        t.reta(0, r);
        t.curva(0, r * .4477f, r * .4477f, 0, r, 0);
        t.fechar();
        Tracado moldura = new Tracado();
        moldura.juntar(t, angulo, 1, ox, oy);
        tracar(moldura, s.cor, s.largura, 1, null);

        if ((s.grelhaOpcoes & 1) != 0 && s.celulaLargura > 0 && s.celulaAltura > 0) {
            grelha(s, largura, altura, angulo, ox, oy);
        }
    }

    private void grelha(Simbolo s, float largura, float altura, double angulo, float ox, float oy) {
        int nx = Math.max(1, Math.min(200, Math.round(largura / s.celulaLargura)));
        int ny = Math.max(1, Math.min(200, Math.round(altura / s.celulaAltura)));
        float cl = largura / nx, ca = altura / ny;
        Tracado t = new Tracado();
        for (int i = 1; i < nx; i++) {
            t.mover(i * cl, 0);
            t.reta(i * cl, altura);
        }
        for (int j = 1; j < ny; j++) {
            t.mover(0, j * ca);
            t.reta(largura, j * ca);
        }
        Tracado linhas = new Tracado();
        linhas.juntar(t, angulo, 1, ox, oy);
        tracar(linhas, s.cor, 15, 0, null);

        double cos = Math.cos(angulo), sin = Math.sin(angulo);
        boolean deBaixo = (s.grelhaOpcoes & 2) != 0;
        for (int j = 0; j < ny; j++) {
            for (int i = 0; i < nx; i++) {
                int numero = (deBaixo ? ny - 1 - j : j) * nx + i + 1;
                Forma f = nova(Forma.TEXTO, s.cor);
                if (f == null) {
                    return;
                }
                f.texto = numero > nx * ny - s.celulasSemNumero ? s.textoSemNumero : "" + numero;
                f.tipoLetra = "Arial";
                f.negrito = true;
                f.tamanho = Math.min(529, ca * .6f);
                f.entrelinha = f.tamanho;
                double x = (i + .07) * cl, y = (j + .04) * ca;
                f.x = (float) (ox + x * cos - y * sin);
                f.y = (float) (oy + x * sin + y * cos);
                f.angulo = angulo;
                f.alinhamentoVertical = 2;
                juntar(f);
            }
        }
    }
}
