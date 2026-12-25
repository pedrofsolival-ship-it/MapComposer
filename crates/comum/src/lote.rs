//! Converter de seguida as imagens de uma pasta: o que falta, onde fica cada mapa e o resumo de todos.
//!
//! O trabalho pode ser interrompido e retomado. Só conta como convertido o mapa que ficou inteiro na pasta dos resultados.

use std::fs;
use std::path::{Path, PathBuf};

use crate::omap::Resultado;

const CONVERTIDOS: &str = "convertidos";
const DETALHES: &str = "detalhes";
const TITULOS: &str = "\u{feff}Mapa;Modo;Resolução (ppp);Erro (%);Objetos;Tempo (min);Nota\r\n";

/// O que se conta de um mapa no resumo.
#[derive(Clone, Debug, Default)]
pub struct Linha {
    /// A resolução e de onde veio.
    pub ppp: String,
    pub minutos: f64,
    /// O erro em percentagem e o número de objetos; nada, se a imagem não foi convertida.
    pub feito: Option<(String, String)>,
    pub nota: String,
}

impl Linha {
    /// Colunas separadas e vírgulas decimais, como o Excel em português as lê.
    fn escrita(&self, nome: &str, modo: &str) -> String {
        let (erro, objetos) = self.feito.clone().unwrap_or_default();
        let minutos = if self.feito.is_some() { format!("{:.1}", self.minutos).replace('.', ",") } else { String::new() };
        let campos = [nome.into(), modo.into(), self.ppp.replace('.', ","), erro.replace('.', ","), objetos, minutos, self.nota.clone()];
        campos.map(|c| format!("\"{}\"", c.replace('"', "\"\"").replace(['\r', '\n'], " "))).join(";")
    }
}

/// Um mapa de que o resumo já fala, com a linha tal como lá está.
#[derive(Clone, Debug)]
pub struct Anterior {
    nome: String,
    modo: String,
    pub erro: String,
    pub objetos: String,
    texto: String,
}

/// As linhas dos mapas convertidos. As das falhas não interessam: esses mapas repetem-se.
fn ler_resumo(texto: &str) -> Vec<Anterior> {
    texto.lines().skip(1).filter_map(|l| {
        let campos: Vec<&str> = l.strip_prefix('"')?.split("\";\"").collect();
        let [nome, modo, _, erro, objetos, ..] = campos[..] else { return None };
        (!erro.is_empty()).then(|| Anterior { nome: nome.replace("\"\"", "\""), modo: modo.into(), erro: erro.into(), objetos: objetos.into(), texto: l.into() })
    }).collect()
}

/// Um mapa convertido no modo final não se repete no rápido.
fn serve(anterior: &str, modo: &str) -> bool {
    anterior == modo || anterior == modo.replacen("rapido", "final", 1)
}

pub struct Mapa {
    pub imagem: PathBuf,
    pub nome: String,
    /// O que o resumo já dizia dele.
    pub anterior: Option<Anterior>,
    pub ja_feito: bool,
    /// A linha do resumo, depois de tratado.
    linha: Option<String>,
}

pub struct Lote {
    pub mapas: Vec<Mapa>,
    pub saida: PathBuf,
    detalhes: PathBuf,
    modo: String,
}

impl Lote {
    /// Prepara a pasta dos resultados e vê o que falta. `modo` começa por rapido ou final; o resto distingue conversões
    /// que não se substituem umas às outras.
    pub fn abrir(pasta: &Path, saida: Option<&Path>, modo: &str, repetir: bool) -> Resultado<Lote> {
        let imagens = imagens(pasta)?;
        if imagens.is_empty() {
            return Err(format!("Não há imagens PNG ou JPEG em {}.", pasta.display()));
        }
        let saida = saida.map_or_else(|| pasta.join(CONVERTIDOS), Path::to_path_buf);
        let detalhes = saida.join(DETALHES);
        fs::create_dir_all(&detalhes).map_err(|e| format!("{}: {e}", detalhes.display()))?;
        let antes = ler_resumo(&fs::read_to_string(saida.join("resumo.csv")).unwrap_or_default());
        let mapas = imagens.iter().map(|imagem| {
            let nome = nome_do_mapa(imagem, &imagens);
            let anterior = antes.iter().find(|a| a.nome == nome).cloned();
            let ja_feito = !repetir && mais_novo(&saida.join(format!("{nome}.ocd")), imagem) && anterior.as_ref().is_none_or(|a| serve(&a.modo, modo));
            Mapa { imagem: imagem.clone(), nome, anterior, ja_feito, linha: None }
        }).collect();
        Ok(Lote { mapas, saida, detalhes, modo: modo.into() })
    }

    /// Onde fica o mapa de uma imagem.
    pub fn ocad(&self, n: usize) -> PathBuf {
        self.saida.join(format!("{}.ocd", self.mapas[n].nome))
    }

    /// Onde fica o resto do que se sabe de um mapa.
    pub fn detalhe(&self, n: usize, extensao: &str) -> PathBuf {
        self.detalhes.join(format!("{}.{extensao}", self.mapas[n].nome))
    }

    /// Põe na pasta dos resultados um mapa já inteiro. O anterior guarda-se: pode ter sido emendado à mão no OCAD.
    pub fn guardar(&self, n: usize, inteiro: &Path) -> Resultado<()> {
        let ocad = self.ocad(n);
        let erro = |e: std::io::Error| format!("{}: {e} (está aberto no OCAD?)", ocad.display());
        // Copia-se primeiro para o lado: um ficheiro a meio passava por mapa já convertido.
        let ao_lado = self.detalhe(n, "ocd");
        if inteiro != ao_lado {
            fs::copy(inteiro, &ao_lado).map_err(erro)?;
        }
        if ocad.exists() {
            let livre = (1..).map(|k| self.detalhe(n, &format!("anterior-{k}.ocd"))).find(|f| !f.exists()).unwrap_or_default();
            fs::rename(&ocad, &livre).map_err(erro)?;
        }
        fs::rename(&ao_lado, &ocad).map_err(erro)
    }

    /// Junta um mapa ao resumo e grava-o, para o haver mesmo que se interrompa.
    pub fn acabar(&mut self, n: usize, linha: &Linha) -> Resultado<()> {
        self.mapas[n].linha = Some(linha.escrita(&self.mapas[n].nome, &self.modo));
        self.gravar_resumo()
    }

    pub fn gravar_resumo(&self) -> Resultado<()> {
        let linhas = self.mapas.iter().filter_map(|m| match (&m.linha, &m.anterior) {
            (Some(l), _) => Some(l.clone()),
            (None, Some(a)) => Some(a.texto.clone()),
            (None, None) => m.ja_feito.then(|| Linha { nota: "já estava convertida".into(), ..Linha::default() }.escrita(&m.nome, "")),
        });
        let texto = TITULOS.to_string() + &linhas.map(|l| l + "\r\n").collect::<String>();
        let caminho = self.saida.join("resumo.csv");
        fs::write(&caminho, texto).map_err(|e| format!("{}: {e} (está aberto noutro programa?)", caminho.display()))
    }
}

fn imagens(pasta: &Path) -> Resultado<Vec<PathBuf>> {
    let lidas = fs::read_dir(pasta).map_err(|e| format!("Não foi possível abrir a pasta {}: {e}", pasta.display()))?;
    let mut saida: Vec<PathBuf> = lidas.filter_map(|f| Some(f.ok()?.path())).filter(|f| {
        f.is_file() && f.extension().is_some_and(|e| ["png", "jpg", "jpeg"].iter().any(|x| e.eq_ignore_ascii_case(x)))
    }).collect();
    saida.sort();
    Ok(saida)
}

/// O nome da imagem sem a extensão, a não ser que haja outra só com a extensão diferente.
fn nome_do_mapa(imagem: &Path, todas: &[PathBuf]) -> String {
    let nome = |f: &Path| f.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    if todas.iter().filter(|f| nome(f).eq_ignore_ascii_case(&nome(imagem))).count() > 1 {
        return imagem.file_name().unwrap_or_default().to_string_lossy().replace('.', "-");
    }
    nome(imagem)
}

fn mais_novo(ocad: &Path, imagem: &Path) -> bool {
    let quando = |f: &Path| fs::metadata(f).and_then(|m| m.modified()).ok();
    matches!((quando(imagem), quando(ocad)), (Some(i), Some(o)) if o >= i)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn duas_imagens_com_o_mesmo_nome_dao_dois_mapas() {
        let todas = ["a/mapa.png", "a/mapa.JPG", "a/outro.png"].map(PathBuf::from);
        assert_eq!(todas.each_ref().map(|f| nome_do_mapa(f, &todas)), ["mapa-png", "mapa-JPG", "outro"]);
    }

    #[test]
    fn o_modo_final_serve_para_o_rapido_da_mesma_norma() {
        assert!(serve("final", "rapido") && serve("rapido", "rapido") && !serve("rapido", "final"));
        assert!(serve("final, floresta 1:10000", "rapido, floresta 1:10000") && !serve("final", "rapido, floresta 1:10000"));
    }

    #[test]
    fn uma_pasta_interrompida_retoma_se_sem_perder_nada() {
        let pasta = std::env::temp_dir().join(format!("lote-{}", std::process::id()));
        fs::create_dir_all(&pasta).unwrap();
        ["a \"b\".png", "c.png", "nota.txt"].iter().for_each(|f| fs::write(pasta.join(f), "x").unwrap());
        let feita = Linha { ppp: "300.0 (indicada)".into(), minutos: 1.62, feito: Some(("0.363".into(), "973".into())), nota: String::new() };
        let mut l = Lote::abrir(&pasta, None, "rapido", false).unwrap();
        assert_eq!(l.mapas.iter().map(|m| (m.nome.as_str(), m.ja_feito)).collect::<Vec<_>>(), [("a \"b\"", false), ("c", false)]);
        let novo = pasta.join("novo.ocd");
        fs::write(&novo, "1").unwrap();
        l.guardar(0, &novo).unwrap();
        l.acabar(0, &feita).unwrap();
        l.acabar(1, &Linha { nota: "não abre".into(), ..Linha::default() }).unwrap();
        // A que falhou repete-se; a outra fica como estava.
        let l = Lote::abrir(&pasta, None, "rapido", false).unwrap();
        assert!(l.mapas[0].ja_feito && !l.mapas[1].ja_feito);
        assert_eq!(l.mapas[0].anterior.as_ref().map(|a| (a.erro.as_str(), a.objetos.as_str())), Some(("0,363", "973")));
        l.gravar_resumo().unwrap();
        let resumo = fs::read_to_string(l.saida.join("resumo.csv")).unwrap();
        assert!(resumo.contains("\"a \"\"b\"\"\";\"rapido\";\"300,0 (indicada)\";\"0,363\";\"973\";\"1,6\"") && !resumo.contains("não abre"), "{resumo}");
        // Noutro modo faz-se de novo, e o mapa antigo guarda-se.
        let l = Lote::abrir(&pasta, None, "final", false).unwrap();
        assert!(!l.mapas[0].ja_feito);
        fs::write(&novo, "2").unwrap();
        l.guardar(0, &novo).unwrap();
        assert_eq!((fs::read(l.ocad(0)).unwrap(), fs::read(l.detalhe(0, "anterior-1.ocd")).unwrap()), (b"2".to_vec(), b"1".to_vec()));
        fs::remove_dir_all(pasta).unwrap();
    }
}
