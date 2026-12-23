package pt.mapcomposer.visualizador;

import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.database.Cursor;
import android.net.Uri;
import android.os.Bundle;
import android.provider.OpenableColumns;
import android.view.View;
import android.widget.TextView;
import android.widget.Toast;

import java.io.ByteArrayOutputStream;
import java.io.FileNotFoundException;
import java.io.IOException;
import java.io.InputStream;

import pt.mapcomposer.visualizador.desenho.Construtor;
import pt.mapcomposer.visualizador.desenho.Desenho;
import pt.mapcomposer.visualizador.ocd.ErroOcd;
import pt.mapcomposer.visualizador.ocd.LeitorOcd;

/** Ecrã único: abre um ficheiro .ocd e mostra-o. */
public final class Principal extends Activity {

    private static final int PEDIDO_ABRIR = 1;
    private static final String ESTADO_URI = "uri";

    private VistaMapa vista;
    private TextView titulo, subtitulo, mensagem;
    private View inicio, espera, botoesMapa;

    private Uri atual;
    /** Identifica a abertura em curso; as anteriores são ignoradas quando terminam. */
    private int abertura;

    @Override
    protected void onCreate(Bundle estado) {
        super.onCreate(estado);
        setContentView(R.layout.principal);
        vista = (VistaMapa) findViewById(R.id.mapa);
        titulo = (TextView) findViewById(R.id.titulo);
        subtitulo = (TextView) findViewById(R.id.subtitulo);
        mensagem = (TextView) findViewById(R.id.mensagem);
        inicio = findViewById(R.id.inicio);
        espera = findViewById(R.id.espera);
        botoesMapa = findViewById(R.id.botoes_mapa);

        View.OnClickListener cliques = new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                int id = v.getId();
                if (id == R.id.aproximar) {
                    vista.aproximar();
                } else if (id == R.id.afastar) {
                    vista.afastar();
                } else if (id == R.id.ver_tudo) {
                    vista.verTudo();
                } else {
                    escolherFicheiro();
                }
            }
        };
        int[] botoes = {R.id.abrir, R.id.abrir_inicio, R.id.aproximar, R.id.afastar, R.id.ver_tudo};
        for (int id : botoes) {
            findViewById(id).setOnClickListener(cliques);
        }

        Uri uri = estado != null ? (Uri) estado.getParcelable(ESTADO_URI) : uriDe(getIntent());
        if (uri != null) {
            abrir(uri);
        }
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        Uri uri = uriDe(intent);
        if (uri != null) {
            abrir(uri);
        }
    }

    @Override
    protected void onSaveInstanceState(Bundle estado) {
        super.onSaveInstanceState(estado);
        estado.putParcelable(ESTADO_URI, atual);
    }

    @Override
    protected void onDestroy() {
        abertura++;
        vista.terminar();
        super.onDestroy();
    }

    private static Uri uriDe(Intent intent) {
        if (intent == null) {
            return null;
        }
        return Intent.ACTION_SEND.equals(intent.getAction())
                ? (Uri) intent.getParcelableExtra(Intent.EXTRA_STREAM) : intent.getData();
    }

    private void escolherFicheiro() {
        // O Android não conhece o tipo .ocd: tem de se permitir escolher qualquer ficheiro.
        Intent pedido = new Intent(Intent.ACTION_OPEN_DOCUMENT)
                .addCategory(Intent.CATEGORY_OPENABLE).setType("*/*");
        try {
            startActivityForResult(pedido, PEDIDO_ABRIR);
        } catch (ActivityNotFoundException e) {
            Toast.makeText(this, R.string.sem_seletor, Toast.LENGTH_LONG).show();
        }
    }

    @Override
    protected void onActivityResult(int pedido, int resultado, Intent dados) {
        super.onActivityResult(pedido, resultado, dados);
        if (pedido == PEDIDO_ABRIR && resultado == RESULT_OK && dados != null
                && dados.getData() != null) {
            abrir(dados.getData());
        }
    }

    private void abrir(final Uri uri) {
        final int esta = ++abertura;
        espera.setVisibility(View.VISIBLE);
        inicio.setVisibility(View.GONE);
        new Thread("abrir-mapa") {
            @Override
            public void run() {
                Desenho desenho = null;
                String nome = null, erro = null;
                try {
                    nome = nomeDe(uri);
                    desenho = Construtor.construir(LeitorOcd.ler(ler(uri)));
                    if (desenho.vazio()) {
                        desenho = null;
                        erro = getString(R.string.erro_vazio);
                    }
                } catch (ErroOcd e) {
                    erro = descrever(e);
                } catch (IOException | SecurityException e) {
                    erro = getString(R.string.erro_leitura);
                } catch (OutOfMemoryError e) {
                    erro = getString(R.string.erro_memoria);
                } catch (RuntimeException e) {
                    erro = getString(R.string.erro_danificado);
                }
                final Desenho d = desenho;
                final String n = nome, m = erro;
                runOnUiThread(new Runnable() {
                    @Override
                    public void run() {
                        if (esta == abertura) {
                            mostrar(uri, n, d, m);
                        }
                    }
                });
            }
        }.start();
    }

    private void mostrar(Uri uri, String nome, Desenho d, String erro) {
        espera.setVisibility(View.GONE);
        atual = d == null ? null : uri;
        vista.mostrar(d);
        boolean aberto = d != null;
        inicio.setVisibility(aberto ? View.GONE : View.VISIBLE);
        botoesMapa.setVisibility(aberto ? View.VISIBLE : View.GONE);
        subtitulo.setVisibility(aberto && d.escala > 0 ? View.VISIBLE : View.GONE);
        if (!aberto) {
            titulo.setText(R.string.app_nome);
            mensagem.setText(nome == null ? erro : nome + "\n\n" + erro);
            return;
        }
        titulo.setText(nome == null ? getString(R.string.mapa) : nome);
        subtitulo.setText(getString(R.string.escala, Math.round(d.escala)));
        if (d.omitidos > 0) {
            Toast.makeText(this, getResources().getQuantityString(R.plurals.omitidos, d.omitidos,
                    d.omitidos), Toast.LENGTH_LONG).show();
        } else if (d.mapasDeFundo > 0) {
            Toast.makeText(this, R.string.mapas_de_fundo, Toast.LENGTH_LONG).show();
        }
    }

    private String descrever(ErroOcd e) {
        switch (e.motivo) {
            case NAO_E_OCD:
                return getString(R.string.erro_nao_e_ocd);
            case VERSAO_NAO_SUPORTADA:
                return getString(R.string.erro_versao, e.versao);
            default:
                return getString(R.string.erro_danificado);
        }
    }

    private byte[] ler(Uri uri) throws IOException {
        try (InputStream entrada = getContentResolver().openInputStream(uri)) {
            if (entrada == null) {
                throw new FileNotFoundException();
            }
            ByteArrayOutputStream dados = new ByteArrayOutputStream();
            byte[] bloco = new byte[1 << 16];
            for (int n = entrada.read(bloco); n >= 0; n = entrada.read(bloco)) {
                dados.write(bloco, 0, n);
            }
            return dados.toByteArray();
        }
    }

    private String nomeDe(Uri uri) {
        if ("content".equals(uri.getScheme())) {
            try (Cursor c = getContentResolver().query(uri,
                    new String[] {OpenableColumns.DISPLAY_NAME}, null, null, null)) {
                if (c != null && c.moveToFirst() && c.getString(0) != null) {
                    return c.getString(0);
                }
            } catch (RuntimeException e) {
                // Há fornecedores de ficheiros que não indicam o nome; não impede a abertura.
            }
        }
        return uri.getLastPathSegment();
    }
}
