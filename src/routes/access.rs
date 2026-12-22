//! Who a request is let in as (docs/api.md, "Routes"): its bearer, and for a key the relation its route asks.

use std::collections::HashMap;

use axum::extract::{MatchedPath, Query, RawPathParams, Request, State};
use axum::http::{StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use super::{Refusal, Shared};
use crate::admission::{Denial, need_of};

/// What a request carries to be let in: the service's token, or a key still to be asked of the account service.
#[derive(Clone)]
enum Credential {
  Token,
  Key(String),
}

// Every request's bearer, refused where it is missing, and where it is not the token and no account service is
// named to take it as a key.
pub(super) async fn bearer(State(served): Shared, mut request: Request, next: Next) -> Response {
  let given = request
    .headers()
    .get(header::AUTHORIZATION)
    .and_then(|value| value.to_str().ok())
    .and_then(|value| value.strip_prefix("Bearer "))
    .map(str::to_owned);

  let credential = match given {
    Some(token) if token == *served.token => Credential::Token,
    Some(key) if served.admission.names_account() => Credential::Key(key),
    Some(_) => {
      return Refusal::new(
        StatusCode::UNAUTHORIZED,
        "unauthorized",
        "The bearer token is not the service's.",
      )
      .into_response();
    }
    None => {
      return Refusal::new(
        StatusCode::UNAUTHORIZED,
        "unauthorized",
        "The request carries no bearer token.",
      )
      .into_response();
    }
  };
  request.extensions_mut().insert(credential);

  next.run(request).await
}

// A key is let in to a route only where its unit holds the relation the route asks: `viewer` for a read and
// `editor` for any other method, on the consumer the path or the query names, or on the kind as a whole.
pub(super) async fn authorize(
  State(served): Shared,
  matched: MatchedPath,
  params: RawPathParams,
  request: Request,
  next: Next,
) -> Response {
  let Some(Credential::Key(key)) = request.extensions().get::<Credential>().cloned() else {
    return next.run(request).await;
  };
  let named = params
    .iter()
    .find(|(name, _)| *name == "consumerName")
    .map(|(_, value)| value.to_owned());
  let consumer = named.or_else(|| {
    Query::<HashMap<String, String>>::try_from_uri(request.uri())
      .ok()
      .and_then(|query| query.0.get("consumerName").cloned())
  });
  let need = need_of(request.method(), matched.as_str(), consumer.as_deref());
  let unregistered = match &need.registers {
    Some(name) => match served.warmer.store().hook_url(name).await {
      Ok(hook) => hook.is_none(),
      Err(error) => return Refusal::from(error).into_response(),
    },
    None => false,
  };

  match served.admission.admit_key(&key, &need, unregistered).await {
    Ok(()) => next.run(request).await,
    Err(Denial::Forbidden) => Refusal::new(
      StatusCode::FORBIDDEN,
      "forbidden",
      "The key is no unit's, or its unit holds no relation to this route.",
    )
    .into_response(),
    Err(Denial::Unchecked(why)) => Refusal::new(
      StatusCode::SERVICE_UNAVAILABLE,
      "not-ready",
      format!("The key could not be checked: {why}."),
    )
    .into_response(),
  }
}
