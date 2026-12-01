//! The road a call takes within one machine (`docs/api.md`, 「The service」 and 「The ping hook」):
//! the warmer answers both its address and the socket beside its port, a caller of a same-host
//! service takes that service's socket where one answers beside its port, and its pings travel the
//! hook's socket the same way.

use crate::fixtures;

use std::sync::{Arc, Mutex};

use axum::routing::{get, post};
use axum::{Json, Router};
use bmo_cache_warmer::client::WarmerClient;
use bmo_cache_warmer::pass::Warmer;
use bmo_cache_warmer::policy::Policy;
use bmo_cache_warmer::wire::Health;
use fixtures::{NOW, TestClock, line, store};
use tokio::net::TcpListener;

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

/// A listener of its own on this machine's loopback, and where its address is called.
async fn loopback() -> (TcpListener, String) {
  let listener = TcpListener::bind("127.0.0.1:0").await.expect("a loopback port");
  let base = format!("http://{}", listener.local_addr().expect("the port's address"));
  (listener, base)
}

/// Takes away the socket path where one stands, so nothing answers beside the port.
fn clear(base: &str) {
  if let Some(standing) = bmo_app_transport::path_for(base) {
    let _ = std::fs::remove_file(standing);
  }
}

async fn answered_by(base: &str) -> String {
  let plain = bmo_app_transport::client(base).expect("a client for the address");
  let answered: Health = plain
    .get(format!("{base}/health"))
    .send()
    .await
    .expect("the service answered")
    .json()
    .await
    .expect("the answer reads");
  answered.version
}

async fn client_answered_by(base: &str) -> String {
  let client = WarmerClient::new(base, "a-token").expect("the address reads");
  client.health().await.expect("the service answered").version
}

#[tokio::test]
async fn a_call_to_the_warmer_with_a_socket_beside_its_port_is_answered_on_that_socket() {
  let (listener, base) = loopback().await;
  // The road is answered by the listener, the path kept by its standing: the test serves on the
  // one and clears the other when its own assertions have run.
  let sockets = bmo_app_transport::beside(&listener);
  let (on_socket, standing) = sockets.into_iter().next().expect("the socket beside the port").into_parts();
  let over_address = tokio::spawn(async move { axum::serve(listener, health_road("address")).await });
  let over_socket = tokio::spawn(async move { axum::serve(on_socket, health_road("socket")).await });

  let said = answered_by(&base).await;
  let said_by_client = client_answered_by(&base).await;

  assert_eq!(said, "socket", "the call reached the warmer by its socket");
  assert_eq!(said_by_client, "socket", "the published client takes the same road");
  over_address.abort();
  over_socket.abort();
  drop(standing);
}

#[tokio::test]
async fn a_call_to_the_warmer_with_no_socket_beside_its_port_is_answered_on_its_address() {
  let (listener, base) = loopback().await;
  clear(&base);
  let over_address = tokio::spawn(async move { axum::serve(listener, health_road("address")).await });

  let said = answered_by(&base).await;
  let said_by_client = client_answered_by(&base).await;

  assert_eq!(said, "address", "with no socket the address carries the call");
  assert_eq!(said_by_client, "address", "the published client keeps the address too");
  over_address.abort();
}

#[tokio::test]
async fn a_ping_to_a_hook_with_a_socket_beside_its_port_travels_that_socket() {
  let (listener, base) = loopback().await;
  let heard = Arc::new(Mutex::new(String::new()));
  let sockets = bmo_app_transport::beside(&listener);
  let (on_socket, standing) = sockets.into_iter().next().expect("the socket beside the port").into_parts();
  let (heard_address, heard_socket) = (heard.clone(), heard.clone());
  let over_address =
    tokio::spawn(async move { axum::serve(listener, hook_road(heard_address, "address")).await });
  let over_socket =
    tokio::spawn(async move { axum::serve(on_socket, hook_road(heard_socket, "socket")).await });

  let (_dir, store) = store().await;
  let clock = Arc::new(TestClock::at(NOW));
  store.put_consumer("alpha", &format!("{base}/ping"), NOW).await.expect("the consumer");
  store.put_target("alpha", "first", &line("session")).await.expect("a target");
  let warmer = Warmer::open(store, Policy::builtin().expect("the policy"), clock)
    .await
    .expect("a warmer");
  warmer.pass(None).await.expect("a pass");

  let said = heard.lock().expect("the road log").clone();
  assert_eq!(said, "socket", "the ping reached the hook by its socket");
  over_address.abort();
  over_socket.abort();
  drop(standing);
}

#[tokio::test]
async fn a_ping_to_a_hook_with_no_socket_beside_its_port_travels_its_address() {
  let (listener, base) = loopback().await;
  clear(&base);
  let heard = Arc::new(Mutex::new(String::new()));
  let heard_address = heard.clone();
  let over_address =
    tokio::spawn(async move { axum::serve(listener, hook_road(heard_address, "address")).await });

  let (_dir, store) = store().await;
  let clock = Arc::new(TestClock::at(NOW));
  store.put_consumer("alpha", &format!("{base}/ping"), NOW).await.expect("the consumer");
  store.put_target("alpha", "first", &line("session")).await.expect("a target");
  let warmer = Warmer::open(store, Policy::builtin().expect("the policy"), clock)
    .await
    .expect("a warmer");
  warmer.pass(None).await.expect("a pass");

  let said = heard.lock().expect("the road log").clone();
  assert_eq!(said, "address", "with no socket the address carries the ping");
  over_address.abort();
}
