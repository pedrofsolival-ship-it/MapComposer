package pt.mapcomposer.visualizador;

import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Paint;
import android.graphics.RectF;
import android.util.AttributeSet;
import android.view.GestureDetector;
import android.view.MotionEvent;
import android.view.ScaleGestureDetector;
import android.view.View;
import android.widget.OverScroller;

import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

import pt.mapcomposer.visualizador.desenho.Desenho;

/**
 * Mostra o mapa, com deslocação e ampliação por gestos.
 *
 * O mapa é desenhado em segundo plano para uma imagem do tamanho do ecrã. Durante um gesto mostra-se
 * a última imagem, transformada, sobre uma imagem geral do mapa, até a nova estar pronta.
 */
public final class VistaMapa extends View {

    private static final int LADO_IMAGEM_GERAL = 1536;
    private static final float PASSO_AMPLIACAO = 1.6f;
    /** Ampliação máxima em relação ao tamanho real do mapa impresso. */
    private static final float AMPLIACAO_MAXIMA = 20;

    private final ExecutorService executor = Executors.newSingleThreadExecutor();
    private final GestureDetector gestos;
    private final ScaleGestureDetector pinca;
    private final OverScroller inercia;
    private final Paint suave = new Paint(Paint.FILTER_BITMAP_FLAG);
    private final Paint barra = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final RectF destino = new RectF();
    private final float dp;

    private Desenho desenho;
    private Desenhador desenhador;

    /** Ecrã = mapa × escala + (dx, dy). */
    private float escala = 1, dx, dy;
    private boolean ajustado;

    private Bitmap geral;
    private Imagem visivel, reserva;
    private boolean aDesenhar;

    /** Imagem de uma parte do mapa e a posição em que foi desenhada. */
    private static final class Imagem {
        Bitmap bitmap;
        float escala, dx, dy;
    }

    public VistaMapa(Context contexto, AttributeSet atributos) {
        super(contexto, atributos);
        dp = getResources().getDisplayMetrics().density;
        inercia = new OverScroller(contexto);
        pinca = new ScaleGestureDetector(contexto,
                new ScaleGestureDetector.SimpleOnScaleGestureListener() {
                    private float focoX, focoY;

                    @Override
                    public boolean onScaleBegin(ScaleGestureDetector d) {
                        focoX = d.getFocusX();
                        focoY = d.getFocusY();
                        return desenho != null;
                    }

                    @Override
                    public boolean onScale(ScaleGestureDetector d) {
                        dx += d.getFocusX() - focoX;
                        dy += d.getFocusY() - focoY;
                        focoX = d.getFocusX();
                        focoY = d.getFocusY();
                        ampliar(d.getScaleFactor(), focoX, focoY);
                        return true;
                    }
                });
        gestos = new GestureDetector(contexto, new GestureDetector.SimpleOnGestureListener() {
            @Override
            public boolean onDown(MotionEvent e) {
                inercia.forceFinished(true);
                return true;
            }

            @Override
            public boolean onScroll(MotionEvent a, MotionEvent b, float x, float y) {
                if (!pinca.isInProgress()) {
                    mover(dx - x, dy - y);
                }
                return true;
            }

            @Override
            public boolean onFling(MotionEvent a, MotionEvent b, float vx, float vy) {
                int longe = Integer.MAX_VALUE / 4;
                inercia.fling((int) dx, (int) dy, (int) vx, (int) vy, -longe, longe, -longe, longe);
                postInvalidateOnAnimation();
                return true;
            }

            @Override
            public boolean onDoubleTap(MotionEvent e) {
                ampliar(2, e.getX(), e.getY());
                return true;
            }
        });
        pinca.setQuickScaleEnabled(false);
    }

    /** Mostra um mapa novo, ou nenhum se for null. */
    public void mostrar(Desenho novo) {
        inercia.forceFinished(true);
        desenho = novo;
        desenhador = novo == null ? null : new Desenhador(novo);
        geral = null;
        visivel = null;
        ajustado = false;
        if (novo != null) {
            desenharGeral();
            verTudo();
        }
        invalidate();
    }

    /** Enquadra o mapa inteiro. */
    public void verTudo() {
        if (desenho == null || getWidth() == 0 || getHeight() == 0) {
            return;
        }
        inercia.forceFinished(true);
        escala = escalaInteira();
        dx = (getWidth() - (desenho.x0 + desenho.x1) * escala) / 2;
        dy = (getHeight() - (desenho.y0 + desenho.y1) * escala) / 2;
        ajustado = true;
        atualizar();
    }

    public void aproximar() {
        ampliar(PASSO_AMPLIACAO, getWidth() / 2f, getHeight() / 2f);
    }

    public void afastar() {
        ampliar(1 / PASSO_AMPLIACAO, getWidth() / 2f, getHeight() / 2f);
    }

    /** Liberta a linha de execução de desenho. */
    public void terminar() {
        executor.shutdownNow();
    }

    private float escalaInteira() {
        float margem = 0.96f;
        return margem * Math.min(getWidth() / Math.max(1, desenho.x1 - desenho.x0),
                getHeight() / Math.max(1, desenho.y1 - desenho.y0));
    }

    private void ampliar(float fator, float focoX, float focoY) {
        if (desenho == null) {
            return;
        }
        float minima = escalaInteira() / 2;
        float maxima = Math.max(minima * 4,
                AMPLIACAO_MAXIMA * getResources().getDisplayMetrics().densityDpi / 2540f);
        float nova = Math.max(minima, Math.min(maxima, escala * fator));
        float f = nova / escala;
        escala = nova;
        mover(focoX + (dx - focoX) * f, focoY + (dy - focoY) * f);
    }

    /** Desloca o mapa, sem o deixar sair do centro do ecrã. */
    private void mover(float novoDx, float novoDy) {
        if (desenho == null) {
            return;
        }
        float cx = getWidth() / 2f, cy = getHeight() / 2f;
        dx = Math.max(cx - desenho.x1 * escala, Math.min(cx - desenho.x0 * escala, novoDx));
        dy = Math.max(cy - desenho.y1 * escala, Math.min(cy - desenho.y0 * escala, novoDy));
        atualizar();
    }

    private void atualizar() {
        invalidate();
        desenharVisivel();
    }

    @Override
    public boolean onTouchEvent(MotionEvent e) {
        pinca.onTouchEvent(e);
        gestos.onTouchEvent(e);
        return true;
    }

    @Override
    public void computeScroll() {
        if (inercia.computeScrollOffset()) {
            float x = inercia.getCurrX(), y = inercia.getCurrY();
            mover(x, y);
            if (dx != x && dy != y) {
                inercia.forceFinished(true);
            }
            postInvalidateOnAnimation();
        }
    }

    @Override
    protected void onSizeChanged(int w, int h, int antesW, int antesH) {
        super.onSizeChanged(w, h, antesW, antesH);
        if (desenho == null) {
            return;
        }
        if (ajustado) {
            mover(dx + (w - antesW) / 2f, dy + (h - antesH) / 2f);
        } else {
            verTudo();
        }
    }

    // Desenho em segundo plano

    private void desenharGeral() {
        final Desenho d = desenho;
        final Desenhador des = desenhador;
        executor.execute(new Runnable() {
            @Override
            public void run() {
                float largura = Math.max(1, d.x1 - d.x0), altura = Math.max(1, d.y1 - d.y0);
                float e = LADO_IMAGEM_GERAL / Math.max(largura, altura);
                int w = Math.max(1, Math.round(largura * e)), h = Math.max(1, Math.round(altura * e));
                final Bitmap b = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888);
                b.eraseColor(Color.WHITE);
                des.desenhar(new Canvas(b), e, -d.x0 * e, -d.y0 * e, w, h);
                post(new Runnable() {
                    @Override
                    public void run() {
                        if (desenho == d) {
                            geral = b;
                            invalidate();
                        }
                    }
                });
            }
        });
    }

    /** Só há um desenho em curso; se a posição mudar entretanto, desenha-se outra vez no fim. */
    private void desenharVisivel() {
        if (aDesenhar || desenhador == null || getWidth() == 0 || getHeight() == 0) {
            return;
        }
        aDesenhar = true;
        final Desenhador des = desenhador;
        final int w = getWidth(), h = getHeight();
        final Imagem alvo = reserva != null ? reserva : new Imagem();
        reserva = null;
        alvo.escala = escala;
        alvo.dx = dx;
        alvo.dy = dy;
        executor.execute(new Runnable() {
            @Override
            public void run() {
                if (alvo.bitmap == null || alvo.bitmap.getWidth() != w
                        || alvo.bitmap.getHeight() != h) {
                    alvo.bitmap = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888);
                }
                alvo.bitmap.eraseColor(Color.WHITE);
                des.desenhar(new Canvas(alvo.bitmap), alvo.escala, alvo.dx, alvo.dy, w, h);
                post(new Runnable() {
                    @Override
                    public void run() {
                        pronta(alvo, des);
                    }
                });
            }
        });
    }

    private void pronta(Imagem nova, Desenhador origem) {
        aDesenhar = false;
        if (origem == desenhador) {
            reserva = visivel;
            visivel = nova;
            invalidate();
        }
        boolean atual = origem == desenhador && nova.escala == escala && nova.dx == dx
                && nova.dy == dy && nova.bitmap.getWidth() == getWidth()
                && nova.bitmap.getHeight() == getHeight();
        if (!atual) {
            desenharVisivel();
        }
    }

    @Override
    protected void onDraw(Canvas canvas) {
        canvas.drawColor(Color.WHITE);
        if (desenho == null) {
            return;
        }
        if (geral != null) {
            destino.set(desenho.x0 * escala + dx, desenho.y0 * escala + dy,
                    desenho.x1 * escala + dx, desenho.y1 * escala + dy);
            canvas.drawBitmap(geral, null, destino, suave);
        }
        if (visivel != null) {
            float f = escala / visivel.escala;
            float x = dx - visivel.dx * f, y = dy - visivel.dy * f;
            destino.set(x, y, x + visivel.bitmap.getWidth() * f, y + visivel.bitmap.getHeight() * f);
            canvas.drawBitmap(visivel.bitmap, null, destino, suave);
        }
        if (desenho.escala > 0) {
            barraDeEscala(canvas);
        }
    }

    private void barraDeEscala(Canvas canvas) {
        // Uma unidade do mapa é 0,01 mm no papel.
        double pixeisPorMetro = escala / (desenho.escala * 1e-5);
        double maximo = Math.min(getWidth() * 0.4, 160 * dp) / pixeisPorMetro;
        double metros = Math.pow(10, Math.floor(Math.log10(maximo)));
        metros *= maximo / metros >= 5 ? 5 : maximo / metros >= 2 ? 2 : 1;
        float comprimento = (float) (metros * pixeisPorMetro);
        float x = 16 * dp, y = getHeight() - 16 * dp;

        String rotulo = metros >= 1000 ? Math.round(metros / 1000) + " km"
                : metros >= 1 ? Math.round(metros) + " m" : Math.round(metros * 100) + " cm";
        barra.setTextSize(14 * dp);
        barra.setStyle(Paint.Style.FILL);
        barra.setColor(0xE6FFFFFF);
        float fundo = Math.max(comprimento, barra.measureText(rotulo));
        canvas.drawRoundRect(x - 8 * dp, y - 26 * dp, x + fundo + 8 * dp, y + 8 * dp,
                4 * dp, 4 * dp, barra);
        barra.setColor(Color.BLACK);
        canvas.drawText(rotulo, x, y - 8 * dp, barra);
        canvas.drawRect(x, y - 2 * dp, x + comprimento, y, barra);
        canvas.drawRect(x, y - 6 * dp, x + dp, y, barra);
        canvas.drawRect(x + comprimento - dp, y - 6 * dp, x + comprimento, y, barra);
    }
}
