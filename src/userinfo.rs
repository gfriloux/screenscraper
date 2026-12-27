use serde::{Deserialize, Deserializer, Serialize};

fn parse_str_u32<'de, D>(d: D) -> Result<u32, D::Error>
where
  D: Deserializer<'de>,
{
  let s: String = String::deserialize(d)?;
  s.parse::<u32>().map_err(serde::de::Error::custom)
}

fn parse_opt_str_u32<'de, D>(d: D) -> Result<Option<u32>, D::Error>
where
  D: Deserializer<'de>,
{
  let opt: Option<String> = Option::deserialize(d)?;
  match opt {
    None => Ok(None),
    Some(s) if s.is_empty() => Ok(None),
    Some(s) => s.parse::<u32>().map(Some).map_err(serde::de::Error::custom),
  }
}

#[derive(Serialize, Deserialize, Debug)]
pub struct UserInfo {
  pub id: String,
  pub numid: Option<String>,
  pub niveau: String,
  pub contribution: String,
  pub uploadsysteme: String,
  pub uploadinfos: String,
  pub romasso: String,
  pub uploadmedia: String,
  pub propositionok: Option<String>,
  pub propositionko: Option<String>,
  pub quotarefu: Option<String>,
  #[serde(deserialize_with = "parse_str_u32")]
  pub maxthreads: u32,
  #[serde(deserialize_with = "parse_str_u32")]
  pub maxdownloadspeed: u32,
  #[serde(default, deserialize_with = "parse_opt_str_u32")]
  pub requeststoday: Option<u32>,
  #[serde(default, deserialize_with = "parse_opt_str_u32")]
  pub requestskotoday: Option<u32>,
  #[serde(default, deserialize_with = "parse_opt_str_u32")]
  pub maxrequestspermin: Option<u32>,
  #[serde(default, deserialize_with = "parse_opt_str_u32")]
  pub maxrequestsperday: Option<u32>,
  #[serde(default, deserialize_with = "parse_opt_str_u32")]
  pub maxrequestskoperday: Option<u32>,
  pub visites: String,
  pub datedernierevisite: String,
  pub favregion: String,
}

#[cfg(test)]
mod tests {
  use super::*;

  /// A full `ssuser` object; `extra` is spliced in as additional members.
  fn user_json(maxthreads: &str, extra: &str) -> String {
    format!(
      r#"{{
        "id": "u", "niveau": "1", "contribution": "0", "uploadsysteme": "0",
        "uploadinfos": "0", "romasso": "0", "uploadmedia": "0",
        "maxthreads": {maxthreads}, "maxdownloadspeed": "2048",
        "visites": "1", "datedernierevisite": "2026-01-01", "favregion": "fr"
        {extra}
      }}"#
    )
  }

  fn parse(json: &str) -> Result<UserInfo, serde_json::Error> {
    serde_json::from_str(json)
  }

  #[test]
  fn numeric_strings_are_parsed() {
    let u = parse(&user_json(r#""3""#, "")).unwrap();
    assert_eq!(u.maxthreads, 3);
    assert_eq!(u.maxdownloadspeed, 2048);
  }

  #[test]
  fn optional_fields_default_to_none_when_absent() {
    let u = parse(&user_json(r#""3""#, "")).unwrap();
    assert_eq!(u.requeststoday, None);
    assert_eq!(u.maxrequestsperday, None);
  }

  #[test]
  fn optional_numeric_strings_are_parsed() {
    let u = parse(&user_json(
      r#""3""#,
      r#", "requeststoday": "12", "maxrequestspermin": "4096""#,
    ))
    .unwrap();
    assert_eq!(u.requeststoday, Some(12));
    assert_eq!(u.maxrequestspermin, Some(4096));
  }

  #[test]
  fn optional_empty_string_and_null_are_none() {
    let u = parse(&user_json(
      r#""3""#,
      r#", "requeststoday": "", "requestskotoday": null"#,
    ))
    .unwrap();
    assert_eq!(u.requeststoday, None);
    assert_eq!(u.requestskotoday, None);
  }

  #[test]
  fn malformed_required_number_is_an_error() {
    let err = parse(&user_json(r#""not a number""#, "")).unwrap_err();
    assert!(err.to_string().contains("invalid digit"), "got: {err}");
  }

  #[test]
  fn negative_or_overflowing_required_number_is_an_error() {
    assert!(parse(&user_json(r#""-1""#, "")).is_err());
    assert!(parse(&user_json(r#""4294967296""#, "")).is_err());
  }

  #[test]
  fn empty_required_number_is_an_error() {
    assert!(parse(&user_json(r#""""#, "")).is_err());
  }

  #[test]
  fn required_number_given_as_json_number_is_an_error() {
    // The API sends strings; a bare number is not silently accepted.
    assert!(parse(&user_json("3", "")).is_err());
  }

  #[test]
  fn malformed_optional_number_is_an_error_not_a_default() {
    for field in ["requeststoday", "requestskotoday", "maxrequestspermin"] {
      let json = user_json(r#""3""#, &format!(r#", "{field}": "abc""#));
      let err = parse(&json).unwrap_err();
      assert!(err.to_string().contains("invalid digit"), "{field}: {err}");
    }
  }

  #[test]
  fn negative_optional_number_is_an_error() {
    let json = user_json(r#""3""#, r#", "maxrequestsperday": "-5""#);
    assert!(parse(&json).is_err());
  }
}
