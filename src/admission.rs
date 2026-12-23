//! Who may call the routes and who a ping is from (docs/api.md, "Access"): the bearer token, which every route
//! takes, and the key of a unit, whose relation to the route's object the account service
//! answers. The warmer's own key goes to a hook with each ping, so a hook knows the call is the warmer's.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

use axum::http::Method;
use bmo_chain::{Chain, Designed, identity_key, read_designed};

use crate::attach;
use serde_json::json;

use crate::settings::SettingsFile;

/// The namespace of the warmer's objects and of its key.
pub const NAMESPACE: &str = "cache-warmer";

/// The relations the warmer's design holds, compiled in.
const RELATIONS: &str = include_str!("../relations.toml");

// How long one call to the account service waits, and how long a declaration waits before it asks again.
const ASK_WAIT: Duration = Duration::from_secs(10);
const DECLARE_PAUSE: Duration = Duration::from_secs(5);

/// The relations of the warmer's `relations.toml`.
pub fn designed() -> Result<Vec<Designed>, String> {
  read_designed(RELATIONS)
}

/// The platform's data root, whose `env/identity` folder holds the units' keys: the one the settings name, else
/// `BMO_DATA_DIR`, else the deployment's own under the home.
pub fn platform_data_root(settings: &SettingsFile) -> Option<PathBuf> {
  settings
    .platform_data_root
    .clone()
    .or_else(|| std::env::var_os("BMO_DATA_DIR").filter(|root| !root.is_empty()).map(PathBuf::from))
    .or_else(|| std::env::home_dir().map(|home| home.join(".local/share/bmo/data")))
}

/// The account service the warmer declares to, asks, and writes a consumer's owner to.
#[derive(Clone)]
pub struct Account {
  chain: Chain,
  address: String,
  token: String,
  data_root: PathBuf,
  http: reqwest::Client,
}

impl Account {
  pub fn new(address: &str, token: &str, data_root: PathBuf) -> Self {
    let address = address.trim_end_matches('/').to_owned();
    let http = bmo_app_transport::apply(reqwest::Client::builder().timeout(ASK_WAIT), &address)
      .build()
      .unwrap_or_default();
    Self {
      chain: Chain::new(&address, token, NAMESPACE, ASK_WAIT)
        .with_road(bmo_app_transport::apply)
        .keyed(identity_key(&data_root, NAMESPACE).ok()),
      address,
      token: token.to_owned(),
      data_root,
      http,
    }
  }

  /// The account service the settings name, asked with the token its file holds; none where no address is
  /// named, and an error where one is and its token or its place for the key cannot be had.
  pub fn of(settings: &SettingsFile) -> Result<Option<Self>, String> {
    let Some(address) =
      settings.account_url.as_deref().map(str::trim).filter(|address| !address.is_empty())
    else {
      return Ok(None);
    };
    let file = settings
      .account_token_file
      .as_deref()
      .ok_or("The settings name `account_url` and no `account_token_file`.")?;
    let token = std::fs::read_to_string(file)
      .map_err(|error| format!("The account service's token {} does not read: {error}.", file.display()))?;
    if token.trim().is_empty() {
      return Err(format!("The account service's token {} holds no token.", file.display()));
    }
    let root = platform_data_root(settings)
      .ok_or("The settings name no `platform_data_root`, and the system names no home folder.")?;
    Ok(Some(Self::new(address, token.trim(), root)))
  }

  /// The warmer's own key, read from the platform's data root.
  pub fn key(&self) -> Result<String, String> {
    identity_key(&self.data_root, NAMESPACE)
  }

  /// The attachment of a warmer listening at `listening`, stated in the background; a failure is returned once to
  /// `said`.
  pub fn attach_in_background(&self, listening: SocketAddr, said: impl Fn(String) + Send + 'static) {
    let account = self.clone();
    tokio::spawn(async move {
      let stated = match account.key() {
        Ok(key) => attach::announce(&account.address, &account.token, &key, listening, DECLARE_PAUSE).await,
        Err(why) => Err(why),
      };
      if let Err(why) = stated {
        said(format!("The attachment was not stated: {why}."));
      }
    });
  }

  /// The warmer's declaration made in the background: its key read, the relations sent as soon as the account
  /// service answers, and a refusal said once, after which it is not asked again. The start waits for none of it.
  pub fn declare_in_background(&self, said: impl Fn(String) + Send + 'static) {
    let account = self.clone();
    tokio::spawn(async move {
      let relations = match designed() {
        Ok(relations) => relations,
        Err(why) => return said(format!("No relation is declared: {why}.")),
      };
      let key = match account.key() {
        Ok(key) => key,
        Err(why) => return said(format!("No relation is declared: {why}.")),
      };
      match account.chain.declare_when_answered(&key, &relations, DECLARE_PAUSE).await {
        Ok(()) => said(format!("{} relations declared to the account service.", relations.len())),
        Err(why) => said(format!("The relations were not declared: {why}.")),
      }
    });
  }

  /// Whether the unit behind `key` holds `relation` on `object`, and which unit it is.
  async fn holds(&self, key: &str, relation: &str, object: &str) -> Result<(Option<String>, bool), Denial> {
    match self.chain.check_caller(key, relation, object, None).await {
      Ok(verdict) => Ok((verdict.caller, verdict.holds)),
      Err(why) => Err(Denial::Unchecked(why)),
    }
  }

  /// `unit` written as the owner of `object`, under the warmer's own key.
  async fn own(&self, unit: &str, object: &str) -> Result<(), Denial> {
    let key = self.key().map_err(Denial::Unchecked)?;
    let said = self
      .http
      .put(format!("{}/relations", self.address))
      .bearer_auth(&self.token)
      .header(bmo_chain::CALLER_KEY, key)
      .json(&json!({ "subject": format!("service:{unit}"), "relation": "owner", "object": object }))
      .send()
      .await
      .map_err(|why| Denial::Unchecked(why.without_url().to_string()))?;
    if said.status().is_success() {
      return Ok(());
    }
    Err(Denial::Unchecked(format!(
      "the account service answered {} to the owner's write",
      said.status().as_u16()
    )))
  }
}

/// What a route asks of the caller: a relation on an object of the warmer's namespace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Need {
  pub relation: &'static str,
  pub object: String,
  /// The consumer a `PUT /consumers/{consumerName}` makes, which a unit with the right to register consumers
  /// may make where none stands by that name.
  pub registers: Option<String>,
}

/// What a route needs, by the pattern it matched: a read asks `viewer` and any other method `editor`, on the
/// consumer the path or the query names, or on the kind as a whole where it names none.
pub fn need_of(method: &Method, pattern: &str, consumer: Option<&str>) -> Need {
  let relation = if method == Method::GET || method == Method::HEAD { "viewer" } else { "editor" };
  let first = pattern.trim_start_matches('/').split('/').next().unwrap_or_default();
  let on_consumer = |name: Option<&str>| format!("cache-warmer/consumer:{}", name.unwrap_or("all"));
  let object = match first {
    "health" => "cache-warmer/health:root".to_owned(),
    "events" => "cache-warmer/event:all".to_owned(),
    "round" => "cache-warmer/round:root".to_owned(),
    "passes" => "cache-warmer/pass:root".to_owned(),
    _ => on_consumer(consumer),
  };
  let registers = (method == Method::PUT && pattern == "/consumers/{consumerName}")
    .then(|| consumer.map(str::to_owned))
    .flatten();
  Need {
    relation,
    object,
    registers,
  }
}

/// Why a call is not admitted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Denial {
  /// A key the account service does not know, or one that does not hold the relation: 403.
  Forbidden,
  /// The account service did not answer, so nothing is allowed: 503.
  Unchecked(String),
}

/// What admits a key: the account service where one is named.
#[derive(Clone)]
pub struct Admission {
  account: Option<Account>,
}

impl Admission {
  pub fn new(account: Option<Account>) -> Self {
    Self { account }
  }

  /// Whether an account service is named, so a bearer that is not the token is taken as a key.
  pub fn names_account(&self) -> bool {
    self.account.is_some()
  }

  /// Whether the unit behind `key` holds the relation the route asks. Where the route registers a consumer
  /// that does not stand yet (`unregistered`), a unit with the right to register consumers is let in and
  /// written as the consumer's owner, so it holds the consumer from then on.
  pub async fn admit_key(&self, key: &str, need: &Need, unregistered: bool) -> Result<(), Denial> {
    let Some(account) = &self.account else {
      return Err(Denial::Forbidden);
    };
    let (_, holds) = account.holds(key, need.relation, &need.object).await?;
    if holds {
      return Ok(());
    }
    let Some(consumer) = need.registers.as_deref().filter(|_| unregistered) else {
      return Err(Denial::Forbidden);
    };
    let (unit, may_register) = account.holds(key, "editor", "cache-warmer/registry:root").await?;
    match unit {
      Some(unit) if may_register => account.own(&unit, &format!("cache-warmer/consumer:{consumer}")).await,
      _ => Err(Denial::Forbidden),
    }
  }
}
