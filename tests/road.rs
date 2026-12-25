//! The road a call takes within one machine (`docs/api.md`, 「The service」 and 「The ping hook」):
//! the warmer answers both its address and the socket beside its port, a caller of a same-host
//! service takes that service's socket where one answers beside its port, and its pings travel the
//! hook's socket the same way.

use crate::fixtures;

use std::sync::{Arc, Mutex};

use axum::routing::{get, post};
use axum::{Json, Router};
use bmo_app_testing::call_takes_the_socket;
use bmo_cache_warmer::client::WarmerClient;
use bmo_cache_warmer::pass::Warmer;
use bmo_cache_warmer::policy::Policy;
use bmo_cache_warmer::wire::Health;
use fixtures::{NOW, TestClock, line, store};

/// The warmer's road: a stand-in service answering the health route on one road and naming it by.
fn health_road(said: &'static str) -> Router {
  Router::new().route(
    "/health",
    get(move || async move {
      Json(Health {
        ready: true,
        reason: None,
        version: said.to_owned(),
      })
    }),
  )
}

/// A consumer's road: a stand-in hook recording which road a ping arrived on and answering warmed.
fn hook_road(heard: Arc<Mutex<String>>, said: &'static str) -> Router {
  Router::new().route(
    "/ping",
    post(move || {
      let heard = heard.clone();
      async move {
        *heard.lock().expect("the road log") = said.to_owned();
        axum::http::StatusCode::NO_CONTENT
      }
    }),
  )
}

async fn client_answered_by(base: String) -> Vec<String> {
  let client = WarmerClient::new(&base, "a-token").expect("the address reads");

  vec![client.health().await.expect("the service answered").version]
}

#[tokio::test]
async fn a_call_to_the_warmer_with_a_socket_beside_its_port_is_answered_on_that_socket() {
  call_takes_the_socket(health_road, client_answered_by).await;
}

#[tokio::test]
async fn a_ping_to_a_hook_with_a_socket_beside_its_port_travels_that_socket() {
  let heard = Arc::new(Mutex::new(String::new()));
  let router = |said| hook_road(heard.clone(), said);
  let seen = heard.clone();

  call_takes_the_socket(router, |base| async move {
    let (_dir, store) = store().await;
    let clock = Arc::new(TestClock::at(NOW));
    store.put_consumer("alpha", &format!("{base}/ping"), NOW).await.expect("the consumer");
    store.put_target("alpha", "first", &line("session")).await.expect("a target");
    let warmer = Warmer::open(store, Policy::builtin().expect("the policy"), clock)
      .await
      .expect("a warmer");
    warmer.pass(None).await.expect("a pass");

    vec![seen.lock().expect("the road log").clone()]
  })
  .await;
}
