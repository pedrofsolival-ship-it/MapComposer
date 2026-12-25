//! Nomes dos símbolos em português: nos conjuntos do Mapper vêm em inglês.

/// Símbolos e partes de nomes. Procura-se primeiro o nome inteiro e depois cada parte entre vírgulas.
const NOMES: &[(&str, &str)] = &[
    ("Contour", "Curva de nível"), ("Index contour", "Curva de nível mestra"), ("Contour value", "Valor da curva de nível"),
    ("Form line", "Curva de nível auxiliar"), ("Slope line", "Traço de declive"), ("contour", "curva de nível"),
    ("index contour", "curva mestra"), ("form line", "curva auxiliar"), ("formline", "curva auxiliar"),
    ("Earth bank", "Talude"), ("Small earth wall", "Muro de terra pequeno"), ("Earth wall", "Muro de terra"),
    ("Ruined earth wall", "Muro de terra arruinado"), ("Erosion gully or trench", "Ravina ou vala"), ("Erosion gully", "Ravina"),
    ("Small erosion gully", "Ravina pequena"), ("Small knoll", "Cabeço pequeno"), ("Small elongated knoll", "Cabeço pequeno alongado"),
    ("Small depression", "Depressão pequena"), ("Pit or hole", "Cova ou buraco"), ("Pit", "Cova"), ("Broken ground", "Terreno acidentado"),
    ("Very broken ground", "Terreno muito acidentado"), ("Prominent landform feature", "Relevo notável"),
    ("Impassable cliff", "Falésia intransponível"), ("Passable rock face", "Falésia transponível"), ("Cliff", "Falésia"),
    ("Rocky pit or cave", "Cova rochosa ou gruta"), ("Cave", "Gruta"), ("Cave or rocky pit", "Gruta ou cova rochosa"),
    ("Rocky pit or cave with distinct entrance", "Cova rochosa ou gruta, com entrada"),
    ("Boulder", "Rocha"), ("Large boulder", "Rocha grande"), ("Boulder or large boulder", "Rocha ou rocha grande"),
    ("Small round object", "Objeto redondo pequeno"), ("meaning to be confirmed", "significado por confirmar"),
    ("Gigantic boulder or rock pillar", "Rocha gigante ou pilar rochoso"), ("Gigantic boulder", "Rocha gigante"),
    ("Boulder cluster", "Grupo de rochas"), ("Boulder field", "Campo de rochas"), ("Dense boulder field", "Campo de rochas denso"),
    ("Stony ground", "Terreno pedregoso"), ("Open sandy ground", "Terreno arenoso aberto"), ("Sandy ground", "Terreno arenoso"),
    ("Bare rock", "Rocha nua"), ("Trench", "Trincheira"),
    ("Uncrossable body of water", "Água intransponível"), ("Crossable body of water", "Água transponível"),
    ("Shallow body of water", "Água pouco funda"), ("Small shallow body of water", "Água pouco funda, pequena"),
    ("Waterhole", "Poça de água"), ("Crossable watercourse", "Curso de água transponível"),
    ("Small crossable watercourse", "Curso de água pequeno"), ("Minor / seasonal watercourse", "Curso de água temporário"),
    ("Minor/seasonal water channel", "Curso de água temporário"), ("Uncrossable marsh", "Pântano intransponível"), ("Marsh", "Pântano"),
    ("Narrow marsh", "Pântano estreito"), ("Indistinct marsh", "Pântano indistinto"), ("Small fountain or well", "Fonte ou poço"),
    ("Well, fountain or water tank", "Poço, fonte ou tanque"), ("Spring", "Nascente"), ("Prominent water feature", "Elemento de água notável"),
    ("Open land", "Terreno aberto"), ("Open land with scattered trees", "Terreno aberto com árvores dispersas"),
    ("Open land with scattered bushes", "Terreno aberto com arbustos dispersos"), ("Rough open land", "Terreno aberto irregular"),
    ("Rough open land with scattered trees", "Terreno aberto irregular com árvores dispersas"),
    ("Rough open land with scattered bushes", "Terreno aberto irregular com arbustos dispersos"), ("Forest", "Floresta"),
    ("Vegetation: slow running", "Vegetação: corrida lenta"), ("Vegetation: walk", "Vegetação: marcha"),
    ("Vegetation: fight", "Vegetação: muito difícil"), ("Impassable vegetation", "Vegetação intransponível"),
    ("Vegetation: impassable", "Vegetação intransponível"), ("Vegetation, impassable", "Vegetação intransponível"),
    ("Cultivated land", "Terreno cultivado"), ("Orchard", "Pomar"), ("Vineyard or similar", "Vinha ou semelhante"),
    ("Distinct cultivation boundary", "Limite de cultivo"), ("Distinct vegetation boundary", "Limite de vegetação"),
    ("Prominent large tree", "Árvore grande"), ("Prominent bush or small tree", "Arbusto ou árvore pequena"),
    ("Prominent bush or tree", "Arbusto ou árvore"), ("Prominent vegetation feature", "Vegetação notável"),
    ("Paved area", "Pavimento"), ("Step or edge of paved area", "Degrau ou orla de pavimento"),
    ("Paved area in multilevel structures", "Pavimento em vários níveis"), ("Paved area with scattered trees", "Pavimento com árvores dispersas"),
    ("Paved area with gray dots", "Pavimento com pontos cinzentos"), ("Gray dots", "Pontos cinzentos"),
    ("Wide road", "Estrada larga"), ("Road with two carriageways", "Estrada com duas faixas"), ("Road", "Estrada"), ("Vehicle track", "Caminho de veículos"),
    ("Footpath", "Caminho pedestre"), ("Unpaved footpath or track", "Caminho não pavimentado"),
    ("Small unpaved footpath or track", "Caminho não pavimentado pequeno"), ("Small footpath", "Caminho pedestre pequeno"),
    ("Less distinct small path", "Caminho pequeno pouco visível"), ("Less distinct small footpath", "Caminho pequeno pouco visível"),
    ("Narrow ride", "Clareira linear"), ("Railway", "Caminho de ferro"), ("Tramway", "Linha de elétrico"),
    ("Power line, cableway or skilift", "Linha elétrica ou teleférico"), ("Major power line", "Linha elétrica principal"),
    ("Major power line with pylons", "Linha elétrica principal com postes"),
    ("Bridge", "Ponte"), ("Bridge / tunnel", "Ponte ou túnel"), ("Footbridge", "Ponte pedonal"), ("Underpass or tunnel", "Passagem inferior ou túnel"),
    ("Two-level passage", "Passagem em dois níveis"), ("Bridge or tunnel entrance", "Entrada de ponte ou túnel"),
    ("Wall", "Muro"), ("Passable wall", "Muro transponível"), ("Passable retained wall", "Muro de suporte transponível"),
    ("Ruined wall", "Muro arruinado"), ("Impassable wall", "Muro intransponível"), ("Passable fence or railing", "Vedação transponível"),
    ("Fence", "Vedação"), ("Ruined fence", "Vedação arruinada"), ("Impassable fence or railing", "Vedação intransponível"),
    ("Impassable fence", "Vedação intransponível"), ("Crossing point", "Ponto de passagem"),
    ("Area that shall not be entered", "Área interdita"), ("Building", "Edifício"), ("Large building", "Edifício grande"),
    ("Large building with outline", "Edifício grande com contorno"), ("Canopy", "Cobertura"), ("Canopy with outline", "Cobertura com contorno"),
    ("Pillar", "Pilar"), ("Ruin", "Ruína"), ("High tower", "Torre alta"), ("Small tower", "Torre pequena"),
    ("Cairn, memorial, small monument or boundary stone", "Marco, memorial ou monumento pequeno"), ("Cairn", "Marco"),
    ("Fodder rack", "Manjedoura"), ("Prominent line feature", "Elemento linear notável"),
    ("Prominent impassable line feature", "Elemento linear intransponível"), ("Prominent man-made feature – ring", "Objeto construído notável (círculo)"),
    ("Prominent man-made feature – x", "Objeto construído notável (cruz)"), ("Stairway", "Escada"),
    ("Magnetic north line", "Linha do norte magnético"), ("North lines pattern", "Linhas do norte"), ("Registration mark", "Marca de registo"),
    ("Spot height", "Ponto cotado"), ("Start", "Partida"), ("Map issue point", "Entrega do mapa"), ("Control point", "Ponto de controlo"),
    ("Control number", "Número do ponto de controlo"), ("Course line", "Linha do percurso"), ("Finish", "Chegada"),
    ("Marked route", "Percurso marcado"), ("Out-of-bounds boundary", "Limite de área proibida"), ("Out-of-bounds area", "Área proibida"),
    ("Crossing section", "Zona de passagem"), ("Out-of-bounds route", "Caminho proibido"), ("First aid post", "Primeiros socorros"),
    ("Refreshment point", "Abastecimento"), ("Temporary construction or closed area", "Construção temporária ou área fechada"),
    // Partes que se seguem ao nome.
    ("minimum size", "tamanho mínimo"), ("minimum width", "largura mínima"), ("very high", "muito alto"), ("tag line", "linha dos riscos"),
    ("top line", "linha de cima"), ("tags omitted", "sem riscos"), ("no tags", "sem riscos"), ("with tags", "com riscos"), ("large", "grande"),
    ("small", "pequena"), ("single dot", "um ponto"), ("individual dot", "um ponto"), ("dense", "denso"), ("enlarged", "ampliado"),
    ("single triangle", "um triângulo"), ("different size", "outro tamanho"), ("slow running", "corrida lenta"), ("walk", "marcha"),
    ("fight", "muito difícil"), ("with bank line", "com margem"), ("bank line", "margem"), ("fill", "enchimento"), ("outline", "contorno"),
    ("with outline", "com contorno"), ("with solid outline", "com contorno contínuo"), ("solid outline", "contorno contínuo"),
    ("dashed outline", "contorno tracejado"), ("border line", "contorno"), ("with border", "com contorno"), ("boundary line", "contorno"),
    ("bounding line", "contorno"), ("with bounding line", "com contorno"), ("solid colour", "cor cheia"), ("stripes", "riscas"),
    ("good visibility", "boa visibilidade"), ("normal running in one direction", "corrida normal num sentido"),
    ("slow running in one direction", "corrida lenta num sentido"), ("walk in one direction", "marcha num sentido"),
    ("easy running", "corrida fácil"), ("normal runnability", "corrida normal"), ("rough open land", "terreno irregular"),
    ("green dashed line", "tracejado verde"), ("dark green", "verde-escuro"), ("light traffic", "pouco tráfego"),
    ("heavy traffic", "muito tráfego"), ("edge", "orla"), ("one side", "um lado"), ("without dots", "sem pontos"), ("dot", "ponto"),
    ("thick", "grosso"), ("elongated", "alongado"), ("without border lines", "sem contorno"), ("black", "preta"), ("blue", "azul"),
    ("with arrow", "com seta"), ("text", "texto"), ("with white border", "com orla branca"), ("solid boundary", "limite contínuo"),
    ("dashed boundary", "limite tracejado"), ("single cross", "uma cruz"), ("large carrying masts", "postes grandes"),
];

fn exato(nome: &str) -> Option<String> {
    NOMES.iter().find(|(en, _)| *en == nome).map(|(_, pt)| pt.to_string())
}

/// "footprint: 1.4 m", "0.40 mm wide" e outras partes com números.
fn com_numero(parte: &str) -> Option<String> {
    let entre = |antes: &str, depois: &str| {
        let n = parte.strip_prefix(antes)?.strip_suffix(depois)?;
        n.parse::<f64>().ok().map(|_| n.replace('.', ","))
    };
    entre("footprint: ", " m").map(|n| format!("{n} m no terreno"))
        .or_else(|| entre("", " mm wide").map(|n| format!("{n} mm de largura")))
        .or_else(|| entre("steps ", " mm apart").map(|n| format!("degraus a {n} mm")))
        .or_else(|| entre("white stripes at ", " degrees").map(|n| format!("riscas brancas a {n} graus")))
}

/// O nome em português; se alguma parte não for conhecida, fica como está no ficheiro.
pub fn nome_em_portugues(nome: &str) -> String {
    let nome = nome.trim();
    let mut limpo = String::new();
    let mut fundo = 0;
    for c in nome.chars() {
        match c {
            '(' => fundo += 1,
            ')' => fundo -= 1,
            c if fundo == 0 => limpo.push(c),
            _ => {}
        }
    }
    let limpo = limpo.split_whitespace().collect::<Vec<_>>().join(" ").replace(" ,", ",");
    exato(&limpo).or_else(|| {
        let partes: Option<Vec<String>> = limpo.split(", ").map(|p| exato(p).or_else(|| com_numero(p))).collect();
        partes.map(|p| p.join(", "))
    }).unwrap_or_else(|| nome.to_string())
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn os_nomes_compostos_traduzem_se_por_partes() {
        for (en, pt) in [
            ("Contour", "Curva de nível"),
            (" Step or edge of paved area", "Degrau ou orla de pavimento"),
            ("Slope line, index contour", "Traço de declive, curva mestra"),
            ("Uncrossable body of water (full colour), fill", "Água intransponível, enchimento"),
            ("Cairn, memorial, small monument or boundary stone", "Marco, memorial ou monumento pequeno"),
            ("Stairway, 0.44 mm wide, steps 0.36 mm apart", "Escada, 0,44 mm de largura, degraus a 0,36 mm"),
            ("O meu símbolo, contour", "O meu símbolo, contour"),
            ("", ""),
        ] {
            assert_eq!(nome_em_portugues(en), pt);
        }
    }

    #[test]
    fn nao_ha_nomes_repetidos() {
        for (i, (en, _)) in NOMES.iter().enumerate() {
            assert!(NOMES[..i].iter().all(|(o, _)| o != en), "{en}");
        }
    }
}
