//! Voltar a ler só as zonas problemáticas, com mais pormenor.
//!
//! Depois de uma passagem pelo mapa inteiro, as zonas em que o desenho mais se afasta da imagem leem-se de novo,
//! várias vezes, com cada píxel dividido em mais ou menos partes. Nenhuma leitura é a melhor em toda a parte: juntam-se
//! os objetos de todas elas aos que lá estavam e fica a combinação que melhor desenha a zona. Repete-se enquanto
//! houver zonas a melhorar. Quem decide é a própria imagem, e por isso não é preciso o mapa de origem.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use rayon::prelude::*;

use crate::conferir::GANHO;
use crate::desenho::{Janela, Tela};
use crate::endireitar::{abrir, fechar, invertida, No};
use crate::geometria::{menos, norma, Caixa};
use crate::mapa::{Mapa, Peca, Rgb, Vista};
use crate::medida::medir;
use crate::omap::{Objeto, Tipo};
use crate::refino::Fixo;
use crate::regras::{absurdos, cruzamentos};

/// O que se pode ajustar no ciclo. Os valores por omissão são os que melhor serviram nos mapas de ensaio.
#[derive(Clone, Debug, PartialEq)]
pub struct Ciclo {
    /// Em quantas partes de lado se divide cada píxel, em cada leitura.
    pub niveis: Vec<usize>,
    /// Quantas soluções diferentes se experimentam para cada objeto de uma zona: outros símbolos, linhas unidas ou
    /// partidas. Com zero, só contam as leituras.
    pub hipoteses: usize,
    /// Quantas vezes, no máximo, se procuram e releem as zonas problemáticas; para antes, se nada melhorar.
    pub voltas: usize,
    /// Quantas zonas se releem, no máximo, em cada volta: primeiro as piores.
    pub zonas: usize,
    /// Erro do mapa, em percentagem, a partir do qual já não vale a pena continuar.
    pub meta: f64,
    /// Diferença de cor, de 0 a 255, de um píxel claramente errado. As orlas mal acertadas ficam abaixo de 90.
    pub diferenca: i32,
    /// Píxeis errados e seguidos que fazem uma zona.
    pub minimo: usize,
    /// Lado máximo, em píxeis, das zonas próximas que se leem juntas.
    pub lado: i32,
    /// Píxeis à volta da zona que também se leem: um objeto só se troca se couber inteiro na leitura.
    pub margem: f64,
    /// Quanto tem de descer o erro de uma zona, em píxeis, para se aceitar a leitura nova.
    pub ganho: f64,
    /// Quanto custa cada objeto, em píxeis errados: entre dois desenhos quase iguais, fica o mais simples.
    pub objeto: f64,
    /// Quanto custa cada coisa sem sentido num mapa (`regras.rs`), em píxeis errados. Com zero, não contam.
    pub regra: f64,
}

impl Default for Ciclo {
    fn default() -> Self {
        Ciclo { niveis: vec![1, 2], hipoteses: 4, voltas: 4, zonas: 400, meta: 0.05, diferenca: 90, minimo: 8, lado: 110, margem: 64.0, ganho: 2.0 * GANHO, objeto: 1.5, regra: 4.0 }
    }
}

impl Ciclo {
    /// Muda só o que o texto indica, por exemplo `niveis=1,2 voltas=6`.
    pub fn com(mut self, texto: &str) -> Result<Self, String> {
        for parte in texto.split_whitespace() {
            let mau = || format!("Ajuste do ciclo inválido: {parte}");
            let (nome, valor) = parte.split_once('=').ok_or_else(mau)?;
            let numero = || valor.parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0).ok_or_else(mau);
            match nome {
                "niveis" if valor == "0" => self.niveis.clear(),
                "niveis" => {
                    self.niveis = valor.split(',').map(|v| v.parse().ok().filter(|n| (1..=8).contains(n)).ok_or_else(mau)).collect::<Result<_, _>>()?;
                }
                "hipoteses" => self.hipoteses = numero()? as usize,
                "voltas" => self.voltas = numero()? as usize,
                "zonas" => self.zonas = numero()? as usize,
                "meta" => self.meta = numero()?,
                "diferenca" => self.diferenca = numero()? as i32,
                "minimo" => self.minimo = numero()? as usize,
                "lado" => self.lado = numero()? as i32,
                "margem" => self.margem = numero()?,
                "ganho" => self.ganho = numero()?,
                "objeto" => self.objeto = numero()?,
                "regra" => self.regra = numero()?,
                _ => return Err(mau()),
            }
        }
        Ok(self)
    }
}

/// Deslocação aceite, em milímetros, ao acertar um objeto acabado de ler.
const ALCANCE: f64 = 0.3;
/// Objetos que entram na escolha; havendo mais, a zona é demasiado confusa.
const MUITOS: usize = 90;

/// O reconhecedor de uma norma: lê uma janela da imagem com cada píxel dividido em tantas partes de lado, e devolve
/// os objetos nas coordenadas da imagem inteira.
pub type Leitor<'a> = dyn Fn(Janela, usize) -> Vec<Objeto> + Sync + 'a;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Releitura {
    pub zonas: usize,
    pub melhoradas: usize,
    /// Quanto desceu o erro, em píxeis.
    pub ganho: f64,
}

/// Hipóteses que passam à escolha final de cada zona.
const PROVAS: usize = 24;
/// Distância, em milímetros, a que duas linhas iguais podem ser uma só.
const UNIR: f64 = 1.0;

/// Os objetos que saem, pelo lugar na lista dos que lá estavam, e os que entram.
type Hipotese = (Vec<usize>, Vec<Arc<Peca>>);

struct Troca {
    tirados: Vec<usize>,
    novos: Vec<Peca>,
    ganho: f64,
    janela: Janela,
}

impl Mapa {
    /// As zonas em que o desenho mais se afasta da imagem, com os píxeis errados de cada uma, das piores para as
    /// melhores. Depois do ciclo, são as que uma pessoa deve ver.
    pub fn zonas_problematicas(&self, ciclo: &Ciclo) -> Vec<(usize, Janela)> {
        let (l, a) = (self.imagem.largura, self.imagem.altura);
        let desenho = self.desenhar();
        let mau: Vec<bool> = desenho.rgb.par_iter().zip(&self.imagem.rgb).zip(&self.conta)
            .map(|((d, i), &conta)| conta && (0..3).any(|e| (d[e] as i32 - i[e] as i32).abs() > ciclo.diferenca)).collect();
        let mut visto = vec![false; mau.len()];
        let mut zonas: Vec<(usize, Janela)> = Vec::new();
        for inicio in 0..mau.len() {
            if !mau[inicio] || visto[inicio] {
                continue;
            }
            visto[inicio] = true;
            let (mut pilha, mut n) = (vec![inicio], 0);
            let mut j = Janela { x0: i32::MAX, y0: i32::MAX, x1: 0, y1: 0 };
            while let Some(k) = pilha.pop() {
                let (x, y) = ((k % l) as i32, (k / l) as i32);
                n += 1;
                j = Janela { x0: j.x0.min(x), y0: j.y0.min(y), x1: j.x1.max(x + 1), y1: j.y1.max(y + 1) };
                for v in (y - 2).max(0)..=(y + 2).min(a as i32 - 1) {
                    for u in (x - 2).max(0)..=(x + 2).min(l as i32 - 1) {
                        let q = v as usize * l + u as usize;
                        if mau[q] && !visto[q] {
                            visto[q] = true;
                            pilha.push(q);
                        }
                    }
                }
            }
            if n >= ciclo.minimo && j.x1 - j.x0 <= 3 * ciclo.lado && j.y1 - j.y0 <= 3 * ciclo.lado {
                zonas.push((n, j));
            }
        }
        zonas.sort_by_key(|z| (std::cmp::Reverse(z.0), z.1.y0, z.1.x0));
        let mut juntas: Vec<(usize, Janela)> = Vec::new();
        for (n, z) in zonas {
            let unir = |j: &Janela| Janela { x0: j.x0.min(z.x0), y0: j.y0.min(z.y0), x1: j.x1.max(z.x1), y1: j.y1.max(z.y1) };
            let perto = |j: &Janela| z.x0 < j.x1 + 12 && z.x1 + 12 > j.x0 && z.y0 < j.y1 + 12 && z.y1 + 12 > j.y0;
            match juntas.iter_mut().find(|(_, j)| perto(j) && { let u = unir(j); u.x1 - u.x0 <= ciclo.lado && u.y1 - u.y0 <= ciclo.lado }) {
                Some((m, j)) => (*m, *j) = (*m + n, unir(j)),
                None => juntas.push((n, z)),
            }
        }
        juntas.sort_by_key(|z| (std::cmp::Reverse(z.0), z.1.y0, z.1.x0));
        juntas
    }

    /// Lê de novo as zonas problemáticas, como diz o ciclo, e fica com o que melhorar. Os objetos que a função
    /// `fixo` indica nunca se trocam. Devolve as contas e os objetos novos.
    pub fn reler(&mut self, ler: &Leitor, ciclo: &Ciclo, fixo: &Fixo) -> (Releitura, HashSet<usize>) {
        let mut contas = Releitura::default();
        let mut novos = HashSet::new();
        // Zonas em que já não se encontrou nada melhor.
        let mut vistas: HashSet<[i32; 4]> = HashSet::new();
        for _ in 0..ciclo.voltas {
            if medir(self, &self.desenhar()).erro <= ciclo.meta {
                break;
            }
            let zonas: Vec<Janela> = self.zonas_problematicas(ciclo).into_iter().map(|z| z.1).filter(|j| vistas.insert([j.x0, j.y0, j.x1, j.y1])).collect();
            let zonas = &zonas[..zonas.len().min(ciclo.zonas)];
            contas.zonas += zonas.len();
            let trocas: Vec<Troca> = zonas.par_iter().filter_map(|&z| self.reler_zona(z, ler, ciclo, fixo)).collect();
            let mut feitas: Vec<Janela> = Vec::new();
            let mut mudou = false;
            for t in trocas {
                // Duas trocas na mesma zona foram medidas sem saberem uma da outra: a segunda fica para a volta seguinte.
                if feitas.iter().any(|f| f.comum(&t.janela).is_some()) {
                    vistas.retain(|v| Janela { x0: v[0], y0: v[1], x1: v[2], y1: v[3] }.comum(&t.janela).is_none());
                    mudou = true;
                    continue;
                }
                feitas.push(t.janela);
                t.tirados.iter().for_each(|&i| self.trocar(i, None));
                novos.extend(t.novos.into_iter().map(|p| self.acrescentar(p)));
                contas.melhoradas += 1;
                contas.ganho += t.ganho;
                mudou = true;
            }
            if !mudou {
                break;
            }
        }
        novos.retain(|&i| self.pecas[i].is_some());
        (contas, novos)
    }

    fn reler_zona(&self, zona: Janela, ler: &Leitor, ciclo: &Ciclo, fixo: &Fixo) -> Option<Troca> {
        let perto = zona.caixa().alargar(3.0);
        let leitura = self.janela(zona.caixa().alargar(ciclo.margem))?;
        // Um objeto cortado pela margem não está inteiro, a não ser que a imagem acabe ali.
        let (l, a) = (self.imagem.largura as i32, self.imagem.altura as i32);
        let folga = |v: i32, fim: i32, d: f64| if v == fim { f64::INFINITY } else { d };
        let inteiro = Caixa([
            leitura.x0 as f64 - folga(leitura.x0, 0, -4.0), leitura.y0 as f64 - folga(leitura.y0, 0, -4.0),
            leitura.x1 as f64 + folga(leitura.x1, l, -5.0), leitura.y1 as f64 + folga(leitura.y1, a, -5.0),
        ]);
        let cabe = |c: Caixa| c.0[0] >= inteiro.0[0] && c.0[1] >= inteiro.0[1] && c.0[2] <= inteiro.0[2] && c.0[3] <= inteiro.0[3];
        let vista = self.vista();
        let antigos: Vec<usize> = vista.indices(leitura).filter(|&i| {
            self.pecas[i].as_ref().is_some_and(|p| !p.formas.is_empty() && p.caixa.toca(&perto) && cabe(p.caixa) && !fixo(p))
        }).collect();
        let leituras: Vec<Vec<Arc<Peca>>> = ciclo.niveis.iter().map(|&n| {
            let lidas: Vec<Arc<Peca>> = ler(leitura, n).into_iter().filter_map(|o| {
                let simbolo = self.conjunto.por_codigo.get(&o.codigo)?;
                let p = Peca::nova(&self.desenhador, o.codigo.as_str().into(), simbolo.clone(), o.tipo, o.aneis, o.angulo);
                (!p.formas.is_empty() && !p.caixa.vazia() && p.caixa.toca(&perto) && cabe(p.caixa) && !fixo(&p)).then(|| Arc::new(p))
            }).collect();
            self.acertar_leitura(lidas, &antigos)
        }).collect();
        let hipoteses = self.melhores_hipoteses(zona, &antigos, ciclo);
        let total = antigos.len() + leituras.iter().map(Vec::len).sum::<usize>() + hipoteses.iter().map(|h| h.1.len()).sum::<usize>();
        if total == 0 || total > MUITOS {
            return None;
        }
        // A janela em que se compara tem de conter tudo o que pode mudar.
        let pecas: Vec<Arc<Peca>> = antigos.iter().map(|&i| self.pecas[i].clone().unwrap()).chain(leituras.iter().flatten().cloned())
            .chain(hipoteses.iter().flat_map(|h| h.1.iter().cloned())).collect();
        let caixa = pecas.iter().fold(perto, |c, p| c.unir(p.caixa)).alargar(2.0);
        let janela = self.janela(caixa)?;
        let mut sem = HashMap::new();
        antigos.iter().for_each(|&i| { sem.insert(i, None); });
        let resto = Vista { mapa: self, mudadas: sem, novas: Vec::new() }.desenhar(janela, None);
        let telas: Vec<Tela> = pecas.iter().map(|p| {
            let mut t = Tela::vazia(janela, self.fino);
            p.formas.iter().for_each(|f| t.pintar(f));
            t
        }).collect();
        // O que não faz sentido em cada objeto e com o que fica no mapa, e depois entre cada dois dos que se escolhem.
        let de_fora: Vec<&Peca> = vista.indices(janela).filter(|i| !antigos.contains(i)).filter_map(|i| self.pecas[i].as_deref()).collect();
        let (mut sozinhos, mut juntos) = (vec![0.0; total], Vec::new());
        if ciclo.regra > 0.0 {
            for (i, p) in pecas.iter().enumerate() {
                sozinhos[i] = ciclo.regra * (absurdos(p, self.mm) + usize::from(p.tracejada() && !self.falhas_a_vista(p)) + de_fora.iter().map(|q| cruzamentos(p, q)).sum::<usize>()) as f64;
                juntos.extend(pecas[..i].iter().enumerate().map(|(j, q)| (i, j, ciclo.regra * cruzamentos(p, q) as f64)).filter(|c| c.2 > 0.0));
            }
        }
        let custo = |sim: &[bool]| {
            let mut t = resto.clone();
            telas.iter().zip(sim).filter(|t| *t.1).for_each(|x| t.juntar(x.0));
            let cores: Vec<Rgb> = self.colorir(&t);
            vista.erro_das_cores(janela, &cores, Mapa::erro).iter().map(|&v| v as f64).sum::<f64>()
                + sim.iter().zip(&sozinhos).filter(|s| *s.0).map(|s| ciclo.objeto + s.1).sum::<f64>()
                + juntos.iter().filter(|c| sim[c.0] && sim[c.1]).map(|c| c.2).sum::<f64>()
        };
        let n = antigos.len();
        let antes: Vec<bool> = (0..total).map(|i| i < n).collect();
        let custo_antes = custo(&antes);
        // Parte-se do que lá estava e de cada leitura completa: assim aceita-se uma troca grande que, feita objeto a
        // objeto, começaria por piorar.
        let mut melhor = (custo_antes, antes.clone());
        let mut inicio = n;
        let mut partidas = vec![antes.clone()];
        for v in &leituras {
            partidas.push((0..total).map(|i| i >= inicio && i < inicio + v.len()).collect());
            inicio += v.len();
        }
        for (sai, v) in &hipoteses {
            partidas.push((0..total).map(|i| i < n && !sai.contains(&i) || i >= inicio && i < inicio + v.len()).collect());
            inicio += v.len();
        }
        let mut provadas: HashMap<Vec<bool>, f64> = HashMap::new();
        for partida in partidas {
            let (c, s) = descer(partida, &pecas, &mut |s| *provadas.entry(s.to_vec()).or_insert_with(|| custo(s)));
            if c < melhor.0 {
                melhor = (c, s);
            }
        }
        let ganho = custo_antes - melhor.0;
        if ganho < ciclo.ganho {
            return None;
        }
        let tirados = (0..n).filter(|&i| !melhor.1[i]).map(|i| antigos[i]).collect();
        let novos = (n..total).filter(|&i| melhor.1[i]).map(|i| (*pecas[i]).clone()).collect();
        Some(Troca { tirados, novos, ganho, janela })
    }

    /// As hipóteses que, sozinhas, mais descem o erro ou menos o sobem.
    fn melhores_hipoteses(&self, zona: Janela, antigos: &[usize], ciclo: &Ciclo) -> Vec<Hipotese> {
        let todas = self.hipoteses(zona, antigos, ciclo.hipoteses);
        if todas.len() <= PROVAS {
            return todas;
        }
        let caixa = |i: usize| self.pecas[i].as_ref().map_or(zona.caixa(), |p| p.caixa);
        let mut provas: Vec<(f64, Hipotese)> = todas.into_iter().filter_map(|h| {
            let j = h.0.iter().map(|&k| caixa(antigos[k])).chain(h.1.iter().map(|p| p.caixa)).fold(zona.caixa(), Caixa::unir);
            let janela = self.janela(j.alargar(2.0))?;
            let erro = |vista: Vista| {
                let cores = self.colorir(&vista.desenhar(janela, None));
                vista.erro_das_cores(janela, &cores, Mapa::erro).iter().map(|&v| v as f64).sum::<f64>()
            };
            let depois = erro(Vista { mapa: self, mudadas: h.0.iter().map(|&k| (antigos[k], None)).collect(), novas: h.1.clone() });
            Some((depois - erro(self.vista()), h))
        }).collect();
        provas.sort_by(|a, b| a.0.total_cmp(&b.0));
        provas.into_iter().take(PROVAS).map(|p| p.1).collect()
    }

    /// Outras soluções completas para os objetos que passam numa zona, a partir dos que lá estão: cada uma diz os que
    /// saem (pelo lugar na lista) e os que entram.
    fn hipoteses(&self, zona: Janela, antigos: &[usize], quantas: usize) -> Vec<Hipotese> {
        let perto = zona.caixa().alargar(1.0);
        let mut saida: Vec<Hipotese> = Vec::new();
        if quantas == 0 || antigos.len() > MUITOS / 2 {
            return saida;
        }
        let na_zona: Vec<(usize, &Arc<Peca>)> = antigos.iter().enumerate().filter_map(|(k, &i)| Some((k, self.pecas[i].as_ref()?)))
            .filter(|(_, p)| p.formas.iter().any(|f| f.caixa.toca(&perto))).collect();
        // Outro símbolo, com a mesma forma.
        let mut usados: Vec<(&Arc<str>, Tipo)> = self.pecas.iter().flatten().map(|p| (&p.codigo, p.tipo)).collect();
        usados.sort_by(|a, b| a.0.cmp(b.0));
        usados.dedup();
        // As tramas ficam fora da medida: ganhar ou perder uma não muda o erro, e a imagem não diria que está mal.
        let tramas_fora = self.conta.iter().any(|c| !c);
        for &(k, p) in &na_zona {
            let Some(janela) = self.janela(p.caixa.alargar(4.0)).filter(|j| j.pixeis() < 60_000) else { continue };
            let vista = Vista { mapa: self, mudadas: [(antigos[k], None)].into(), novas: Vec::new() };
            let fundo = vista.desenhar(janela, None);
            let erro_com = |p: &Peca| {
                let mut t = fundo.clone();
                p.formas.iter().for_each(|f| t.pintar(f));
                vista.erro_das_cores(janela, &self.colorir(&t), Mapa::erro).iter().map(|&v| v as f64).sum::<f64>()
            };
            let mut provas: Vec<(f64, Arc<Peca>)> = usados.iter().filter(|u| u.1 == p.tipo && *u.0 != p.codigo).filter_map(|(codigo, _)| {
                let simbolo = self.conjunto.por_codigo.get(&***codigo)?;
                if tramas_fora && p.tipo == Tipo::Area && (simbolo.tem_padroes() || p.simbolo.tem_padroes()) {
                    return None;
                }
                let nova = Peca::nova(&self.desenhador, (*codigo).clone(), simbolo.clone(), p.tipo, p.aneis.clone(), p.angulo);
                let cabe = !nova.formas.is_empty() && (!nova.tracejada() || self.falhas_a_vista(&nova)) && janela.caixa().unir(nova.caixa) == janela.caixa();
                cabe.then(|| (erro_com(&nova), Arc::new(nova)))
            }).collect();
            provas.sort_by(|a, b| a.0.total_cmp(&b.0));
            let limite = erro_com(p) + 0.5 * p.caixa.tamanho();
            saida.extend(provas.into_iter().take(quantas).filter(|q| q.0 < limite).map(|(_, nova)| {
                let nova = if self.nos_nos() { vista.na_grelha_de(&nova, None, true) } else { vista.ajustada(&nova, None, ALCANCE) }.map_or(nova, Arc::new);
                (vec![k], vec![nova])
            }));
        }
        let linhas: Vec<(usize, &Arc<Peca>, Vec<No>)> = na_zona.iter().filter(|(_, p)| p.tipo == Tipo::Linha && p.aneis.len() == 1)
            .map(|&(k, p)| (k, p, abrir(&p.aneis[0]))).filter(|l| l.2.len() > 1).collect();
        let feita = |p: &Arc<Peca>, nos: &[No]| Arc::new(p.com_aneis(&self.desenhador, vec![fechar(nos)]));
        // Uma linha partida no lado que passa pela zona.
        for (k, p, nos) in &linhas {
            for a in 0..nos.len() - 1 {
                if nos[a].curva.is_some() || !Caixa::de([nos[a].p, nos[a + 1].p]).toca(&perto) {
                    continue;
                }
                let partes: Vec<Arc<Peca>> = [&nos[..=a], &nos[a + 1..]].iter().filter(|n| n.len() > 1).map(|n| {
                    let mut n = n.to_vec();
                    n.last_mut().unwrap().curva = None;
                    feita(p, &n)
                }).collect();
                saida.push((vec![*k], partes));
            }
        }
        // Duas linhas iguais que passam a ser uma.
        for (x, (k, p, a)) in linhas.iter().enumerate() {
            for (l, q, b) in &linhas[x + 1..] {
                if p.codigo != q.codigo {
                    continue;
                }
                let (pontas_a, pontas_b) = ([a[0].p, a[a.len() - 1].p], [b[0].p, b[b.len() - 1].p]);
                let pares = [(0, 0), (0, 1), (1, 0), (1, 1)].map(|(i, j)| (norma(menos(pontas_a[i], pontas_b[j])), i, j));
                let (d, i, j) = pares.into_iter().min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
                if d > UNIR * self.mm {
                    continue;
                }
                let mut nos = if i == 1 { a.clone() } else { invertida(a) };
                let resto = if j == 0 { b.clone() } else { invertida(b) };
                nos.extend(resto.into_iter().skip(usize::from(d < 0.2 * self.mm)));
                saida.push((vec![*k, *l], vec![feita(p, &nos)]));
            }
        }
        saida
    }

    /// Aproxima da imagem os objetos de uma leitura, sem os que vão substituir.
    fn acertar_leitura(&self, mut lidas: Vec<Arc<Peca>>, antigos: &[usize]) -> Vec<Arc<Peca>> {
        for _ in 0..2 {
            for k in 0..lidas.len() {
                let outras = lidas.iter().enumerate().filter(|o| o.0 != k).map(|o| o.1.clone()).collect();
                let vista = Vista { mapa: self, mudadas: antigos.iter().map(|&i| (i, None)).collect(), novas: outras };
                if let Some(p) = vista.ajustada(&lidas[k], None, ALCANCE) {
                    lidas[k] = Arc::new(p);
                }
            }
        }
        lidas
    }
}

/// Junta, tira e troca objetos, um ou dois de cada vez, enquanto o custo descer.
fn descer(mut sim: Vec<bool>, pecas: &[Arc<Peca>], custo: &mut dyn FnMut(&[bool]) -> f64) -> (f64, Vec<bool>) {
    let mut melhor = custo(&sim);
    for _ in 0..4 {
        let antes = melhor;
        for i in 0..sim.len() {
            sim[i] = !sim[i];
            let c = custo(&sim);
            if c < melhor - 1e-6 {
                melhor = c;
                continue;
            }
            // Um objeto que entra pode precisar de que saia o que está no lugar dele.
            let mut ficou = false;
            if sim[i] {
                for j in (0..sim.len()).filter(|&j| j != i) {
                    let mesmo = pecas[i].caixa.toca(&pecas[j].caixa) && (pecas[i].tipo == Tipo::Area) == (pecas[j].tipo == Tipo::Area);
                    if !sim[j] || !mesmo {
                        continue;
                    }
                    sim[j] = false;
                    let c = custo(&sim);
                    if c < melhor - 1e-6 {
                        melhor = c;
                        ficou = true;
                        break;
                    }
                    sim[j] = true;
                }
            }
            if !ficou {
                sim[i] = !sim[i];
            }
        }
        if melhor > antes - 1e-6 {
            break;
        }
    }
    (melhor, sim)
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::geometria::Vertice;
    use crate::simbolos::{Conjunto, Simbolo, SimboloPonto};

    #[test]
    fn so_muda_o_que_o_texto_indica() {
        let c = Ciclo::default().com("niveis=2,4 ganho=9").unwrap();
        assert_eq!(c, Ciclo { niveis: vec![2, 4], ganho: 9.0, ..Default::default() });
        assert!(["niveis=9", "voltas", "outro=1", "margem=-3"].iter().all(|t| Ciclo::default().com(t).is_err()));
    }

    /// Dois discos na imagem; o mapa tem um só, a meio dos dois.
    #[test]
    fn a_zona_errada_fica_com_a_leitura_certa() {
        let ponto = |raio| Arc::new(Simbolo::Ponto(SimboloPonto { raio, cor: Some(0), ..Default::default() }));
        let conjunto = Arc::new(Conjunto { por_codigo: [("a".into(), ponto(400.0))].into(), cores: [(0, [0; 3])].into(), nomes_das_cores: HashMap::new() });
        let em = |x: f64| Objeto { codigo: "a".into(), tipo: Tipo::Ponto, aneis: vec![vec![Vertice::novo(x, 40.0)]], angulo: 0.0 };
        let branco = crate::mapa::Imagem { largura: 90, altura: 80, rgb: vec![[255; 3]; 90 * 80] };
        let certo = Mapa::novo(branco, None, conjunto.clone(), &[em(30.0), em(52.0)], 300.0).unwrap();
        let mut mapa = Mapa::novo(certo.desenhar_simples(), None, conjunto, &[em(41.0)], 300.0).unwrap();
        let ler = |_: Janela, nivel: usize| if nivel == 1 { vec![em(30.3)] } else { vec![em(30.0), em(52.0)] };
        let (contas, novos) = mapa.reler(&ler, &Ciclo::default().com("niveis=1,2 voltas=3").unwrap(), &|_| false);
        assert_eq!((contas.melhoradas, novos.len()), (1, 2), "{contas:?}");
        let mut xs: Vec<i32> = mapa.objetos().iter().map(|o| o.aneis[0][0].p()[0].round() as i32).collect();
        xs.sort();
        assert_eq!(xs, [30, 52]);
        assert!(mapa.zonas_problematicas(&Ciclo::default()).is_empty());
    }
}
