//! Which agents are logged in to which queue.
//!
//! A queue's settings say who its members are and which of them log in (`dynamic`). Whether one of those is logged
//! in **now** is kept here, a row per queue and extension: it changes through the day, by the agent's own hand or
//! their desktop's, and must not be undone by an administrator saving the queue's settings meanwhile.
//!
//! The live directory reads it ([`logins`]), so every node's queue engine sees the same logins within the couple of
//! seconds its snapshot is good for. An agent who logs out during a call keeps the call and is offered no other.

use std::time::SystemTime;

use serde::Serialize;
use siphon_pbx_flow::ids::{ExtensionId, QueueId};
use siphon_pbx_flow::queue::{QueueMember, QueueSettings};
use tokio_postgres::GenericClient;

use crate::audit::Author;
use crate::db::Database;
use crate::error::{Error, Result, parse_stored};
use crate::{TenantId, is_uuid, time};

/// One of a queue's phones, and whether they are logged in. A queue's voice bots are not here: a bot never logs in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AgentLogin {
    pub extension: ExtensionId,
    /// Whether the member logs in at all. One who does not is always in the queue.
    pub dynamic: bool,
    pub logged_in: bool,
    /// Since when, for a member who logs in and is.
    pub logged_in_at: Option<jiff::Timestamp>,
}

impl AgentLogin {
    fn of(member: &QueueMember, since: Option<SystemTime>) -> Result<Option<Self>> {
        let Some(extension) = member.agent.extension() else {
            return Ok(None);
        };
        // A login left from when the member did log in says nothing of one who no longer does.
        let since = since.filter(|_| member.dynamic);
        Ok(Some(Self {
            extension: extension.clone(),
            dynamic: member.dynamic,
            logged_in: !member.dynamic || since.is_some(),
            logged_in_at: since.map(time::timestamp).transpose()?,
        }))
    }
}

/// The settings of `queue`, held against a change until the caller's transaction ends.
async fn settings(
    client: &impl GenericClient,
    tenant: &TenantId,
    queue: &QueueId,
) -> Result<QueueSettings> {
    if !is_uuid(queue.as_str()) {
        return Err(Error::NotFound("queue"));
    }
    let row = client
        .query_opt(
            "SELECT settings::text FROM queues
             WHERE tenant_id = $1::text::uuid AND id = $2::text::uuid FOR SHARE",
            &[&tenant.as_str(), &queue.as_str()],
        )
        .await?
        .ok_or(Error::NotFound("queue"))?;
    parse_stored("queue", row.get(0))
}

/// The phones of `queue`, in the order its settings list them, each with its login.
pub async fn list(
    database: &Database,
    tenant: &TenantId,
    queue: &QueueId,
) -> Result<Vec<AgentLogin>> {
    let mut connection = database.get().await?;
    let transaction = connection.transaction().await?;
    let settings = settings(&transaction, tenant, queue).await?;
    let since: std::collections::BTreeMap<String, SystemTime> = transaction
        .query(
            "SELECT extension, logged_in_at FROM queue_agents WHERE queue_id = $1::text::uuid",
            &[&queue.as_str()],
        )
        .await?
        .iter()
        .map(|row| (row.get(0), row.get(1)))
        .collect();
    transaction.commit().await?;
    let mut agents = Vec::new();
    for member in &settings.members {
        let login = member
            .agent
            .extension()
            .and_then(|extension| since.get(extension.as_str()).copied());
        agents.extend(AgentLogin::of(member, login)?);
    }
    Ok(agents)
}

/// Log `extension` in to `queue`, or out of it. Setting what it already is changes and records nothing, so the time
/// of a login is that of the first.
///
/// An extension that is not a member is not found, and logging out one who does not log in is a conflict: such a
/// member is always in the queue, and answering as if they had left would be untrue.
pub async fn set(
    database: &Database,
    by: impl Into<Author<'_>>,
    tenant: &TenantId,
    queue: &QueueId,
    extension: &ExtensionId,
    logged_in: bool,
) -> Result<AgentLogin> {
    let by: Author<'_> = by.into();
    let mut connection = database.get().await?;
    let transaction = connection.transaction().await?;
    let settings = settings(&transaction, tenant, queue).await?;
    let member = settings
        .members
        .iter()
        .find(|member| member.agent.extension() == Some(extension))
        .ok_or(Error::NotFound("agent"))?;
    if !member.dynamic {
        if logged_in {
            return AgentLogin::of(member, None)?.ok_or(Error::NotFound("agent"));
        }
        return Err(Error::Conflict(format!(
            "extension {extension} does not log in to this queue: it is always in it"
        )));
    }
    let keys: [&(dyn tokio_postgres::types::ToSql + Sync); 3] =
        [&tenant.as_str(), &queue.as_str(), &extension.as_str()];
    let changed = if logged_in {
        transaction
            .execute(
                "INSERT INTO queue_agents (tenant_id, queue_id, extension)
                 VALUES ($1::text::uuid, $2::text::uuid, $3) ON CONFLICT DO NOTHING",
                &keys,
            )
            .await?
    } else {
        transaction
            .execute(
                "DELETE FROM queue_agents
                 WHERE tenant_id = $1::text::uuid AND queue_id = $2::text::uuid AND extension = $3",
                &keys,
            )
            .await?
    };
    if changed > 0 {
        by.record(
            &transaction,
            tenant,
            if logged_in {
                "queue.agent_logged_in"
            } else {
                "queue.agent_logged_out"
            },
            &format!("{}: {extension}", settings.name),
        )
        .await?;
    }
    let since = transaction
        .query_opt(
            "SELECT logged_in_at FROM queue_agents
             WHERE tenant_id = $1::text::uuid AND queue_id = $2::text::uuid AND extension = $3",
            &keys,
        )
        .await?
        .map(|row| row.get(0));
    let login = AgentLogin::of(member, since)?.ok_or(Error::NotFound("agent"))?;
    transaction.commit().await?;
    Ok(login)
}

/// Every login of the organisation, for the directory its queues judge their agents by.
pub async fn logins(
    client: &impl GenericClient,
    tenant: &TenantId,
) -> Result<Vec<(QueueId, ExtensionId)>> {
    Ok(client
        .query(
            "SELECT queue_id::text, extension FROM queue_agents WHERE tenant_id = $1::text::uuid",
            &[&tenant.as_str()],
        )
        .await?
        .iter()
        .map(|row| {
            (
                QueueId::from(row.get::<_, String>(0)),
                ExtensionId::from(row.get::<_, String>(1)),
            )
        })
        .collect())
}

/// Forget the logins of `queue` whose member is gone from `settings` or no longer logs in, so that adding them
/// again later does not find them logged in.
pub(crate) async fn keep_members(
    client: &impl GenericClient,
    queue: &QueueId,
    settings: &QueueSettings,
) -> Result<()> {
    let kept: Vec<&str> = settings
        .members
        .iter()
        .filter(|member| member.dynamic)
        .filter_map(|member| member.agent.extension())
        .map(ExtensionId::as_str)
        .collect();
    client
        .execute(
            "DELETE FROM queue_agents WHERE queue_id = $1::text::uuid AND extension <> ALL($2)",
            &[&queue.as_str(), &kept],
        )
        .await?;
    Ok(())
}
