//! The account service named in settings that lack it: each missing key appended, a set one kept.

use std::fs;
use std::path::Path;

use serde_json::Value;

use crate::settings::SettingsFile;

/// Fills the account service's keys the settings lack from the data root, and says each thing done or left.
pub fn fill(file: &Path, data_root: &Path) -> Result<Vec<String>, String> {
  let shown = file.display();
  if !file.exists() {
    return Ok(vec![format!("No settings file stands at {shown}.")]);
  }
  let held = SettingsFile::read(file)?;
  let token_file = data_root.join("env/web.token");
  let token = fs::metadata(&token_file).is_ok_and(|file| file.len() > 0);
  let mut added = Vec::new();

  if held.account_url.is_none() {
    let Some(address) = web_address(data_root) else {
      return Ok(vec!["`account_url` is left unset: env/web.env names no WEB_ADDRESS.".into()]);
    };
    if held.account_token_file.is_none() && !token {
      return Ok(vec!["`account_url` is left unset: env/web.token holds no token.".into()]);
    }
    added.push(("account_url", address));
  }
  if held.account_token_file.is_none() && token {
    added.push(("account_token_file", token_file.display().to_string()));
  }
  if held.platform_data_root.is_none() {
    added.push(("platform_data_root", data_root.display().to_string()));
  }
  if added.is_empty() {
    return Ok(Vec::new());
  }
  append(file, &added).map_err(|why| format!("The settings file {shown} cannot be written: {why}."))?;
  Ok(added.iter().map(|(key, _)| format!("`{key}` is added to {shown}.")).collect())
}

/// The keys written after the file's own text, through a temporary file that replaces it whole.
fn append(file: &Path, added: &[(&str, String)]) -> Result<(), String> {
  let failed = |why: std::io::Error| why.to_string();
  let target = file.canonicalize().map_err(failed)?;
  let mut text = fs::read_to_string(&target).map_err(failed)?;
  if !text.is_empty() && !text.ends_with('\n') {
    text.push('\n');
  }
  for (key, value) in added {
    // A JSON string is a TOML basic string.
    text.push_str(&format!("{key} = {}\n", Value::from(value.as_str())));
  }
  toml::from_str::<SettingsFile>(&text).map_err(|why| why.to_string())?;
  let temporary = target.with_extension("toml.new");
  let mode = fs::metadata(&target).map_err(failed)?.permissions();
  fs::write(&temporary, text).map_err(failed)?;
  fs::set_permissions(&temporary, mode).map_err(failed)?;
  fs::rename(&temporary, &target).map_err(failed)
}

/// The account service's address as the console's env file under the data root gives it.
fn web_address(data_root: &Path) -> Option<String> {
  let text = fs::read_to_string(data_root.join("env/web.env")).ok()?;
  let (_, value) = text
    .lines()
    .rev()
    .filter_map(|line| line.split_once('='))
    .find(|(key, _)| key.trim() == "WEB_ADDRESS")?;
  Some(value.trim().to_owned()).filter(|address| !address.is_empty())
}
