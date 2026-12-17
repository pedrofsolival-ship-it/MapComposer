//! Núcleo do MapComposer, sem interface: o projeto, com os mapas (imagens) carregados e os processos (as fases da
//! conversão de uma imagem num mapa OCAD).
//!
//! Nesta fase os processos são apenas marcadores, sem lógica: a vetorização fica para um crate próprio.

use std::path::PathBuf;

/// Um mapa (imagem raster) carregado no projeto.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapaEntrada {
    /// Nome mostrado na lista (por omissão, o nome do ficheiro).
    pub nome: String,
    /// Caminho do ficheiro de origem.
    pub caminho: PathBuf,
    /// Largura em pixéis.
    pub largura: u32,
    /// Altura em pixéis.
    pub altura: u32,
}

impl MapaEntrada {
    /// Um mapa a partir do caminho e das dimensões; o nome é o nome do ficheiro.
    pub fn novo(caminho: PathBuf, largura: u32, altura: u32) -> MapaEntrada {
        let nome = caminho
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| caminho.to_string_lossy().into_owned());
        MapaEntrada { nome, caminho, largura, altura }
    }

    /// As dimensões no formato "L × A px".
    pub fn dimensoes(&self) -> String {
        format!("{} × {} px", self.largura, self.altura)
    }
}

/// O estado de um processo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EstadoProcesso {
    /// Ainda não executado.
    #[default]
    Pendente,
    /// Em execução.
    EmCurso,
    /// Concluído com êxito.
    Concluido,
    /// Terminou com erro.
    Falhou,
}

impl EstadoProcesso {
    /// O texto mostrado na interface.
    pub fn texto(self) -> &'static str {
        match self {
            EstadoProcesso::Pendente => "Pendente",
            EstadoProcesso::EmCurso => "Em curso",
            EstadoProcesso::Concluido => "Concluído",
            EstadoProcesso::Falhou => "Falhou",
        }
    }
}

/// Uma fase da conversão.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Processo {
    /// Nome da fase.
    pub nome: String,
    /// Descrição curta do que faz.
    pub descricao: String,
    /// Estado atual.
    pub estado: EstadoProcesso,
}

impl Processo {
    /// Um processo pendente.
    pub fn novo(nome: &str, descricao: &str) -> Processo {
        Processo { nome: nome.to_string(), descricao: descricao.to_string(), estado: EstadoProcesso::Pendente }
    }
}

/// As fases da conversão de uma imagem num mapa OCAD, pela ordem de execução.
pub fn processos_padrao() -> Vec<Processo> {
    vec![
        Processo::novo("Calibração", "Escala e tamanho do pixel no terreno"),
        Processo::novo("Classificação por cor", "Cada pixel numa classe ISOM"),
        Processo::novo("Vetorização", "Contornos de áreas e eixos de linhas"),
        Processo::novo("Atribuição de símbolos", "Cada classe num símbolo ISOM/ISSprOM"),
        Processo::novo("Exportação OCAD", "Escrita do ficheiro .ocd"),
    ]
}

/// O projeto: os mapas carregados, o mapa ativo e os processos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Projeto {
    /// Os mapas carregados, pela ordem em que foram abertos.
    pub mapas: Vec<MapaEntrada>,
    /// O índice do mapa ativo, se houver.
    pub mapa_ativo: Option<usize>,
    /// Os processos da conversão.
    pub processos: Vec<Processo>,
    /// O índice do processo selecionado, se houver.
    pub processo_selecionado: Option<usize>,
}

impl Default for Projeto {
    fn default() -> Projeto {
        Projeto::novo()
    }
}

impl Projeto {
    /// Um projeto sem mapas, com os processos padrão.
    pub fn novo() -> Projeto {
        Projeto { mapas: Vec::new(), mapa_ativo: None, processos: processos_padrao(), processo_selecionado: None }
    }

    /// Acrescenta um mapa e torna-o ativo; devolve o seu índice.
    pub fn adicionar_mapa(&mut self, mapa: MapaEntrada) -> usize {
        self.mapas.push(mapa);
        let indice = self.mapas.len() - 1;
        self.mapa_ativo = Some(indice);
        indice
    }

    /// Ativa o mapa de um índice; um índice fora da lista não muda nada. Devolve true se o mapa ativo mudou.
    pub fn ativar_mapa(&mut self, indice: usize) -> bool {
        if indice < self.mapas.len() && self.mapa_ativo != Some(indice) {
            self.mapa_ativo = Some(indice);
            true
        } else {
            false
        }
    }

    /// Remove o mapa de um índice; o mapa ativo passa ao anterior (ou ao primeiro). Devolve o mapa removido.
    pub fn remover_mapa(&mut self, indice: usize) -> Option<MapaEntrada> {
        if indice >= self.mapas.len() {
            return None;
        }
        let removido = self.mapas.remove(indice);
        self.mapa_ativo = match self.mapa_ativo {
            _ if self.mapas.is_empty() => None,
            Some(a) if a > indice => Some(a - 1),
            Some(a) if a == indice => Some(indice.saturating_sub(1).min(self.mapas.len() - 1)),
            outro => outro,
        };
        Some(removido)
    }

    /// O mapa ativo.
    pub fn mapa(&self) -> Option<&MapaEntrada> {
        self.mapa_ativo.and_then(|i| self.mapas.get(i))
    }

    /// Seleciona um processo; um índice fora da lista limpa a seleção.
    pub fn selecionar_processo(&mut self, indice: usize) {
        self.processo_selecionado = (indice < self.processos.len()).then_some(indice);
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn mapa(nome: &str) -> MapaEntrada {
        MapaEntrada::novo(PathBuf::from(format!("/tmp/{nome}.png")), 10, 20)
    }

    #[test]
    fn nome_vem_do_ficheiro() {
        let m = mapa("machico");
        assert_eq!(m.nome, "machico.png");
        assert_eq!(m.dimensoes(), "10 × 20 px");
    }

    #[test]
    fn projeto_novo_tem_processos_e_nenhum_mapa() {
        let p = Projeto::novo();
        assert!(p.mapas.is_empty());
        assert_eq!(p.mapa_ativo, None);
        assert_eq!(p.processos.len(), 5);
        assert!(p.processos.iter().all(|x| x.estado == EstadoProcesso::Pendente));
        assert_eq!(p.processos[4].nome, "Exportação OCAD");
    }

    #[test]
    fn adicionar_ativa_o_novo_mapa() {
        let mut p = Projeto::novo();
        assert_eq!(p.adicionar_mapa(mapa("a")), 0);
        assert_eq!(p.adicionar_mapa(mapa("b")), 1);
        assert_eq!(p.mapa().map(|m| m.nome.as_str()), Some("b.png"));
    }

    #[test]
    fn ativar_fora_da_lista_nao_muda() {
        let mut p = Projeto::novo();
        p.adicionar_mapa(mapa("a"));
        p.adicionar_mapa(mapa("b"));
        assert!(p.ativar_mapa(0));
        assert!(!p.ativar_mapa(0));
        assert!(!p.ativar_mapa(5));
        assert_eq!(p.mapa_ativo, Some(0));
    }

    #[test]
    fn remover_ajusta_o_mapa_ativo() {
        let mut p = Projeto::novo();
        for n in ["a", "b", "c"] {
            p.adicionar_mapa(mapa(n));
        }
        // Ativo "c" (2); remover "a" (0) desloca o índice.
        assert_eq!(p.remover_mapa(0).map(|m| m.nome), Some("a.png".to_string()));
        assert_eq!(p.mapa_ativo, Some(1));
        // Remover o ativo passa ao anterior.
        p.remover_mapa(1);
        assert_eq!(p.mapa_ativo, Some(0));
        // Remover o último deixa sem ativo.
        p.remover_mapa(0);
        assert_eq!(p.mapa_ativo, None);
        assert!(p.remover_mapa(0).is_none());
    }

    #[test]
    fn remover_ativo_no_inicio_passa_ao_primeiro() {
        let mut p = Projeto::novo();
        p.adicionar_mapa(mapa("a"));
        p.adicionar_mapa(mapa("b"));
        p.ativar_mapa(0);
        p.remover_mapa(0);
        assert_eq!(p.mapa().map(|m| m.nome.as_str()), Some("b.png"));
    }

    #[test]
    fn selecionar_processo() {
        let mut p = Projeto::novo();
        p.selecionar_processo(2);
        assert_eq!(p.processo_selecionado, Some(2));
        p.selecionar_processo(99);
        assert_eq!(p.processo_selecionado, None);
    }
}
