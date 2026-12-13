// --------------------------------------------------------------------------------------------------------------------
// Name lookup for materials and profiles: the document's own definitions first, then the built-ins.

use crate::color::Rgba;
use crate::document::{Document, Material};
use crate::profile::{builtin_profile, table_from_spec, ProfileTable, BUILTIN_PROFILES};

/// Every built-in material: (name, finish).
pub fn builtin_materials() -> Vec<(&'static str, Material)> {
    vec![
        ("gold", Material::new(Rgba::rgb(0xe8, 0xa8, 0x3c), 0.30, 0.45)),
        ("old_gold", Material::new(Rgba::rgb(0xc0, 0x8a, 0x38), 0.45, 0.65)),
        ("brass", Material::new(Rgba::rgb(0xe2, 0xc2, 0x6e), 0.35, 0.40)),
        ("bronze", Material::new(Rgba::rgb(0xb4, 0x7c, 0x44), 0.45, 0.55)),
        ("copper", Material::new(Rgba::rgb(0xe6, 0x8c, 0x5c), 0.30, 0.40)),
        ("silver", Material::new(Rgba::rgb(0xe4, 0xe4, 0xea), 0.20, 0.35)),
        ("iron", Material::new(Rgba::rgb(0x76, 0x7a, 0x80), 0.60, 0.60)),
    ]
}

pub fn material(doc: &Document, name: &str) -> Result<Material, String> {
    if let Some(m) = doc.materials.get(name) {
        return Ok(m.clone());
    }
    builtin_materials()
        .into_iter()
        .find(|(n, _)| *n == name)
        .map(|(_, m)| m)
        .ok_or_else(|| format!("unknown material '{name}'"))
}

pub fn profile_table(doc: &Document, name: &str) -> Result<ProfileTable, String> {
    if let Some(spec) = doc.profiles.get(name) {
        return table_from_spec(spec).map_err(|e| format!("profile '{name}': {e}"));
    }
    builtin_profile(name).ok_or_else(|| format!("unknown profile '{name}'"))
}

/// Material names for pickers: the document's, then built-ins it does not shadow.
pub fn material_names(doc: &Document) -> Vec<String> {
    let mut names: Vec<String> = doc.materials.keys().cloned().collect();
    names.extend(builtin_materials().into_iter().map(|(n, _)| n.to_string()).filter(|n| !doc.materials.contains_key(n)));
    names
}

/// Profile names for pickers: the document's, then built-ins it does not shadow.
pub fn profile_names(doc: &Document) -> Vec<String> {
    let mut names: Vec<String> = doc.profiles.keys().cloned().collect();
    names.extend(BUILTIN_PROFILES.iter().map(|(n, _, _)| n.to_string()).filter(|n| !doc.profiles.contains_key(n)));
    names
}

/// One-line description of a built-in profile, for tooltips.
pub fn profile_blurb(name: &str) -> Option<&'static str> {
    BUILTIN_PROFILES.iter().find(|(n, _, _)| *n == name).map(|(_, blurb, _)| *blurb)
}

// --------------------------------------------------------------------------------------------------------------------
// --------------------------------------------------------------------------------------------------------------------
// --------------------------------------------------------------------------------------------------------------------
// Tests

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::ProfileSpec;

    #[test]
    fn document_definitions_shadow_builtins() {
        let mut doc = Document::new(10.0, 10.0);
        doc.materials.insert("gold".into(), Material::new(Rgba::rgb(1, 2, 3), 0.1, 0.0));
        assert_eq!(material(&doc, "gold").unwrap().color, Rgba::rgb(1, 2, 3));
        assert_eq!(material_names(&doc).iter().filter(|n| *n == "gold").count(), 1);
        doc.profiles.insert("wedge".into(), ProfileSpec { points: vec![[0.0, 0.0], [1.0, 0.3]], smooth: false });
        assert!(profile_table(&doc, "wedge").is_ok());
        assert!(profile_names(&doc).contains(&"wedge".to_string()));
    }

    #[test]
    fn unknown_names_are_errors() {
        let doc = Document::new(10.0, 10.0);
        assert!(material(&doc, "unobtainium").is_err());
        assert!(profile_table(&doc, "nope").is_err());
    }
}
