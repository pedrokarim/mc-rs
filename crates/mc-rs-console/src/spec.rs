//! Commandes que la console sait compléter : noms, alias, surcharges et nature de chaque paramètre.
//!
//! Le serveur les décrit une fois (et à chaque changement de liste) ; la console n'exécute rien
//! elle-même, elle ne fait que proposer et vérifier la forme de la ligne.

/// Une commande telle que la console la propose.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandSpec {
    pub name: String,
    pub aliases: Vec<String>,
    /// Description d'une ligne, affichée à côté du nom dans les suggestions.
    pub description: String,
    /// Chaque surcharge est une suite de paramètres.
    pub overloads: Vec<Vec<ParamSpec>>,
}

/// Un paramètre d'une surcharge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParamSpec {
    pub name: String,
    pub kind: ParamKind,
    pub optional: bool,
}

/// Ce qu'attend un paramètre, et donc ce que la console propose et accepte.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParamKind {
    Int,
    Float,
    /// Un mot sans contrainte (chaîne, chemin, plage, opérateur…).
    Word,
    /// Joueur ou sélecteur (`@a`, `@e[type=pig]`).
    Target,
    /// Trois coordonnées (`~ ~1 ~`, `^ ^ ^2`, `10 64 -3`).
    Position,
    /// Le reste de la ligne (message, texte brut).
    Rest,
    /// Objet JSON ou liste entre crochets (états de bloc).
    Json,
    /// Une commande complète (`… run <commande>`) : le reste de la ligne.
    Command,
    /// Liste fixe de valeurs.
    Enum {
        name: String,
        values: Vec<String>,
    },
    /// Liste que le serveur remplit en cours de partie ; `values` est la dernière connue.
    SoftEnum {
        name: String,
        values: Vec<String>,
    },
    /// Entier suivi d'un suffixe (`10L`).
    Postfix {
        suffix: String,
    },
    /// Sous-commande enchaînée (`execute as … at …`) : la suite de la ligne n'est plus vérifiée.
    Subcommand {
        values: Vec<String>,
    },
}

impl ParamKind {
    /// Nom court du type, affiché dans l'aide (`<gameMode: GameMode>`).
    pub fn label(&self) -> String {
        match self {
            ParamKind::Int => "int".to_string(),
            ParamKind::Float => "float".to_string(),
            ParamKind::Word => "text".to_string(),
            ParamKind::Target => "target".to_string(),
            ParamKind::Position => "x y z".to_string(),
            ParamKind::Rest => "message".to_string(),
            ParamKind::Json => "json".to_string(),
            ParamKind::Command => "command".to_string(),
            ParamKind::Enum { name, .. } | ParamKind::SoftEnum { name, .. } => name.clone(),
            ParamKind::Postfix { suffix } => format!("int{suffix}"),
            ParamKind::Subcommand { .. } => "subcommand".to_string(),
        }
    }
}
