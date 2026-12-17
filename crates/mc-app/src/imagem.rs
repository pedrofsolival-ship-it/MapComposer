//! A imagem raster de um mapa: leitura do ficheiro (PNG, JPEG, WebP) e divisão em ladrilhos que cabem numa textura.

use std::path::Path;

/// Uma imagem RGBA de 8 bits por canal, guardada inteira para os processos que a vão ler.
#[derive(Clone)]
pub struct ImagemRaster {
    /// Largura em pixéis.
    pub largura: u32,
    /// Altura em pixéis.
    pub altura: u32,
    /// Os pixéis, linha a linha, 4 bytes por pixel (RGBA, não pré-multiplicado).
    pub rgba: Vec<u8>,
}

impl ImagemRaster {
    /// Lê uma imagem de um ficheiro.
    pub fn carregar(caminho: &Path) -> Result<ImagemRaster, String> {
        let img = image::open(caminho).map_err(|e| format!("Não foi possível abrir {}: {e}", caminho.display()))?;
        let rgba = img.to_rgba8();
        let (largura, altura) = rgba.dimensions();
        if largura == 0 || altura == 0 {
            return Err(format!("A imagem {} está vazia.", caminho.display()));
        }
        Ok(ImagemRaster { largura, altura, rgba: rgba.into_raw() })
    }

    /// O retângulo `r` da imagem como imagem do egui.
    pub fn recortar(&self, r: Ladrilho) -> egui::ColorImage {
        let mut pixels = Vec::with_capacity(r.largura as usize * r.altura as usize * 4);
        let linha = self.largura as usize * 4;
        for y in r.y..r.y + r.altura {
            let inicio = y as usize * linha + r.x as usize * 4;
            pixels.extend_from_slice(&self.rgba[inicio..inicio + r.largura as usize * 4]);
        }
        egui::ColorImage::from_rgba_unmultiplied([r.largura as usize, r.altura as usize], &pixels)
    }

    /// A cor do pixel (coluna, linha), se estiver dentro da imagem.
    pub fn pixel(&self, coluna: u32, linha: u32) -> Option<[u8; 4]> {
        if coluna >= self.largura || linha >= self.altura {
            return None;
        }
        let i = (linha as usize * self.largura as usize + coluna as usize) * 4;
        self.rgba.get(i..i + 4).and_then(|p| p.try_into().ok())
    }
}

/// Um retângulo de pixéis da imagem.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ladrilho {
    /// Coluna do canto superior esquerdo.
    pub x: u32,
    /// Linha do canto superior esquerdo.
    pub y: u32,
    /// Largura.
    pub largura: u32,
    /// Altura.
    pub altura: u32,
}

/// Divide uma imagem em ladrilhos de lado não superior a `lado` (o maior lado de textura que a placa aceita).
pub fn ladrilhos(largura: u32, altura: u32, lado: u32) -> Vec<Ladrilho> {
    let lado = lado.max(1);
    let mut v = Vec::new();
    let mut y = 0;
    while y < altura {
        let a = lado.min(altura - y);
        let mut x = 0;
        while x < largura {
            let l = lado.min(largura - x);
            v.push(Ladrilho { x, y, largura: l, altura: a });
            x += l;
        }
        y += a;
    }
    v
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn imagem_pequena_e_um_ladrilho() {
        assert_eq!(ladrilhos(1953, 2000, 2048), vec![Ladrilho { x: 0, y: 0, largura: 1953, altura: 2000 }]);
    }

    #[test]
    fn imagem_grande_cobre_tudo_sem_sobreposicao() {
        let v = ladrilhos(5000, 3000, 2048);
        assert_eq!(v.len(), 3 * 2);
        let area: u64 = v.iter().map(|l| u64::from(l.largura) * u64::from(l.altura)).sum();
        assert_eq!(area, 5000 * 3000);
        assert!(v.iter().all(|l| l.largura <= 2048 && l.altura <= 2048));
        assert_eq!(v[2], Ladrilho { x: 4096, y: 0, largura: 904, altura: 2048 });
    }

    #[test]
    fn recortar_e_pixel() {
        // 3 × 2: o valor de cada pixel é o seu índice.
        let rgba = (0..6u8).flat_map(|i| [i, i, i, 255]).collect();
        let img = ImagemRaster { largura: 3, altura: 2, rgba };
        let c = img.recortar(Ladrilho { x: 1, y: 1, largura: 2, altura: 1 });
        assert_eq!(c.size, [2, 1]);
        assert_eq!(c.pixels[0].r(), 4);
        assert_eq!(c.pixels[1].r(), 5);
        assert_eq!(img.pixel(2, 0), Some([2, 2, 2, 255]));
        assert_eq!(img.pixel(3, 0), None);
    }
}
