//! Converte a imagem num processo à parte.
//!
//! O programa volta a abrir-se a si próprio, sem janela, com `--converter`. Assim a conversão pode ser cancelada
//! a qualquer momento, e uma falha dela não fecha a janela. O processo escreve uma linha por novidade.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use mapcomposer_comum::desenho::Janela;
use mapcomposer_comum::geometria::Caixa;
use mapcomposer_comum::mapa::Imagem;
use mapcomposer_comum::omap::{Ficheiro, Resultado};
use mapcomposer_comum::{ocd, progresso, recorte};

const SPRINT: &[u8] = include_bytes!("../simbolos/issprom-2019-4000.omap");
const FLORESTA: &[u8] = include_bytes!("../simbolos/isom-2017-2-15000.omap");
/// O que se lê a mais à volta da zona, em milímetros do mapa: um objeto cortado pela margem lê-se mal.
const FOLGA: f64 = 4.0;
/// Parte da conversão que fica para gravar o resultado.
const GRAVAR: f64 = 0.02;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Norma {
    Sprint,
    Floresta,
}

impl Norma {
    pub const TODAS: [Norma; 2] = [Norma::Sprint, Norma::Floresta];

    pub fn nome(self) -> &'static str {
        match self {
            Norma::Sprint => "Sprint (ISSprOM 2019)",
            Norma::Floresta => "Floresta (ISOM 2017-2)",
        }
    }

    pub fn escalas(self) -> &'static [u32] {
        match self {
            Norma::Sprint => &[4000],
            Norma::Floresta => &[15000, 10000, 7500, 5000, 4000],
        }
    }
}

/// O que se converte.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Definicoes {
    pub norma: Norma,
    pub escala: u32,
    pub ppp: f64,
    /// Em píxeis da imagem; sem zona, converte-se a imagem inteira.
    pub zona: Option<Janela>,
}

/// O que fica na pasta de uma conversão.
pub fn ficheiro(pasta: &Path, extensao: &str) -> PathBuf {
    pasta.join(format!("mapa.{extensao}"))
}

/// O canto da imagem de onde contam as coordenadas do mapa convertido.
pub fn canto(d: &Definicoes, largura: usize, altura: usize) -> [f64; 2] {
    com_folga(d, largura, altura).map_or([0.0; 2], |j| [j.x0 as f64, j.y0 as f64])
}

fn com_folga(d: &Definicoes, largura: usize, altura: usize) -> Option<Janela> {
    let folga = (FOLGA / 25.4 * d.ppp).ceil() as i32;
    d.zona.map(|z| Janela {
        x0: (z.x0 - folga).max(0), y0: (z.y0 - folga).max(0),
        x1: (z.x1 + folga).min(largura as i32), y1: (z.y1 + folga).min(altura as i32),
    })
}

/// Converte a imagem e grava o mapa em .omap e em .ocd. Devolve um aviso, se houver algum a dar.
fn converter(imagem: Imagem, d: &Definicoes, pasta: &Path) -> Resultado<Option<String>> {
    let (largura, altura) = (imagem.largura, imagem.altura);
    let lida = com_folga(d, largura, altura);
    let imagem = match lida {
        Some(j) => imagem.recortar(j),
        None => imagem,
    };
    // Os objetos contam do centro do primeiro píxel da parte lida.
    let caixa = lida.zip(d.zona).map(|(j, z)| {
        Caixa([z.x0 - j.x0, z.y0 - j.y0, z.x1 - j.x0, z.y1 - j.y0].map(|v| v as f64 - 0.5))
    });
    let simbolos = pasta.join("simbolos.omap");
    let erro = |e: std::io::Error| format!("Não foi possível escrever na pasta temporária: {e}");
    std::fs::write(&simbolos, if d.norma == Norma::Sprint { SPRINT } else { FLORESTA }).map_err(erro)?;
    let (omap, ocad) = (ficheiro(pasta, "omap"), ficheiro(pasta, "ocd"));
    let nada = || "Não se reconheceu nenhum símbolo. Confirme a norma, a escala e a resolução.".to_string();
    match d.norma {
        Norma::Sprint => {
            let mut f = Ficheiro::abrir(&simbolos)?;
            let mut objetos = mapcomposer_issprom::passos::converter(imagem, d.ppp, &mut f)?;
            progresso::etapa("Gravar o mapa", 1.0 - GRAVAR, 1.0);
            if let Some(c) = caixa {
                objetos = recorte::recortar(objetos, &c);
            }
            if objetos.is_empty() {
                return Err(nada());
            }
            f.gravar(&omap, &objetos, d.ppp)?;
            f.gravar(&ocad, &objetos, d.ppp)?;
            Ok(None)
        }
        Norma::Floresta => {
            use mapcomposer_isom as isom;
            let meio = [imagem.largura as f64 / 2.0, imagem.altura as f64 / 2.0];
            let i = isom::imagem::Grelha { w: imagem.largura, h: imagem.altura, v: imagem.rgb };
            let mut c = isom::converter_imagem(&i, &simbolos, d.ppp, d.escala as f64, isom::PASSOS, &omap)?;
            progresso::etapa("Gravar o mapa", 1.0 - GRAVAR, 1.0);
            if let Some(caixa) = &caixa {
                c.recortar(caixa);
            }
            if c.objetos.is_empty() {
                return Err(nada());
            }
            let raiz = c.modelo.preencher(&c.objetos)?;
            isom::omap::gravar(&raiz, &omap)?;
            let certa = c.modelo.para_ocad(&c.objetos, meio, false)?;
            ocd::gravar(certa.as_ref().unwrap_or(&raiz), &ocad)?;
            Ok(certa.is_none().then(|| "No ficheiro .ocd, as riscas e os pontos das áreas podem ficar um pouco deslocados.".into()))
        }
    }
}

fn escrever_zona(z: Option<Janela>) -> String {
    z.map_or("tudo".into(), |z| format!("{},{},{},{}", z.x0, z.y0, z.x1, z.y1))
}

fn ler_definicoes(a: &[String]) -> Option<Definicoes> {
    let [norma, escala, ppp, zona] = a else { return None };
    let zona = match zona.as_str() {
        "tudo" => None,
        z => {
            let v: Vec<i32> = z.split(',').map(|v| v.parse().ok()).collect::<Option<_>>()?;
            let [x0, y0, x1, y1] = v[..] else { return None };
            Some(Janela { x0, y0, x1, y1 })
        }
    };
    let norma = match norma.as_str() {
        "sprint" => Norma::Sprint,
        "floresta" => Norma::Floresta,
        _ => return None,
    };
    Some(Definicoes { norma, escala: escala.parse().ok()?, ppp: ppp.parse().ok()?, zona })
}

/// O processo que converte: IMAGEM PASTA NORMA ESCALA PPP ZONA.
pub fn processo(argumentos: Vec<String>) -> std::process::ExitCode {
    // Se a janela se fechar, a entrada acaba e o processo também.
    std::thread::spawn(|| {
        let _ = std::io::stdin().read_to_end(&mut Vec::new());
        std::process::exit(2);
    });
    std::panic::set_hook(Box::new(|_| {}));
    let ultima = Mutex::new((-1.0, String::new()));
    progresso::ouvir(move |feito, etapa| {
        let feito = feito * if etapa == "Gravar o mapa" { 1.0 } else { 1.0 - GRAVAR };
        let mut u = ultima.lock().unwrap();
        if feito >= u.0 + 0.002 || etapa != u.1 {
            *u = (feito, etapa.to_string());
            dizer(&format!("P\t{feito:.4}\t{etapa}"));
        }
    });
    let fazer = || -> Resultado<Option<String>> {
        let [imagem, pasta, resto @ ..] = &argumentos[..] else { return Err("Faltam argumentos.".into()) };
        let d = ler_definicoes(resto).ok_or("Argumentos inválidos.")?;
        converter(crate::abrir::ler_imagem(Path::new(imagem))?.0, &d, Path::new(pasta))
    };
    let fim = std::panic::catch_unwind(std::panic::AssertUnwindSafe(fazer))
        .unwrap_or_else(|_| Err("O conversor encontrou uma falha interna nesta imagem. Experimente outra zona.".into()));
    match fim {
        Ok(aviso) => dizer(&format!("F\t{}", aviso.unwrap_or_default())),
        Err(e) => dizer(&format!("E\t{}", e.replace('\n', " "))),
    }
    std::process::ExitCode::SUCCESS
}

fn dizer(linha: &str) {
    let mut s = std::io::stdout().lock();
    let _ = writeln!(s, "{linha}").and_then(|_| s.flush());
}

#[derive(Debug, PartialEq)]
enum Novidade {
    Progresso(f64, String),
    Fim(Result<Option<String>, String>),
}

fn ler_novidade(linha: &str) -> Option<Novidade> {
    let (tipo, resto) = linha.trim_end().split_once('\t').unwrap_or((linha.trim_end(), ""));
    match tipo {
        "P" => resto.split_once('\t').and_then(|(p, e)| Some(Novidade::Progresso(p.parse().ok()?, e.into()))),
        "F" => Some(Novidade::Fim(Ok(Some(resto.to_string()).filter(|r| !r.is_empty())))),
        "E" => Some(Novidade::Fim(Err(resto.into()))),
        _ => None,
    }
}

/// Pasta temporária de uma conversão, que desaparece com ela.
#[derive(Debug)]
pub struct Pasta(pub PathBuf);

impl Pasta {
    fn nova() -> std::io::Result<Self> {
        static N: AtomicU32 = AtomicU32::new(0);
        let p = std::env::temp_dir().join(format!("rafaires-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&p)?;
        Ok(Pasta(p))
    }
}

impl Drop for Pasta {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Uma conversão em curso.
pub struct EmCurso {
    processo: Child,
    novidades: Receiver<Novidade>,
    pasta: Option<Pasta>,
    pub definicoes: Definicoes,
    pub inicio: Instant,
    pub feito: f64,
    pub etapa: String,
}

/// Uma conversão acabada.
#[derive(Debug)]
pub struct Convertida {
    pub pasta: Pasta,
    pub definicoes: Definicoes,
    pub demorou: Duration,
    pub aviso: Option<String>,
}

impl EmCurso {
    /// `avisar` é chamada quando há novidades.
    pub fn comecar(imagem: &Path, definicoes: Definicoes, avisar: impl Fn() + Send + 'static) -> Resultado<Self> {
        let programa = std::env::current_exe().map_err(|e| format!("Não foi possível começar a conversão: {e}"))?;
        Self::comecar_com(&programa, imagem, definicoes, avisar)
    }

    pub fn comecar_com(programa: &Path, imagem: &Path, d: Definicoes, avisar: impl Fn() + Send + 'static) -> Resultado<Self> {
        let erro = |e: std::io::Error| format!("Não foi possível começar a conversão: {e}");
        let pasta = Pasta::nova().map_err(erro)?;
        let mut c = Command::new(programa);
        c.arg("--converter").arg(imagem).arg(&pasta.0)
            .args([if d.norma == Norma::Sprint { "sprint" } else { "floresta" }, &d.escala.to_string(), &d.ppp.to_string(), &escrever_zona(d.zona)])
            // Um núcleo fica livre, para a janela responder.
            .env("RAYON_NUM_THREADS", std::thread::available_parallelism().map_or(1, |n| (n.get() - 1).max(1)).to_string())
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000); // sem consola
        let mut processo = c.spawn().map_err(erro)?;
        let saida = processo.stdout.take().unwrap();
        let (enviar, novidades) = channel();
        std::thread::spawn(move || {
            let mut acabou = false;
            for linha in BufReader::new(saida).lines().map_while(Result::ok) {
                if let Some(n) = ler_novidade(&linha) {
                    acabou |= matches!(n, Novidade::Fim(_));
                    let _ = enviar.send(n);
                    avisar();
                }
            }
            if !acabou {
                let _ = enviar.send(Novidade::Fim(Err("A conversão parou sem acabar. Pode faltar memória para uma imagem tão grande: experimente uma zona mais pequena.".into())));
                avisar();
            }
        });
        Ok(EmCurso { processo, novidades, pasta: Some(pasta), definicoes: d, inicio: Instant::now(), feito: 0.0, etapa: "A começar".into() })
    }

    /// Recebe as novidades; devolve o resultado quando acabar.
    pub fn receber(&mut self) -> Option<Result<Convertida, String>> {
        while let Ok(n) = self.novidades.try_recv() {
            match n {
                Novidade::Progresso(p, etapa) => (self.feito, self.etapa) = (p, etapa),
                Novidade::Fim(Err(e)) => return Some(Err(e)),
                Novidade::Fim(Ok(aviso)) => {
                    let pasta = self.pasta.take()?;
                    return Some(Ok(Convertida { pasta, definicoes: self.definicoes, demorou: self.inicio.elapsed(), aviso }));
                }
            }
        }
        None
    }
}

impl Drop for EmCurso {
    fn drop(&mut self) {
        let _ = self.processo.kill();
        let _ = self.processo.wait();
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn as_definicoes_passam_para_o_outro_processo() {
        for zona in [None, Some(Janela { x0: 10, y0: 20, x1: 300, y1: 400 })] {
            let a = ["floresta".to_string(), "7500".into(), "495.3".into(), escrever_zona(zona)];
            assert_eq!(ler_definicoes(&a), Some(Definicoes { norma: Norma::Floresta, escala: 7500, ppp: 495.3, zona }));
        }
        assert_eq!(ler_definicoes(&["sprint".to_string(), "4000".into(), "300".into(), "1,2,3".into()]), None);
    }

    #[test]
    fn as_novidades_leem_se_linha_a_linha() {
        assert_eq!(ler_novidade("P\t0.2500\tMedir os símbolos\r\n"), Some(Novidade::Progresso(0.25, "Medir os símbolos".into())));
        assert_eq!(ler_novidade("F\t"), Some(Novidade::Fim(Ok(None))));
        assert_eq!(ler_novidade("E\tcorreu mal"), Some(Novidade::Fim(Err("correu mal".into()))));
        assert_eq!(ler_novidade("outra coisa"), None);
    }

    #[test]
    fn a_folga_nao_sai_da_imagem() {
        let d = Definicoes { norma: Norma::Sprint, escala: 4000, ppp: 254.0, zona: Some(Janela { x0: 10, y0: 100, x1: 500, y1: 390 }) };
        let j = com_folga(&d, 510, 1000).unwrap();
        assert_eq!([j.x0, j.y0, j.x1, j.y1], [0, 60, 510, 430]);
        assert_eq!(canto(&d, 510, 1000), [0.0, 60.0]);
    }
}
