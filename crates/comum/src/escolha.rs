//! Escolha entre hipóteses: desenha-se cada uma sobre o mapa e fica a que mais o aproxima da imagem.

use std::collections::HashMap;
use std::sync::Arc;

use rayon::prelude::*;

use crate::conferir::Comparador;
use crate::desenho::{Janela, Tela};
use crate::manchas::Mascara;
use crate::mapa::{Mapa, Peca, Rgb, Vista};
use crate::omap::{Objeto, Resultado};

/// Lado das zonas em que o trabalho se divide.
const ZONA: f64 = 400.0;

impl Mapa {
    pub fn peca_de(&self, o: Objeto) -> Resultado<Peca> {
        let simbolo = self.conjunto.por_codigo.get(&o.codigo).ok_or_else(|| format!("Símbolo desconhecido: {}", o.codigo))?;
        Ok(Peca::nova(&self.desenhador, o.codigo.as_str().into(), simbolo.clone(), o.tipo, o.aneis, o.angulo))
    }

    /// Junta ao mapa a melhor hipótese de cada grupo, se tirar ao erro pelo menos o que se exige dela.
    ///
    /// Os grupos seguem-se pela ordem recebida e cada um já conta com os anteriores da mesma zona. Entre
    /// hipóteses quase iguais fica a primeira. Devolve o lugar de cada uma no mapa.
    pub fn escolher(&mut self, grupos: &[Vec<Peca>], exige: impl Fn(&Peca) -> f64 + Sync) -> Vec<Option<usize>> {
        let mut zonas: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
        for (g, hipoteses) in grupos.iter().enumerate() {
            if let Some(h) = hipoteses.first() {
                let c = h.caixa.centro();
                zonas.entry(((c[0] / ZONA) as i32, (c[1] / ZONA) as i32)).or_default().push(g);
            }
        }
        let mut saida = vec![None; grupos.len()];
        for serie in 0..4 {
            let desta: Vec<&Vec<usize>> = zonas.iter().filter(|((x, y), _)| (x & 1) + 2 * (y & 1) == serie).map(|z| z.1).collect();
            let escolhidas: Vec<(usize, Arc<Peca>)> = desta.par_iter().flat_map_iter(|zona| {
                let mut vista = self.vista();
                let mut feitas = Vec::new();
                for &g in *zona {
                    if let Some(p) = melhor(&vista, &grupos[g], &exige) {
                        let p = Arc::new(p);
                        vista.novas.push(p.clone());
                        feitas.push((g, p));
                    }
                }
                feitas
            }).collect();
            for (g, p) in escolhidas {
                saida[g] = Some(self.acrescentar((*p).clone()));
            }
        }
        saida
    }

    /// Onde o desenho tem uma cor que serve.
    pub fn onde(&self, serve: impl Fn(&Rgb) -> bool + Sync) -> Mascara {
        let vista = self.vista();
        let mut saida = Mascara::nova(self.imagem.largura, self.imagem.altura, false);
        let partes: Vec<(Janela, Vec<bool>)> = self.janelas(500).par_iter().map(|&j| {
            let mut tela = Tela::vazia(j, 1);
            vista.vizinhos(j, None).iter().flat_map(|p| &p.formas).for_each(|f| tela.pintar(f));
            (j, tela.v.iter().map(|&t| serve(self.cores.de(self.desenhador.visivel(t)))).collect())
        }).collect();
        for (j, v) in partes {
            for (y, linha) in v.chunks_exact(j.largura()).enumerate() {
                let inicio = (j.y0 as usize + y) * self.imagem.largura + j.x0 as usize;
                saida.v[inicio..inicio + linha.len()].copy_from_slice(linha);
            }
        }
        saida
    }
}

fn melhor(vista: &Vista, hipoteses: &[Peca], exige: &impl Fn(&Peca) -> f64) -> Option<Peca> {
    let c = Comparador::novo(vista, None, None);
    let mut melhor: Option<(f64, &Peca)> = None;
    for h in hipoteses {
        let custo = c.custo(h).0;
        if melhor.is_none_or(|(m, _)| custo < m - 0.03 * m.abs() - 0.5) {
            melhor = Some((custo, h));
        }
    }
    melhor.filter(|(custo, h)| -custo >= exige(h)).map(|(_, h)| h.clone())
}
