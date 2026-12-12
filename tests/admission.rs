//! Who may call the warmer and who a ping is from: its `relations.toml` read and declared under its key, a key
//! admitted by the relation its unit holds, a registering unit written as its consumer's owner, the token still
//! taken, nothing let through where the account service cannot be asked, and a ping sent under the warmer's key.

use crate::fixtures;

use std::path::Path;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::routing::post;
use bmo_cache_warmer::admission::{Account, Admission, designed, need_of};
use bmo_cache_warmer::clock::Clock;
use bmo_cache_warmer::pass::Warmer;
use bmo_cache_warmer::policy::Policy;
use bmo_cache_warmer::routes::router_admitting;
use fixtures::account::Account as StandIn;
use fixtures::{NOW, TestClock, line, store};
use reqwest::Method as Call;
use serde_json::{Value, json};
use tokio::net::TcpListener;

const TOKEN: &str = "a-test-token";
const OBJECT_RELATIONS: [&str; 6] = ["owner", "editor", "viewer", "member", "admin", "act_for"];
const KIND_RELATIONS: [&str; 4] = ["viewer", "editor", "member", "act_for"];

#[test]
fn every_line_stands_inside_the_warmers_namespace_with_a_subject_the_account_service_takes() {
  let lines = designed().expect("the relations read");
  assert!(!lines.is_empty());
  for line in &lines {
    assert!(line.object.starts_with("cache-warmer/"), "{} is outside the namespace", line.object);
    assert!(!line.why.trim().is_empty(), "{} has no why", line.object);
    assert!(OBJECT_RELATIONS.contains(&line.relation.as_str()), "{} is no relation", line.relation);
    let subject = line.subject.as_str();
    let allowed = subject.starts_with("service:")
      || subject.starts_with("cache-warmer/")
      || ["public:anyone", "user:*", "system:root"].contains(&subject);
    assert!(allowed, "{subject} is no subject a unit may declare");
    if line.object.ends_with(":*") {
      assert!(KIND_RELATIONS.contains(&line.relation.as_str()), "{} on a whole kind", line.relation);
    }
  }
}

#[test]
fn every_route_asks_an_object_the_lines_give_to_someone() {
  let lines = designed().unwrap();
  let routes = [
    (Method::GET, "/health"),
    (Method::GET, "/events"),
    (Method::GET, "/consumers"),
    (Method::PUT, "/consumers/{consumerName}"),
    (Method::PUT, "/consumers/{consumerName}/groups/{groupName}"),
    (Method::DELETE, "/consumers/{consumerName}/groups/{groupName}"),
    (Method::GET, "/targets"),
    (Method::PUT, "/consumers/{consumerName}/targets/{targetName}"),
    (Method::DELETE, "/consumers/{consumerName}/targets/{targetName}"),
    (Method::POST, "/consumers/{consumerName}/targets/{targetName}/uses"),
    (Method::GET, "/consumers/{consumerName}/subjects"),
    (Method::PATCH, "/consumers/{consumerName}/subjects/{subjectName}"),
    (Method::GET, "/round"),
    (Method::PATCH, "/round"),
    (Method::POST, "/passes"),
  ];
  for (method, pattern) in routes {
    let need = need_of(&method, pattern, Some("a"));
    let kind = need.object.rsplit_once(':').map(|(kind, _)| format!("{kind}:*")).unwrap();
    let given = lines.iter().any(|line| {
      (line.object == kind || line.object == need.object)
        && (line.relation == need.relation || (need.relation == "viewer" && line.relation == "editor"))
    });
    assert!(
      given,
      "{method} {pattern} asks {} on {}, which no line gives",
      need.relation, need.object
    );
  }
  let creating = need_of(&Method::PUT, "/consumers/{consumerName}", Some("a"));
  assert_eq!(creating.registers.as_deref(), Some("a"));
  assert!(
    lines
      .iter()
      .any(|line| line.relation == "editor" && line.object == "cache-warmer/registry:*")
  );
  assert_eq!(need_of(&Method::GET, "/targets", None).object, "cache-warmer/consumer:all");
  assert_eq!(need_of(&Method::GET, "/targets", Some("b")).object, "cache-warmer/consumer:b");
}

/// The warmer's service on a loopback port, admitting keys by the account service at `address`.
struct Served {
  base: String,
  warmer: Arc<Warmer>,
  http: reqwest::Client,
  data_root: tempfile::TempDir,
  _dir: tempfile::TempDir,
}

async fn served(address: &str) -> Served {
  let root = tempfile::tempdir().unwrap();
  let (dir, store) = store().await;
  let clock = Arc::new(TestClock::at(NOW));
  // The unit's key stands before the service starts, as the identity step makes it.
  give_key(root.path(), "key-warmer");
  let account = Account::new(address, "account-token", root.path().to_path_buf());
  let warmer = Warmer::open(store, Policy::builtin().unwrap(), clock)
    .await
    .unwrap()
    .with_account(account.clone());
  let warmer = Arc::new(warmer);
  let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
  let base = format!("http://{}", listener.local_addr().unwrap());
  let app = router_admitting(warmer.clone(), TOKEN, Admission::new(Some(account)));
  tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
  Served {
    base,
    warmer,
    http: reqwest::Client::builder().no_proxy().build().unwrap(),
    data_root: root,
    _dir: dir,
  }
}

/// The key of the warmer written where the platform's data root keeps it.
fn give_key(root: &Path, key: &str) {
  std::fs::create_dir_all(root.join("env/identity")).unwrap();
  std::fs::write(root.join("env/identity/cache-warmer.token"), format!("{key}\n")).unwrap();
}

impl Served {
  async fn call(&self, method: Call, path: &str, bearer: &str, body: Option<Value>) -> (u16, Value) {
    let mut request = self.http.request(method, format!("{}{path}", self.base)).bearer_auth(bearer);
    if let Some(body) = body {
      request = request.json(&body);
    }
    let answer = request.send().await.unwrap();
    let status = answer.status().as_u16();
    let text = answer.text().await.unwrap();
    (status, if text.is_empty() { Value::Null } else { serde_json::from_str(&text).unwrap() })
  }
}

const HOOK: &str = "http://[::1]:1/ping";

#[tokio::test]
async fn the_warmer_declares_its_relations_under_its_key() {
  let account = StandIn::stand(&[]).await;
  let root = tempfile::tempdir().unwrap();
  give_key(root.path(), "key-warmer");
  Account::new(&account.address, "account-token", root.path().to_path_buf()).declare_in_background(|_| {});
  let declared = account.declaration().await;
  assert_eq!(declared.key, "key-warmer");
  assert_eq!(declared.bearer, "Bearer account-token");
  let own: Vec<Value> = designed()
    .unwrap()
    .into_iter()
    .map(|line| json!({ "subject": line.subject, "relation": line.relation, "object": line.object, "why": line.why }))
    .collect();
  assert_eq!(declared.lines, own);
}

#[tokio::test]
async fn a_key_is_admitted_by_the_relation_its_unit_declared_and_refused_without_it() {
  let account = StandIn::stand(&[
    ("key-web", "web"),
    ("key-receiver", "receiver"),
    ("key-other", "agent-a"),
    ("key-warmer", "cache-warmer"),
  ])
  .await;
  let served = served(&account.address).await;
  let root = tempfile::tempdir().unwrap();
  give_key(root.path(), "key-warmer");
  Account::new(&account.address, "account-token", root.path().to_path_buf()).declare_in_background(|_| {});
  account.declaration().await;

  let (status, _) = served.call(Call::GET, "/consumers", "key-web", None).await;
  assert_eq!(status, 200, "a unit holding viewer on every consumer lists them");
  let (status, said) = served.call(Call::GET, "/consumers", "key-unknown", None).await;
  assert_eq!((status, said["code"].as_str()), (403, Some("forbidden")), "a key no unit owns");
  let (status, said) = served.call(Call::GET, "/consumers", "key-other", None).await;
  assert_eq!((status, said["code"].as_str()), (403, Some("forbidden")), "a unit holding no relation");
  let (status, said) = served
    .call(Call::PATCH, "/round", "key-receiver", Some(json!({ "running": false })))
    .await;
  assert_eq!(
    (status, said["code"].as_str()),
    (403, Some("forbidden")),
    "a registering unit does not stop the round"
  );
  let (status, _) = served.call(Call::PATCH, "/round", "key-web", Some(json!({ "running": true }))).await;
  assert_eq!(status, 200, "an editor of the round changes it");
  let (status, said) = served.call(Call::GET, "/health", "key-web", None).await;
  assert_eq!(
    (status, said["code"].as_str()),
    (403, Some("forbidden")),
    "the console has no line on the health"
  );
  let (status, _) = served.call(Call::GET, "/health", TOKEN, None).await;
  assert_eq!(status, 200, "the token needs no one asked");
  let bare = served.http.get(format!("{}/consumers", served.base)).send().await.unwrap();
  assert_eq!(bare.status().as_u16(), 401, "no credential at all");

  assert!(
    account.checks().iter().all(|check| check["askedUnder"] == "key-warmer"),
    "every check names the unit asking under its key"
  );

  let asked: Vec<(Value, Value, Value)> = account
    .checks()
    .into_iter()
    .map(|check| (check["key"].clone(), check["relation"].clone(), check["object"].clone()))
    .collect();
  assert_eq!(
    asked,
    [
      (json!("key-web"), json!("viewer"), json!("cache-warmer/consumer:all")),
      (json!("key-unknown"), json!("viewer"), json!("cache-warmer/consumer:all")),
      (json!("key-other"), json!("viewer"), json!("cache-warmer/consumer:all")),
      (json!("key-receiver"), json!("editor"), json!("cache-warmer/round:root")),
      (json!("key-web"), json!("editor"), json!("cache-warmer/round:root")),
      (json!("key-web"), json!("viewer"), json!("cache-warmer/health:root")),
    ]
  );
}

#[tokio::test]
async fn a_registering_unit_is_written_as_the_owner_of_its_consumer_and_holds_it_alone() {
  let account =
    StandIn::stand(&[("key-web", "web"), ("key-receiver", "receiver"), ("key-warmer", "cache-warmer")])
      .await;
  let served = served(&account.address).await;
  give_key(served.data_root.path(), "key-warmer");
  let root = tempfile::tempdir().unwrap();
  give_key(root.path(), "key-warmer");
  Account::new(&account.address, "account-token", root.path().to_path_buf()).declare_in_background(|_| {});
  account.declaration().await;

  let (status, _) = served
    .call(Call::PUT, "/consumers/alpha", "key-receiver", Some(json!({ "url": HOOK })))
    .await;
  assert_eq!(status, 201, "a unit that may register makes a consumer");
  assert_eq!(
    account.written(),
    [json!({
      "subject": "service:receiver", "relation": "owner", "object": "cache-warmer/consumer:alpha",
      "writtenUnder": "key-warmer"
    })]
  );
  let target = json!({ "ttlMs": 3_600_000, "idleMs": 2_400_000 });
  let (status, said) = served
    .call(Call::PUT, "/consumers/alpha/targets/t", "key-receiver", Some(target.clone()))
    .await;
  assert_eq!(status, 201, "the owner registers a target: {said}");

  // A consumer the token made has no owner: the unit that registers consumers does not hold it.
  served.warmer.store().put_consumer("beta", HOOK, NOW).await.unwrap();
  let (status, said) =
    served.call(Call::PUT, "/consumers/beta/targets/t", "key-receiver", Some(target)).await;
  assert_eq!((status, said["code"].as_str()), (403, Some("forbidden")));
  let (status, said) = served
    .call(Call::PUT, "/consumers/beta", "key-receiver", Some(json!({ "url": HOOK })))
    .await;
  assert_eq!(
    (status, said["code"].as_str()),
    (403, Some("forbidden")),
    "a standing consumer is not made over"
  );
  let (status, said) = served.call(Call::GET, "/targets?consumerName=beta", "key-receiver", None).await;
  assert_eq!((status, said["code"].as_str()), (403, Some("forbidden")));
  let (status, _) = served.call(Call::GET, "/targets?consumerName=alpha", "key-receiver", None).await;
  assert_eq!(status, 200);
  assert_eq!(account.written().len(), 1, "nothing else was written");
}

#[tokio::test]
async fn nothing_is_let_through_where_the_account_service_does_not_answer() {
  let served = served("http://127.0.0.1:1").await;
  let (status, said) = served.call(Call::GET, "/consumers", "key-web", None).await;
  assert_eq!((status, said["code"].as_str()), (503, Some("not-ready")));
  let (status, _) = served.call(Call::GET, "/consumers", TOKEN, None).await;
  assert_eq!(status, 200, "the token needs no account service");
}

#[tokio::test]
async fn a_service_naming_no_account_service_takes_the_token_alone() {
  let (_dir, warmer, _clock) = fixtures::warmer().await;
  let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
  let base = format!("http://{}", listener.local_addr().unwrap());
  let app = router_admitting(warmer, TOKEN, Admission::standalone());
  tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
  let key = reqwest::Client::new()
    .get(format!("{base}/consumers"))
    .bearer_auth("key-web")
    .send()
    .await
    .unwrap();
  assert_eq!(key.status().as_u16(), 401);
}

/// What the fake consumer's hook heard: the bearer each ping carried.
type Heard = Arc<Mutex<Vec<Option<String>>>>;

async fn hook(State(heard): State<Heard>, headers: HeaderMap) -> StatusCode {
  let bearer = headers
    .get(header::AUTHORIZATION)
    .and_then(|value| value.to_str().ok())
    .map(str::to_owned);
  heard.lock().unwrap().push(bearer);
  StatusCode::NO_CONTENT
}

async fn pinged(account: Option<Account>) -> Vec<Option<String>> {
  let (_dir, store) = store().await;
  let clock = Arc::new(TestClock::at(NOW));
  let heard: Heard = Arc::default();
  let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
  let url = format!("http://{}/ping", listener.local_addr().unwrap());
  let app = Router::new().route("/ping", post(hook)).with_state(heard.clone());
  tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
  store.put_consumer("alpha", &url, clock.now()).await.unwrap();
  store.put_target("alpha", "line", &line("line")).await.unwrap();
  let warmer = Warmer::open(store, Policy::builtin().unwrap(), clock).await.unwrap();
  let warmer = match account {
    Some(account) => warmer.with_account(account),
    None => warmer,
  };
  warmer.pass(None).await.unwrap();
  heard.lock().unwrap().clone()
}

#[tokio::test]
async fn a_ping_carries_the_warmers_key_where_an_account_service_is_named() {
  let root = tempfile::tempdir().unwrap();
  give_key(root.path(), "key-warmer");
  let account = Account::new("http://127.0.0.1:1", "account-token", root.path().to_path_buf());
  assert_eq!(pinged(Some(account)).await, [Some("Bearer key-warmer".to_owned())]);
  assert_eq!(pinged(None).await, [None], "a warmer naming none sends no key");
}
