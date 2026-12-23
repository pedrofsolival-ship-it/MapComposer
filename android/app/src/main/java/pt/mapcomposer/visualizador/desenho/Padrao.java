package pt.mapcomposer.visualizador.desenho;

import java.util.ArrayList;
import java.util.List;

import pt.mapcomposer.visualizador.ocd.MapaOcd.Simbolo;

/**
 * Distribui traços, intervalos e símbolos ao longo de uma linha.
 *
 * Cada troço entre cantos tem a forma: extremo, intervalo, (principal, intervalo) × n, extremo.
 * As medidas são ajustadas por igual para o padrão caber um número inteiro de vezes.
 */
final class Padrao {

    /** Pares (início, fim) dos traços; traços seguidos vêm unidos. */
    final List<float[]> tracos = new ArrayList<>();
    final List<Float> primarios = new ArrayList<>();
    final List<Float> secundarios = new ArrayList<>();

    static Padrao de(Linha l, Simbolo s) {
        Padrao p = new Padrao();
        boolean tracejada = s.intervalo > 0 || s.intervaloSec > 0;
        float inicio = 0;
        for (int i = 1; i < l.n; i++) {
            if (i == l.n - 1 || l.quebraPadrao(i, tracejada)) {
                p.troco(s, inicio, l.dist[i]);
                inicio = l.dist[i];
            }
        }
        return p;
    }

    /** Traços iguais separados por intervalos, começando e acabando em traço. */
    static Padrao simples(float comprimento, float traco, float intervalo) {
        Padrao p = new Padrao();
        if (traco <= 0 || intervalo <= 0) {
            p.traco(0, comprimento);
            return p;
        }
        int n = Math.max(1, Math.round((comprimento + intervalo) / (traco + intervalo)));
        float f = comprimento / (n * traco + (n - 1) * intervalo);
        for (int i = 0; i < n; i++) {
            float d = i * (traco + intervalo) * f;
            p.traco(d, d + traco * f);
        }
        return p;
    }

    private void troco(Simbolo s, float de, float ate) {
        float total = ate - de;
        float principal = s.compPrincipal, extremo = s.compExtremo;
        float intervalo = Math.max(0, s.intervalo);
        float passo = principal + intervalo;
        if (principal <= 0) {
            traco(de, ate);
            primarios.add((de + ate) / 2);
            return;
        }
        float fixo = 2 * extremo + intervalo;
        int n = Math.max(0, Math.round((total - fixo) / passo));
        // minSimbolos = -1 permite que as linhas curtas fiquem sem símbolos.
        n = Math.max(n, Math.min(s.minSimbolos, 1000));
        if (total < fixo / 2 || total < fixo && s.minSimbolos < 0) {
            traco(de, ate);
            return;
        }
        float f = total / (fixo + n * passo);
        float d = de;
        tracoDividido(d, d += extremo * f, s.intervaloExtremo * f);
        primarios.add(d + intervalo * f / 2);
        d += intervalo * f;
        for (int i = 0; i < n; i++) {
            float fim = d + principal * f;
            tracoDividido(d, fim, s.intervaloSec * f);
            secundarios.add((d + fim) / 2);
            primarios.add(fim + intervalo * f / 2);
            d = fim + intervalo * f;
        }
        tracoDividido(d, ate, s.intervaloExtremo * f);
    }

    private void tracoDividido(float de, float ate, float intervaloMeio) {
        float meio = (de + ate) / 2;
        if (intervaloMeio > 0 && intervaloMeio < ate - de) {
            traco(de, meio - intervaloMeio / 2);
            traco(meio + intervaloMeio / 2, ate);
        } else {
            traco(de, ate);
        }
    }

    private void traco(float de, float ate) {
        if (ate <= de) {
            return;
        }
        float[] ultimo = tracos.isEmpty() ? null : tracos.get(tracos.size() - 1);
        if (ultimo != null && de - ultimo[1] < 0.01f) {
            ultimo[1] = ate;
        } else {
            tracos.add(new float[] {de, ate});
        }
    }
}
