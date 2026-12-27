use serde::{Deserialize, Serialize};

/// Names of a system in various locales and front-ends.
/// Unknown `nom_xx` fields from the API are silently ignored.
#[derive(Serialize, Deserialize, Debug, Clone, Default)]
pub struct SystemNames {
  #[serde(rename = "nom_ss")]
  pub ss: Option<String>,
  #[serde(rename = "nom_eu")]
  pub eu: Option<String>,
  #[serde(rename = "nom_us")]
  pub us: Option<String>,
  #[serde(rename = "nom_jp")]
  pub jp: Option<String>,
  #[serde(rename = "nom_fr")]
  pub fr: Option<String>,
  #[serde(default, rename = "nom_recalbox")]
  pub recalbox: Option<String>,
  #[serde(default, rename = "nom_retropie")]
  pub retropie: Option<String>,
  #[serde(default, rename = "nom_launchbox")]
  pub launchbox: Option<String>,
  #[serde(default, rename = "nom_hyperspin")]
  pub hyperspin: Option<String>,
  #[serde(default, rename = "noms_commun")]
  pub common: Vec<String>,
}

/// A ScreenScraper system entry as returned by `systemesListe.php`.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct System {
  pub id: String,
  #[serde(rename = "parentid")]
  pub parent_id: Option<String>,
  pub noms: Option<SystemNames>,
  /// Comma-separated list of supported ROM file extensions (e.g. `"bin,gen,md,zip"`).
  pub extensions: Option<String>,
  #[serde(rename = "compagnie")]
  pub company: Option<String>,
  /// System type: `Arcade`, `Console`, `Console Portable`, etc.
  #[serde(rename = "type")]
  pub type_: Option<String>,
  pub datedebut: Option<String>,
  pub datefin: Option<String>,
}

impl System {
  /// Returns the canonical name of the system, trying `nom_ss` then `nom_eu` then `nom_us`.
  pub fn name(&self) -> &str {
    self
      .noms
      .as_ref()
      .and_then(|n| n.ss.as_deref().or(n.eu.as_deref()).or(n.us.as_deref()))
      .unwrap_or("Unknown")
  }

  /// Returns the supported ROM extensions as a slice of `&str`.
  pub fn extensions(&self) -> Vec<&str> {
    self
      .extensions
      .as_deref()
      .map(|e| {
        e.split(',')
          .map(str::trim)
          .filter(|s| !s.is_empty())
          .collect()
      })
      .unwrap_or_default()
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn names(ss: Option<&str>, eu: Option<&str>, us: Option<&str>) -> SystemNames {
    SystemNames {
      ss: ss.map(String::from),
      eu: eu.map(String::from),
      us: us.map(String::from),
      ..SystemNames::default()
    }
  }

  fn system(noms: Option<SystemNames>, extensions: Option<&str>) -> System {
    System {
      id: "1".to_string(),
      parent_id: None,
      noms,
      extensions: extensions.map(String::from),
      company: None,
      type_: None,
      datedebut: None,
      datefin: None,
    }
  }

  #[test]
  fn name_prefers_ss() {
    let s = system(Some(names(Some("SS"), Some("EU"), Some("US"))), None);
    assert_eq!(s.name(), "SS");
  }

  #[test]
  fn name_falls_back_to_eu_when_ss_is_missing() {
    let s = system(Some(names(None, Some("EU"), Some("US"))), None);
    assert_eq!(s.name(), "EU");
  }

  #[test]
  fn name_falls_back_to_us_when_ss_and_eu_are_missing() {
    let s = system(Some(names(None, None, Some("US"))), None);
    assert_eq!(s.name(), "US");
  }

  #[test]
  fn name_is_unknown_when_no_name_is_set() {
    let s = system(Some(names(None, None, None)), None);
    assert_eq!(s.name(), "Unknown");
  }

  #[test]
  fn name_is_unknown_without_noms() {
    assert_eq!(system(None, None).name(), "Unknown");
  }

  #[test]
  fn name_ignores_other_locales() {
    let mut n = names(None, None, None);
    n.fr = Some("FR".to_string());
    n.jp = Some("JP".to_string());
    assert_eq!(system(Some(n), None).name(), "Unknown");
  }

  #[test]
  fn extensions_is_empty_when_none() {
    assert!(system(None, None).extensions().is_empty());
  }

  #[test]
  fn extensions_is_empty_for_an_empty_string() {
    assert!(system(None, Some("")).extensions().is_empty());
  }

  #[test]
  fn extensions_splits_on_commas() {
    let s = system(None, Some("bin,gen,md,zip"));
    assert_eq!(s.extensions(), vec!["bin", "gen", "md", "zip"]);
  }

  #[test]
  fn extensions_trims_whitespace() {
    let s = system(None, Some(" zip , bin"));
    assert_eq!(s.extensions(), vec!["zip", "bin"]);
  }

  #[test]
  fn extensions_drops_empty_entries() {
    let s = system(None, Some("zip,, ,bin,"));
    assert_eq!(s.extensions(), vec!["zip", "bin"]);
  }

  #[test]
  fn deserializes_a_minimal_api_entry_with_unknown_name_fields() {
    let json = r#"{
      "id": "1",
      "noms": { "nom_eu": "Mega Drive", "nom_fr": "MD", "nom_inconnu": "x" },
      "extensions": "bin,md"
    }"#;
    let s: System = serde_json::from_str(json).unwrap();
    assert_eq!(s.name(), "Mega Drive");
    assert_eq!(s.extensions(), vec!["bin", "md"]);
    assert!(s.noms.unwrap().common.is_empty());
  }
}
