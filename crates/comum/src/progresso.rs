//! Quanto falta para acabar uma conversão.
//!
//! As contas são do processo inteiro: cada processo faz uma conversão de cada vez. Sem quem ouça, nada custa.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, RwLock};

type Ouvinte = Box<dyn Fn(f64, &str) + Send + Sync>;

static OUVINTE: RwLock<Option<Ouvinte>> = RwLock::new(None);
static AGORA: Mutex<Etapa> = Mutex::new(Etapa { nome: String::new(), inicio: 0.0, fim: 0.0, parte: 0.0 });

struct Etapa {
    nome: String,
    /// Partes da conversão inteira, de 0 a 1.
    inicio: f64,
    fim: f64,
    /// O que já se fez desta etapa, de 0 a 1.
    parte: f64,
}

/// Quem recebe a parte já feita, de 0 a 1, e o nome da etapa. A parte nunca diminui.
pub fn ouvir(ouvinte: impl Fn(f64, &str) + Send + Sync + 'static) {
    *OUVINTE.write().unwrap() = Some(Box::new(ouvinte));
}

/// Começa uma etapa, que vai desta parte da conversão até àquela.
pub fn etapa(nome: &str, inicio: f64, fim: f64) {
    *AGORA.lock().unwrap() = Etapa { nome: nome.into(), inicio, fim, parte: 0.0 };
    dizer();
}

fn dizer() {
    if let Some(ouvinte) = OUVINTE.read().unwrap().as_ref() {
        let (feito, nome) = {
            let e = AGORA.lock().unwrap();
            (e.inicio + (e.fim - e.inicio) * e.parte, e.nome.clone())
        };
        ouvinte(feito, &nome);
    }
}

/// Um ciclo de uma etapa. Não se sabe quantos ciclos ela tem: cada um ocupa boa parte do que lhe falta.
pub struct Conta {
    feitos: AtomicUsize,
    total: usize,
    inicio: f64,
}

impl Conta {
    const PARTE: f64 = 0.8;

    pub fn nova(total: usize) -> Self {
        Conta { feitos: AtomicUsize::new(0), total, inicio: AGORA.lock().unwrap().parte }
    }

    pub fn mais_um(&self) {
        if OUVINTE.read().unwrap().is_none() {
            return;
        }
        let feitos = self.feitos.fetch_add(1, Ordering::Relaxed) + 1;
        {
            let mut e = AGORA.lock().unwrap();
            let parte = self.inicio + (1.0 - self.inicio) * Self::PARTE * (feitos as f64 / self.total.max(1) as f64).min(1.0);
            e.parte = e.parte.max(parte);
        }
        dizer();
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn a_parte_feita_cresce_sempre_e_nao_sai_da_etapa() {
        let vistas = Arc::new(Mutex::new(Vec::new()));
        let copia = vistas.clone();
        ouvir(move |feito, nome| copia.lock().unwrap().push((feito, nome.to_string())));
        etapa("um", 0.0, 0.5);
        for total in [4, 2] {
            let c = Conta::nova(total);
            (0..total).for_each(|_| c.mais_um());
        }
        etapa("dois", 0.5, 1.0);
        *OUVINTE.write().unwrap() = None;
        // Outros testes podem contar ao mesmo tempo: só se exige a ordem.
        let v = vistas.lock().unwrap();
        assert!(v.windows(2).all(|w| w[0].0 <= w[1].0 + 1e-9), "{v:?}");
        assert!(v.iter().filter(|x| x.1 == "um").all(|x| x.0 <= 0.5));
        assert_eq!(v.last().unwrap(), &(0.5, "dois".to_string()));
    }
}
