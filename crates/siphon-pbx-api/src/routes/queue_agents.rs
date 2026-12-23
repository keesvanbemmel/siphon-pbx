//! `/queues/{id}/agents`: who is logged in to a queue or on a break, and changing it.
//!
//! Logging in is for the members whose settings say they do (`dynamic`); a break is for any. A session in the queues section or an API token with
//! `queues:agents` reaches the organisation's own routes, and an operator (or their token with that scope) the same
//! at the operator address. Nothing else of a queue is reachable here.

use axum::Json;
use axum::extract::{FromRequestParts, Path, State};
use axum::http::header;
use axum::http::request::Parts;
use serde::Deserialize;
use siphon_pbx_core::api_tokens::{Scope, TokenGrant};
use siphon_pbx_core::audit::{Actor, Author};
use siphon_pbx_core::queue_agents::{self, AgentChange, AgentLogin};
use siphon_pbx_core::{TenantId, tenants};
use siphon_pbx_flow::ids::{ExtensionId, QueueId};

use crate::AppState;
use crate::error::{ApiError, ApiResult};
use crate::routes::operator::organisation_id;
use crate::routes::placed_calls::token_with;
use crate::section;
use crate::session::{Acting, ApiJson, CurrentOperator};
use crate::site::TenantSite;

/// Whoever may read and change who is logged in. A request presenting `Authorization` is decided by the token
/// alone, never by a cookie beside it.
pub enum ManagingAgents {
    Session(Acting<section::Queues>),
    Token { tenant: TenantId, grant: TokenGrant },
}

impl ManagingAgents {
    fn organisation(&self) -> &TenantId {
        match self {
            Self::Session(acting) => acting.organisation(),
            Self::Token { tenant, .. } => tenant,
        }
    }

    /// Who the audit log records the change as: the account, or the token.
    fn author(&self) -> Author<'_> {
        match self {
            Self::Session(acting) => Author::Account(acting.audit_actor()),
            Self::Token { grant, .. } => Author::Token(grant),
        }
    }
}

impl FromRequestParts<AppState> for ManagingAgents {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        if parts.headers.contains_key(header::AUTHORIZATION) {
            let TenantSite(tenant) = TenantSite::from_request_parts(parts, state).await?;
            let grant = token_with(
                state,
                &tenant,
                &parts.headers,
                Scope::QueuesAgents,
                "manage the queues' agents",
            )
            .await?;
            return Ok(Self::Token { tenant, grant });
        }
        Ok(Self::Session(
            Acting::<section::Queues>::from_request_parts(parts, state).await?,
        ))
    }
}

/// What an agent's state in the queue should be. What is left out stays as it is.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentUpdate {
    #[serde(default)]
    logged_in: Option<bool>,
    #[serde(default)]
    paused: Option<bool>,
    #[serde(default)]
    reason: Option<String>,
}

impl From<AgentUpdate> for AgentChange {
    fn from(update: AgentUpdate) -> Self {
        Self {
            logged_in: update.logged_in,
            paused: update.paused,
            reason: update.reason,
        }
    }
}

/// `GET /queues/{id}/agents`: the queue's phones, which are logged in and which are on a break.
pub async fn list(
    State(state): State<AppState>,
    managing: ManagingAgents,
    Path(queue): Path<String>,
) -> ApiResult<Json<Vec<AgentLogin>>> {
    let queue = QueueId::from(queue);
    Ok(Json(
        queue_agents::list(&state.database, managing.organisation(), &queue).await?,
    ))
}

/// `PUT /queues/{id}/agents/{number}`: log an agent in or out, or start or end their break.
pub async fn set(
    State(state): State<AppState>,
    managing: ManagingAgents,
    Path((queue, number)): Path<(String, String)>,
    ApiJson(update): ApiJson<AgentUpdate>,
) -> ApiResult<Json<AgentLogin>> {
    Ok(Json(
        queue_agents::set(
            &state.database,
            managing.author(),
            managing.organisation(),
            &QueueId::from(queue),
            &ExtensionId::from(number),
            update.into(),
        )
        .await?,
    ))
}

/// `GET /operator/organisations/{id}/queues/{queue_id}/agents`: the same, for the operator.
pub async fn operator_list(
    State(state): State<AppState>,
    CurrentOperator(_operator): CurrentOperator,
    Path((id, queue)): Path<(String, String)>,
) -> ApiResult<Json<Vec<AgentLogin>>> {
    let tenant = organisation_id(&id)?;
    tenants::get(&state.database, &tenant).await?;
    Ok(Json(
        queue_agents::list(&state.database, &tenant, &QueueId::from(queue)).await?,
    ))
}

/// `PUT /operator/organisations/{id}/queues/{queue_id}/agents/{number}`: the same, for the operator.
pub async fn operator_set(
    State(state): State<AppState>,
    CurrentOperator(operator): CurrentOperator,
    Path((id, queue, number)): Path<(String, String, String)>,
    ApiJson(update): ApiJson<AgentUpdate>,
) -> ApiResult<Json<AgentLogin>> {
    let tenant = organisation_id(&id)?;
    tenants::get(&state.database, &tenant).await?;
    Ok(Json(
        queue_agents::set(
            &state.database,
            Actor::Operator(&operator),
            &tenant,
            &QueueId::from(queue),
            &ExtensionId::from(number),
            update.into(),
        )
        .await?,
    ))
}
