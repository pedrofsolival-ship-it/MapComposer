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

use mapcomposer_comum::ajuste::Ajuste;
use mapcomposer_comum::desenho::Janela;
use mapcomposer_comum::omap::Resultado;
use mapcomposer_comum::{leitura, progresso};
pub use mapcomposer_conversor::{canto, ficheiro, Definicoes, Norma, Repasse};
use mapcomposer_conversor::{converter, descobrir, GRAVAR};

/// O que se sabe de um mapa acabado de converter.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Medida {
    pub ppp: f64,
    /// De onde veio a resolução.
    pub origem: String,
    /// Píxeis diferentes da imagem, em percentagem dos que têm desenho; as riscas e os pontos das áreas não contam.
    pub erro: f64,
    pub objetos: usize,
}

fn escrever_zona(z: Option<Janela>) -> String {
    z.map_or("tudo".into(), |z| format!("{},{},{},{}", z.x0, z.y0, z.x1, z.y1))
}

fn ler_definicoes(a: &[String]) -> Option<Definicoes> {
    let [norma, escala, ppp, zona, resto @ ..] = a else { return None };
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
    let n = |t: &String| t.parse::<u32>().ok();
    let mut d = Definicoes { zona, ..Definicoes::novas(norma, escala.parse().ok()?, ppp.parse().ok()?) };
    if let [modo, voltas, zonas, meta, hipoteses, divisoes, resto @ ..] = resto {
        d.rapido = modo == "rapido";
        d.repasse = Repasse { voltas: n(voltas)?, zonas: n(zonas)?, meta: meta.parse().ok()?, hipoteses: n(hipoteses)?, divisoes: n(divisoes)? };
        if let [conteudo, quartos, proporcao, angulo] = resto {
            d.so_curvas = conteudo == "curvas";
            d.ajuste = Ajuste { quartos: quartos.parse().ok()?, proporcao: proporcao.parse().ok()?, angulo: angulo.parse().ok()? };
        } else if !resto.is_empty() {
            return None;
        }
    } else if !resto.is_empty() {
        return None;
    }
    Some(d)
}

fn escrever_definicoes(d: &Definicoes) -> [String; 14] {
    let r = &d.repasse;
    [
        if d.norma == Norma::Sprint { "sprint" } else { "floresta" }.into(), d.escala.to_string(), d.ppp.to_string(), escrever_zona(d.zona),
        if d.rapido { "rapido" } else { "final" }.into(),
        r.voltas.to_string(), r.zonas.to_string(), r.meta.to_string(), r.hipoteses.to_string(), r.divisoes.to_string(),
        if d.so_curvas { "curvas" } else { "tudo" }.into(), d.ajuste.quartos.to_string(), d.ajuste.proporcao.to_string(), d.ajuste.angulo.to_string(),
    ]
}

/// O processo que converte: IMAGEM PASTA NORMA ESCALA PPP ZONA e, se for preciso, MODO os cinco ajustes do ciclo, CONTEUDO e os três ajustes da imagem.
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
        let mut d = ler_definicoes(resto).ok_or("Argumentos inválidos.")?;
        let leitura::Lida { imagem, ppp: escrita, .. } = leitura::abrir(Path::new(imagem))?;
        let imagem = if d.ajuste == Ajuste::default() { imagem } else { d.ajuste.aplicar(&imagem) };
        let (mut origem, mut duvida) = ("indicada", String::new());
        if d.ppp == 0.0 {
            dizer("P\t0\tVer a resolução");
            (d.ppp, origem, duvida) = descobrir(&imagem, escrita, &d)?;
        }
        let (erro, objetos, aviso) = converter(imagem, &d, Path::new(pasta))?;
        dizer(&format!("M\t{}\t{origem}\t{erro:.3}\t{objetos}", d.ppp));
        Ok(Some([duvida, aviso.unwrap_or_default()].join(" ").trim().to_string()))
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
    Medida(Medida),
    Fim(Result<Option<String>, String>),
}

fn ler_novidade(linha: &str) -> Option<Novidade> {
    let (tipo, resto) = linha.trim_end().split_once('\t').unwrap_or((linha.trim_end(), ""));
    match tipo {
        "P" => resto.split_once('\t').and_then(|(p, e)| Some(Novidade::Progresso(p.parse().ok()?, e.into()))),
        "M" => {
            let v: Vec<&str> = resto.split('\t').collect();
            let [ppp, origem, erro, objetos] = v[..] else { return None };
            Some(Novidade::Medida(Medida { ppp: ppp.parse().ok()?, origem: origem.into(), erro: erro.parse().ok()?, objetos: objetos.parse().ok()? }))
        }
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
    medida: Medida,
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
    pub medida: Medida,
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
            .args(escrever_definicoes(&d))
            // Um núcleo fica livre, para a janela responder.
            .env("RAYON_NUM_THREADS", std::thread::available_parallelism().map_or(1, |n| (n.get() - 1).max(1)).to_string())
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000 | 0x4000); // sem consola, e a dar a vez aos outros programas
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
        Ok(EmCurso { processo, novidades, pasta: Some(pasta), medida: Medida::default(), definicoes: d, inicio: Instant::now(), feito: 0.0, etapa: "A começar".into() })
    }

    /// Recebe as novidades; devolve o resultado quando acabar.
    pub fn receber(&mut self) -> Option<Result<Convertida, String>> {
        while let Ok(n) = self.novidades.try_recv() {
            match n {
                Novidade::Progresso(p, etapa) => (self.feito, self.etapa) = (p, etapa),
                Novidade::Medida(m) => {
                    self.definicoes.ppp = m.ppp;
                    self.medida = m;
                }
                Novidade::Fim(Err(e)) => return Some(Err(e)),
                Novidade::Fim(Ok(aviso)) => {
                    let pasta = self.pasta.take()?;
                    return Some(Ok(Convertida { pasta, definicoes: self.definicoes, medida: std::mem::take(&mut self.medida), demorou: self.inicio.elapsed(), aviso }));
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
    use mapcomposer_conversor::{ciclo, com_folga};

    #[test]
    fn as_definicoes_passam_para_o_outro_processo() {
        for zona in [None, Some(Janela { x0: 10, y0: 20, x1: 300, y1: 400 })] {
            let d = Definicoes { rapido: true, repasse: Repasse { voltas: 7, zonas: 90, meta: 0.25, hipoteses: 3, divisoes: 0 }, zona, so_curvas: true,
                ajuste: Ajuste { quartos: 3, proporcao: 1.025, angulo: -1.3 }, ..Definicoes::novas(Norma::Floresta, 7500, 495.3) };
            assert_eq!(ler_definicoes(&escrever_definicoes(&d)[..10]), Some(Definicoes { so_curvas: false, ajuste: Ajuste::default(), ..d }));
            assert_eq!(ler_definicoes(&escrever_definicoes(&d)), Some(d));
            assert_eq!(ler_definicoes(&escrever_definicoes(&d)[..4]), Some(Definicoes { zona, ..Definicoes::novas(Norma::Floresta, 7500, 495.3) }));
        }
        assert_eq!(ler_definicoes(&["sprint".to_string(), "4000".into(), "300".into(), "1,2,3".into()]), None);
    }

    #[test]
    fn sem_mexer_no_repasse_o_ciclo_e_o_do_conversor() {
        for n in Norma::TODAS {
            assert_eq!(ciclo(n).com(&Repasse::da_norma(n).escrever()).unwrap(), ciclo(n));
        }
    }

    #[test]
    fn as_novidades_leem_se_linha_a_linha() {
        assert_eq!(ler_novidade("P\t0.2500\tMedir os símbolos\r\n"), Some(Novidade::Progresso(0.25, "Medir os símbolos".into())));
        assert_eq!(ler_novidade("F\t"), Some(Novidade::Fim(Ok(None))));
        assert_eq!(ler_novidade("E\tcorreu mal"), Some(Novidade::Fim(Err("correu mal".into()))));
        let m = Medida { ppp: 190.5, origem: "do ficheiro".into(), erro: 0.284, objetos: 3499 };
        assert_eq!(ler_novidade("M\t190.5\tdo ficheiro\t0.284\t3499"), Some(Novidade::Medida(m)));
        assert_eq!(ler_novidade("outra coisa"), None);
    }

    #[test]
    fn a_folga_nao_sai_da_imagem() {
        let d = Definicoes { zona: Some(Janela { x0: 10, y0: 100, x1: 500, y1: 390 }), ..Definicoes::novas(Norma::Sprint, 4000, 254.0) };
        let j = com_folga(&d, 510, 1000).unwrap();
        assert_eq!([j.x0, j.y0, j.x1, j.y1], [0, 60, 510, 430]);
        assert_eq!(canto(&d, 510, 1000), [0.0, 60.0]);
    }
}
