package pt.mapcomposer.visualizador.ocd;

import java.io.IOException;

/** O ficheiro não pode ser mostrado. */
public final class ErroOcd extends IOException {

    public enum Motivo { NAO_E_OCD, VERSAO_NAO_SUPORTADA, DANIFICADO }

    public final Motivo motivo;
    public final int versao;

    ErroOcd(Motivo motivo, int versao) {
        super(motivo + " (versão " + versao + ")");
        this.motivo = motivo;
        this.versao = versao;
    }
}
