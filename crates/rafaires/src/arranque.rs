//! Abre a janela, com outro modo de desenho se o primeiro falhar, e diz porquê se nenhum servir.
//!
//! Um controlador da placa gráfica pode falhar sem deixar rasto, ou até fechar o programa. Em Windows, por isso, um
//! primeiro processo tenta cada modo num processo novo, até um deles mostrar a janela, e escreve o que acontece
//! em `rafaires-registo.txt`, junto do programa.

use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Command, ExitCode, Stdio};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::sync::Arc;
use std::time::Duration;

use eframe::{egui_wgpu, wgpu};

/// O que o processo da janela diz quando ela já se vê.
const ABERTA: &str = "aberta";
/// Se a janela não aparecer neste tempo, tenta-se o modo seguinte.
const ESPERA: Duration = Duration::from_secs(40);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Modo {
    DirectX,
    OpenGl,
    /// Direct3D sem placa gráfica: mais lento, mas existe em todos os Windows.
    SemPlaca,
}

impl Modo {
    const TODOS: [Modo; 3] = [Modo::DirectX, Modo::OpenGl, Modo::SemPlaca];

    fn opcao(self) -> &'static str {
        match self {
            Modo::DirectX => "--directx",
            Modo::OpenGl => "--opengl",
            Modo::SemPlaca => "--sem-placa",
        }
    }
}

/// Os modos a tentar: os que a pessoa pediu ou, sem pedido, todos.
fn a_tentar(opcoes: &[OsString]) -> Vec<Modo> {
    let pedidos: Vec<_> = Modo::TODOS.into_iter().filter(|m| opcoes.iter().any(|o| o == m.opcao())).collect();
    if pedidos.is_empty() { Modo::TODOS.to_vec() } else { pedidos }
}

fn registo() -> PathBuf {
    let nome = "rafaires-registo.txt";
    let junto = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join(nome)));
    junto.filter(|p| std::fs::OpenOptions::new().create(true).append(true).open(p).is_ok())
        .unwrap_or_else(|| std::env::temp_dir().join(nome))
}

fn registar(linha: &str) {
    if cfg!(windows) {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(registo()) {
            let _ = write!(f, "{linha}\r\n");
        }
    }
}

/// Abre o programa, com as opções e os ficheiros recebidos.
pub fn abrir(argumentos: Vec<OsString>, janela: impl FnOnce(eframe::NativeOptions, Vec<OsString>) -> eframe::Result) -> ExitCode {
    let (opcoes, ficheiros): (Vec<_>, Vec<_>) = argumentos.into_iter().partition(|a| a.to_string_lossy().starts_with("--"));
    let modos = a_tentar(&opcoes);
    if cfg!(windows) && !opcoes.iter().any(|o| o == "--janela") {
        return vigiar(&modos, &ficheiros);
    }
    let modo = if cfg!(windows) { modos[0] } else { Modo::OpenGl };
    let antes = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        registar(&format!("  falha interna: {p}"));
        antes(p);
    }));
    match janela(opcoes_de_desenho(modo), ficheiros) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            registar(&format!("  erro: {e}"));
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

/// Chamada quando a janela já se desenhou.
pub fn aberta() {
    if cfg!(windows) {
        let _ = writeln!(std::io::stdout(), "{ABERTA}");
    }
}

fn vigiar(modos: &[Modo], ficheiros: &[OsString]) -> ExitCode {
    let _ = std::fs::remove_file(registo());
    registar(&format!("Rafaires {}", env!("CARGO_PKG_VERSION")));
    for &modo in modos {
        registar(&format!("A tentar {}", modo.opcao()));
        match tentar(modo, ficheiros) {
            Ok(()) => {
                registar("  janela aberta");
                return ExitCode::SUCCESS;
            }
            Err(e) => registar(&format!("  não abriu: {e}")),
        }
    }
    rfd::MessageDialog::new().set_level(rfd::MessageLevel::Error).set_title("Rafaires")
        .set_description(format!("Não foi possível abrir a janela do Rafaires.\n\nO motivo está no ficheiro:\n{}", registo().display()))
        .show();
    ExitCode::FAILURE
}

fn tentar(modo: Modo, ficheiros: &[OsString]) -> Result<(), String> {
    let programa = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut processo = Command::new(programa).args(["--janela", modo.opcao()]).args(ficheiros)
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
    let saida = processo.stdout.take().unwrap();
    let (enviar, receber) = channel();
    std::thread::spawn(move || {
        let mut linha = String::new();
        let _ = BufReader::new(saida.take(100)).read_line(&mut linha);
        if linha.trim_end() == ABERTA {
            let _ = enviar.send(());
        }
    });
    match receber.recv_timeout(ESPERA) {
        Ok(()) => Ok(()),
        Err(RecvTimeoutError::Disconnected) => Err(processo.wait().map_or_else(|e| e.to_string(), |s| s.to_string())),
        Err(RecvTimeoutError::Timeout) => {
            let _ = processo.kill();
            let _ = processo.wait();
            Err(format!("sem resposta em {} s", ESPERA.as_secs()))
        }
    }
}

fn opcoes_de_desenho(modo: Modo) -> eframe::NativeOptions {
    let mut o = eframe::NativeOptions::default();
    if modo == Modo::OpenGl {
        o.renderer = eframe::Renderer::Glow;
        return o;
    }
    o.renderer = eframe::Renderer::Wgpu;
    let mut c = egui_wgpu::WgpuSetupCreateNew::without_display_handle();
    // Só Direct3D: a procura de Vulkan carrega extensões de outros programas, que podem falhar.
    c.instance_descriptor.backends = wgpu::Backends::DX12;
    c.native_adapter_selector = Some(Arc::new(move |placas, superficie| escolher(modo, placas, superficie)));
    // Pede só o que o ecrã precisa, dentro do que a placa oferece.
    c.device_descriptor = Arc::new(|placa| {
        let ha = placa.limits();
        wgpu::DeviceDescriptor {
            label: Some("Rafaires"),
            required_limits: wgpu::Limits {
                max_texture_dimension_2d: ha.max_texture_dimension_2d.min(16384),
                ..wgpu::Limits::downlevel_defaults()
            },
            ..Default::default()
        }
    });
    o.wgpu_options.wgpu_setup = c.into();
    o
}

fn escolher(modo: Modo, placas: &[wgpu::Adapter], superficie: Option<&wgpu::Surface<'_>>) -> Result<wgpu::Adapter, String> {
    let ordem = |t: wgpu::DeviceType| match t {
        wgpu::DeviceType::IntegratedGpu => 0,
        wgpu::DeviceType::DiscreteGpu => 1,
        wgpu::DeviceType::Cpu => 3,
        _ => 2,
    };
    let mut servem: Vec<_> = placas.iter().filter(|p| superficie.is_none_or(|s| p.is_surface_supported(s)))
        .filter(|p| (p.get_info().device_type == wgpu::DeviceType::Cpu) == (modo == Modo::SemPlaca)).collect();
    servem.sort_by_key(|p| ordem(p.get_info().device_type));
    let placa = servem.first().ok_or_else(|| format!("nenhuma das {} placas gráficas serve", placas.len()))?;
    let i = placa.get_info();
    registar(&format!("  placa: {} ({:?}, controlador {} {})", i.name, i.device_type, i.driver, i.driver_info));
    Ok((*placa).clone())
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn sem_pedido_tentam_se_todos_os_modos() {
        assert_eq!(a_tentar(&["--janela".into()]), Modo::TODOS);
        assert_eq!(a_tentar(&["--janela".into(), "--opengl".into()]), [Modo::OpenGl]);
    }
}
