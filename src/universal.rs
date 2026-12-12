use anyhow::{Context, Result};
use getrandom::fill as random_fill;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;
use std::{
    path::Path,
    sync::{Arc, Mutex},
};

#[derive(Clone)]
pub struct UniversalStore {
    connection: Arc<Mutex<Connection>>,
}

type PermissionRecord = (String, String, Value, Value, i64);

pub struct PermissionInput<'a> {
    pub session_id: &'a str,
    pub turn_id: &'a str,
    pub runtime_generation: &'a str,
    pub native_request_id: &'a Value,
    pub options: &'a Value,
    pub tool_call: &'a Value,
    pub expires_at: i64,
}

#[derive(Debug, PartialEq, Eq)]
pub enum TurnReservation {
    Created,
    Existing,
    PayloadConflict,
    ActiveConflict,
}

#[derive(Debug, PartialEq, Eq)]
pub enum SessionCreationReservation {
    Reserved(String),
    Existing(String),
    InProgress,
    Conflict,
}

#[derive(Debug, Clone)]
pub struct MessagePage {
    pub items: Vec<Value>,
    pub next_cursor: Option<i64>,
    pub older_cursor: Option<String>,
    pub has_older: bool,
}

impl UniversalStore {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let connection = Connection::open(path).context("open universal session database")?;
        connection.pragma_update(None, "journal_mode", "WAL")?;
        connection.pragma_update(None, "foreign_keys", "ON")?;
        connection.busy_timeout(std::time::Duration::from_secs(5))?;
        connection.execute_batch(
            "CREATE TABLE IF NOT EXISTS schema_migrations (
                version INTEGER PRIMARY KEY
            );
            CREATE TABLE IF NOT EXISTS agent_instances (
                instance_id TEXT PRIMARY KEY,
                provider_id TEXT NOT NULL,
                display_name TEXT NOT NULL,
                protocol TEXT NOT NULL,
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS sessions (
                id TEXT PRIMARY KEY,
                instance_id TEXT NOT NULL REFERENCES agent_instances(instance_id),
                native_session_id TEXT NOT NULL,
                workspace TEXT NOT NULL,
                title TEXT,
                state TEXT NOT NULL,
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL,
                archived_at INTEGER,
                UNIQUE(instance_id, native_session_id)
            );
            CREATE TABLE IF NOT EXISTS turns (
                id TEXT PRIMARY KEY,
                session_id TEXT NOT NULL REFERENCES sessions(id),
                client_request_id TEXT NOT NULL,
                native_turn_id TEXT,
                state TEXT NOT NULL,
                started_at INTEGER NOT NULL,
                finished_at INTEGER,
                UNIQUE(session_id, client_request_id)
            );
            CREATE TABLE IF NOT EXISTS messages (
                id TEXT PRIMARY KEY,
                session_id TEXT NOT NULL REFERENCES sessions(id),
                turn_id TEXT REFERENCES turns(id),
                native_item_id TEXT,
                role TEXT NOT NULL,
                content_json TEXT NOT NULL,
                sequence INTEGER NOT NULL,
                created_at INTEGER NOT NULL,
                UNIQUE(session_id, sequence)
            );
            CREATE TABLE IF NOT EXISTS session_events (
                session_id TEXT NOT NULL REFERENCES sessions(id),
                sequence INTEGER NOT NULL,
                turn_id TEXT,
                kind TEXT NOT NULL,
                payload_json TEXT NOT NULL,
                created_at INTEGER NOT NULL,
                PRIMARY KEY(session_id, sequence)
            );
            CREATE TABLE IF NOT EXISTS pending_permissions (
                id TEXT PRIMARY KEY,
                session_id TEXT NOT NULL REFERENCES sessions(id),
                turn_id TEXT NOT NULL REFERENCES turns(id),
                runtime_generation TEXT NOT NULL,
                native_request_id_json TEXT NOT NULL,
                options_json TEXT NOT NULL,
                state TEXT NOT NULL,
                created_at INTEGER NOT NULL,
                expires_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS sessions_updated ON sessions(updated_at DESC, id);
            CREATE INDEX IF NOT EXISTS messages_session_sequence ON messages(session_id, sequence);
            CREATE INDEX IF NOT EXISTS events_session_sequence ON session_events(session_id, sequence);
            CREATE INDEX IF NOT EXISTS permissions_session_state ON pending_permissions(session_id, state);",
        )?;
        connection.execute(
            "INSERT OR IGNORE INTO schema_migrations(version) VALUES(1)",
            [],
        )?;
        let version: i64 = connection.query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
            [],
            |row| row.get(0),
        )?;
        if version < 2 {
            connection.execute_batch(
                "BEGIN IMMEDIATE;
                 ALTER TABLE turns ADD COLUMN request_fingerprint TEXT NOT NULL DEFAULT '';
                 CREATE TABLE IF NOT EXISTS session_counters (
                     session_id TEXT PRIMARY KEY REFERENCES sessions(id),
                     next_sequence INTEGER NOT NULL
                 );
                 CREATE TABLE IF NOT EXISTS session_creation_operations (
                     operation_id TEXT PRIMARY KEY,
                     client_request_id TEXT NOT NULL UNIQUE,
                     instance_id TEXT NOT NULL,
                     workspace TEXT NOT NULL,
                     request_fingerprint TEXT NOT NULL,
                     state TEXT NOT NULL,
                     session_id TEXT,
                     created_at INTEGER NOT NULL,
                     updated_at INTEGER NOT NULL
                 );
                 INSERT OR IGNORE INTO session_counters(session_id,next_sequence)
                     SELECT id, COALESCE((SELECT MAX(sequence) + 1 FROM session_events WHERE session_id=sessions.id), 1)
                     FROM sessions;
                 CREATE UNIQUE INDEX IF NOT EXISTS turns_one_active_per_session
                     ON turns(session_id)
                     WHERE state IN ('queued','running','awaiting_permission','cancelling');
                 INSERT OR IGNORE INTO schema_migrations(version) VALUES(2);
                 COMMIT;",
            )?;
        }
        let version: i64 = connection.query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
            [],
            |row| row.get(0),
        )?;
        if version < 3 {
            connection.execute_batch(
                "BEGIN IMMEDIATE;
                 ALTER TABLE pending_permissions ADD COLUMN tool_call_json TEXT NOT NULL DEFAULT '{}';
                 INSERT OR IGNORE INTO schema_migrations(version) VALUES(3);
                 COMMIT;",
            )?;
        }
        Ok(Self {
            connection: Arc::new(Mutex::new(connection)),
        })
    }

    pub fn register_instance(
        &self,
        instance_id: &str,
        provider_id: &str,
        display_name: &str,
        protocol: &str,
    ) -> Result<()> {
        let now = now();
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("universal store unavailable"))?;
        connection.execute(
            "INSERT INTO agent_instances(instance_id,provider_id,display_name,protocol,created_at,updated_at)
             VALUES(?1,?2,?3,?4,?5,?5)
             ON CONFLICT(instance_id) DO UPDATE SET provider_id=excluded.provider_id, display_name=excluded.display_name, protocol=excluded.protocol, updated_at=excluded.updated_at",
            params![instance_id, provider_id, display_name, protocol, now],
        )?;
        Ok(())
    }

    pub fn create_session(
        &self,
        instance_id: &str,
        native_session_id: &str,
        workspace: &str,
    ) -> Result<Value> {
        let id = opaque_id()?;
        let now = now();
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("universal store unavailable"))?;
        connection.execute(
            "INSERT INTO sessions(id,instance_id,native_session_id,workspace,state,created_at,updated_at) VALUES(?1,?2,?3,?4,'idle',?5,?5)",
            params![id, instance_id, native_session_id, workspace, now],
        )?;
        connection.execute(
            "INSERT INTO session_counters(session_id,next_sequence) VALUES(?1,1)",
            params![id],
        )?;
        json_session(&connection, &id)?.context("created universal session disappeared")
    }

    pub fn reserve_session_creation(
        &self,
        client_request_id: &str,
        instance_id: &str,
        workspace: &str,
    ) -> Result<SessionCreationReservation> {
        let fingerprint = format!("{instance_id}\0{workspace}");
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("universal store unavailable"))?;
        let transaction = connection.unchecked_transaction()?;
        if let Some(existing) = transaction
            .query_row(
                "SELECT operation_id,instance_id,workspace,request_fingerprint,state,session_id FROM session_creation_operations WHERE client_request_id=?1",
                params![client_request_id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, String>(4)?,
                        row.get::<_, Option<String>>(5)?,
                    ))
                },
            )
            .optional()?
        {
            let (_, old_instance, old_workspace, old_fingerprint, state, session_id) = existing;
            let result = if old_instance != instance_id
                || old_workspace != workspace
                || old_fingerprint != fingerprint
            {
                SessionCreationReservation::Conflict
            } else if state == "completed" {
                session_id
                    .map(SessionCreationReservation::Existing)
                    .unwrap_or(SessionCreationReservation::Conflict)
            } else {
                SessionCreationReservation::InProgress
            };
            transaction.commit()?;
            return Ok(result);
        }
        let operation_id = opaque_id()?;
        let timestamp = now();
        transaction.execute(
            "INSERT INTO session_creation_operations(operation_id,client_request_id,instance_id,workspace,request_fingerprint,state,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,'reserved',?6,?6)",
            params![operation_id, client_request_id, instance_id, workspace, fingerprint, timestamp],
        )?;
        transaction.commit()?;
        Ok(SessionCreationReservation::Reserved(operation_id))
    }

    pub fn complete_session_creation(&self, operation_id: &str, session_id: &str) -> Result<bool> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("universal store unavailable"))?;
        let changed = connection.execute(
            "UPDATE session_creation_operations SET state='completed',session_id=?1,updated_at=?2 WHERE operation_id=?3 AND state='reserved'",
            params![session_id, now(), operation_id],
        )?;
        Ok(changed == 1)
    }

    pub fn fail_session_creation(&self, operation_id: &str) -> Result<bool> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("universal store unavailable"))?;
        let changed = connection.execute(
            "UPDATE session_creation_operations SET state='failed',updated_at=?1 WHERE operation_id=?2 AND state='reserved'",
            params![now(), operation_id],
        )?;
        Ok(changed == 1)
    }

    pub fn session(&self, id: &str) -> Result<Option<Value>> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("universal store unavailable"))?;
        json_session(&connection, id)
    }

    /// Reads the session shell, active turn, permissions, newest message page
    /// and event high-water mark under one SQLite read transaction. This keeps
    /// the browser's initial snapshot internally consistent while writers use
    /// the same WAL database.
    pub fn conversation_snapshot(&self, session_id: &str, limit: usize) -> Result<Option<Value>> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("universal store unavailable"))?;
        let transaction = connection.unchecked_transaction()?;
        let Some(session) = json_session(&transaction, session_id)? else {
            transaction.commit()?;
            return Ok(None);
        };
        let active_turn = active_turn_query(&transaction, session_id)?;
        let mut latest_turn = latest_turn_query(&transaction, session_id)?;
        if let Some(turn) = latest_turn
            .as_mut()
            .filter(|turn| turn["state"] == "failed")
        {
            let failure: Option<String> = transaction
                .query_row(
                    "SELECT payload_json FROM session_events WHERE session_id=?1 AND turn_id=?2 AND kind='turn.failed' ORDER BY sequence DESC LIMIT 1",
                    params![session_id, turn["id"].as_str()],
                    |row| row.get(0),
                )
                .optional()?;
            if let Some(failure) = failure {
                turn["failure"] = serde_json::from_str(&failure)?;
            }
        }
        let permissions = permissions_query(&transaction, session_id)?;
        let messages = message_page_query(&transaction, session_id, None, Some(i64::MAX), limit)?;
        let last_event_sequence: i64 = transaction
            .query_row(
                "SELECT COALESCE(next_sequence, 1) - 1 FROM session_counters WHERE session_id=?1",
                params![session_id],
                |row| row.get(0),
            )
            .optional()?
            .unwrap_or(0);
        transaction.commit()?;
        Ok(Some(serde_json::json!({
            "session": session,
            "activeTurn": active_turn,
            "latestTurn": latest_turn,
            "messages": messages.items,
            "olderCursor": messages.older_cursor,
            "hasOlder": messages.has_older,
            "pendingPermissions": permissions,
            "lastEventSequence": last_event_sequence
        })))
    }

    /// A managed ACP child is intentionally not restored implicitly after a
    /// process restart. Reconcile durable state before the HTTP server starts
    /// serving snapshots so the browser cannot mistake an old `idle` state for
    /// a live runtime. Active work is uncertain, and pending permissions fail
    /// closed while remaining durable for audit/history inspection.
    pub fn reconcile_after_restart(&self) -> Result<()> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("universal store unavailable"))?;
        let transaction = connection.unchecked_transaction()?;
        let managed_sessions = {
            let mut statement = transaction.prepare(
                "SELECT id FROM sessions WHERE instance_id <> 'local-daemon' AND state NOT IN ('closed','archived','disconnected','stored')",
            )?;
            let rows = statement
                .query_map([], |row| row.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            rows
        };
        let uncertain_turns = {
            let mut statement = transaction.prepare(
                "SELECT id,session_id FROM turns WHERE state IN ('queued','running','awaiting_permission','cancelling')",
            )?;
            let rows = statement
                .query_map([], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            rows
        };
        let current = now();
        for (turn_id, session_id) in &uncertain_turns {
            transaction.execute(
                "UPDATE turns SET state='unknown_outcome',finished_at=?1 WHERE id=?2 AND session_id=?3 AND state IN ('queued','running','awaiting_permission','cancelling')",
                params![current, turn_id, session_id],
            )?;
            let sequence = next_event_sequence(&transaction, session_id)?;
            transaction.execute(
                "INSERT INTO session_events(session_id,sequence,turn_id,kind,payload_json,created_at) VALUES(?1,?2,?3,'turn.unknown',?4,?5)",
                params![session_id, sequence, turn_id, serde_json::to_string(&serde_json::json!({"reason":"server_restart","state":"unknown_outcome"}))?, current],
            )?;
        }
        transaction.execute(
            "UPDATE pending_permissions SET state='expired' WHERE state='pending'",
            [],
        )?;
        for session_id in &managed_sessions {
            transaction.execute(
                "UPDATE sessions SET state='disconnected',updated_at=?1 WHERE id=?2 AND state NOT IN ('closed','archived','disconnected','stored')",
                params![current, session_id],
            )?;
            let sequence = next_event_sequence(&transaction, session_id)?;
            transaction.execute(
                "INSERT INTO session_events(session_id,sequence,kind,payload_json,created_at) VALUES(?1,?2,'session.updated',?3,?4)",
                params![session_id, sequence, serde_json::to_string(&serde_json::json!({"state":"disconnected","reason":"server_restart"}))?, current],
            )?;
        }
        transaction.commit()?;
        Ok(())
    }

    pub fn update_session_state(&self, id: &str, state: &str) -> Result<bool> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("universal store unavailable"))?;
        let changed = connection.execute(
            "UPDATE sessions SET state=?1,updated_at=?2,archived_at=CASE WHEN ?1='archived' THEN ?2 ELSE archived_at END WHERE id=?3",
            params![state, now(), id],
        )?;
        Ok(changed == 1)
    }

    pub fn list_sessions(&self, limit: usize, cursor: Option<&str>) -> Result<Vec<Value>> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("universal store unavailable"))?;
        let limit = limit.clamp(1, 100) as i64;
        let rows = if let Some(cursor) = cursor {
            let (updated, id): (i64, String) = cursor
                .split_once(':')
                .and_then(|(a, b)| Some((a.parse().ok()?, b.to_owned())))
                .context("invalid session cursor")?;
            let mut statement = connection.prepare("SELECT s.id,s.instance_id,i.provider_id,i.display_name,i.protocol,s.native_session_id,s.workspace,s.title,s.state,s.created_at,s.updated_at,s.archived_at FROM sessions s JOIN agent_instances i ON i.instance_id=s.instance_id WHERE (s.updated_at < ?1 OR (s.updated_at = ?1 AND s.id < ?2)) ORDER BY s.updated_at DESC,s.id DESC LIMIT ?3")?;
            let rows = statement
                .query_map(params![updated, id, limit], session_row)?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            rows
        } else {
            let mut statement = connection.prepare("SELECT s.id,s.instance_id,i.provider_id,i.display_name,i.protocol,s.native_session_id,s.workspace,s.title,s.state,s.created_at,s.updated_at,s.archived_at FROM sessions s JOIN agent_instances i ON i.instance_id=s.instance_id ORDER BY s.updated_at DESC,s.id DESC LIMIT ?1")?;
            let rows = statement
                .query_map(params![limit], session_row)?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            rows
        };
        Ok(rows)
    }

    pub fn create_turn(&self, session_id: &str, client_request_id: &str) -> Result<Value> {
        let id = opaque_id()?;
        let started = now();
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("universal store unavailable"))?;
        connection.execute("INSERT INTO turns(id,session_id,client_request_id,state,started_at) VALUES(?1,?2,?3,'running',?4)", params![id, session_id, client_request_id, started])?;
        Ok(
            serde_json::json!({"id": id, "sessionId": session_id, "clientRequestId": client_request_id, "state": "running", "startedAt": started}),
        )
    }

    pub fn reserve_turn(
        &self,
        session_id: &str,
        client_request_id: &str,
        request_fingerprint: &str,
        text: &str,
    ) -> Result<(TurnReservation, Value)> {
        let id = opaque_id()?;
        let started = now();
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("universal store unavailable"))?;
        let transaction = connection.unchecked_transaction()?;
        let session_state: Option<String> = transaction
            .query_row(
                "SELECT state FROM sessions WHERE id=?1",
                params![session_id],
                |row| row.get(0),
            )
            .optional()?;
        let Some(session_state) = session_state else {
            anyhow::bail!("session not found")
        };
        if matches!(
            session_state.as_str(),
            "closed" | "archived" | "unknown_outcome" | "failed"
        ) {
            anyhow::bail!("session is not available for a new turn")
        }
        if let Some(existing) = transaction
            .query_row(
                "SELECT id,client_request_id,request_fingerprint,state,started_at,finished_at,native_turn_id FROM turns WHERE session_id=?1 AND client_request_id=?2",
                params![session_id, client_request_id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, i64>(4)?,
                        row.get::<_, Option<i64>>(5)?,
                        row.get::<_, Option<String>>(6)?,
                    ))
                },
            )
            .optional()?
        {
            let (existing_id, request_id, fingerprint, state, started_at, finished_at, native_id) =
                existing;
            let reservation = if fingerprint == request_fingerprint {
                TurnReservation::Existing
            } else {
                TurnReservation::PayloadConflict
            };
            let value = serde_json::json!({
                "id": existing_id,
                "sessionId": session_id,
                "clientRequestId": request_id,
                "state": state,
                "startedAt": started_at,
                "finishedAt": finished_at,
                "nativeTurnId": native_id,
            });
            transaction.commit()?;
            return Ok((reservation, value));
        }
        let active: Option<String> = transaction
            .query_row(
                "SELECT id FROM turns WHERE session_id=?1 AND state IN ('queued','running','awaiting_permission','cancelling') LIMIT 1",
                params![session_id],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(active) = active {
            transaction.commit()?;
            return Ok((
                TurnReservation::ActiveConflict,
                serde_json::json!({"id": active, "sessionId": session_id}),
            ));
        }
        transaction.execute(
            "INSERT INTO turns(id,session_id,client_request_id,request_fingerprint,state,started_at) VALUES(?1,?2,?3,?4,'queued',?5)",
            params![id, session_id, client_request_id, request_fingerprint, started],
        )?;
        let message_id = opaque_id()?;
        let message_sequence: i64 = transaction.query_row(
            "SELECT COALESCE(MAX(sequence),0)+1 FROM messages WHERE session_id=?1",
            params![session_id],
            |row| row.get(0),
        )?;
        transaction.execute(
            "INSERT INTO messages(id,session_id,turn_id,role,content_json,sequence,created_at) VALUES(?1,?2,?3,'user',?4,?5,?6)",
            params![message_id, session_id, id, serde_json::to_string(&serde_json::json!({"type":"text","text":text}))?, message_sequence, started],
        )?;
        let event_sequence = next_event_sequence(&transaction, session_id)?;
        transaction.execute(
            "INSERT INTO session_events(session_id,sequence,turn_id,kind,payload_json,created_at) VALUES(?1,?2,?3,'turn.started',?4,?5)",
            params![session_id, event_sequence, id, serde_json::to_string(&serde_json::json!({"id":id,"sessionId":session_id,"clientRequestId":client_request_id,"state":"queued","startedAt":started}))?, started],
        )?;
        transaction.execute(
            "DELETE FROM session_events
             WHERE session_id=?1 AND sequence < ?2 - 10000
               AND kind <> 'permission.requested'",
            params![session_id, event_sequence],
        )?;
        transaction.commit()?;
        Ok((
            TurnReservation::Created,
            serde_json::json!({"id":id,"sessionId":session_id,"clientRequestId":client_request_id,"state":"queued","startedAt":started,"messageId":message_id,"eventSequence":event_sequence}),
        ))
    }

    pub fn turn(&self, session_id: &str, turn_id: &str) -> Result<Option<Value>> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("universal store unavailable"))?;
        connection
            .query_row(
                "SELECT id,session_id,client_request_id,state,started_at,finished_at,native_turn_id FROM turns WHERE id=?1 AND session_id=?2",
                params![turn_id, session_id],
                turn_value,
            )
            .optional()
            .map_err(Into::into)
    }

    pub fn active_turn(&self, session_id: &str) -> Result<Option<Value>> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("universal store unavailable"))?;
        connection
            .query_row(
                "SELECT id,session_id,client_request_id,state,started_at,finished_at,native_turn_id FROM turns WHERE session_id=?1 AND state IN ('queued','running','awaiting_permission','cancelling')",
                params![session_id],
                turn_value,
            )
            .optional()
            .map_err(Into::into)
    }

    pub fn session_runtime(&self, session_id: &str) -> Result<Option<(String, String, String)>> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("universal store unavailable"))?;
        connection.query_row(
            "SELECT i.provider_id,s.instance_id,s.native_session_id FROM sessions s JOIN agent_instances i ON i.instance_id=s.instance_id WHERE s.id=?1",
            params![session_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        ).optional().map_err(Into::into)
    }

    pub fn append_message(
        &self,
        session_id: &str,
        turn_id: Option<&str>,
        role: &str,
        content: &Value,
    ) -> Result<String> {
        let id = opaque_id()?;
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("universal store unavailable"))?;
        let sequence: i64 = connection.query_row(
            "SELECT COALESCE(MAX(sequence),0)+1 FROM messages WHERE session_id=?1",
            params![session_id],
            |row| row.get(0),
        )?;
        connection.execute("INSERT INTO messages(id,session_id,turn_id,role,content_json,sequence,created_at) VALUES(?1,?2,?3,?4,?5,?6,?7)", params![id, session_id, turn_id, role, serde_json::to_string(content)?, sequence, now()])?;
        Ok(id)
    }

    pub fn append_assistant_delta(
        &self,
        session_id: &str,
        turn_id: &str,
        native_item_id: &str,
        text: &str,
    ) -> Result<String> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("universal store unavailable"))?;
        let transaction = connection.unchecked_transaction()?;
        let existing: Option<(String, String)> = transaction
            .query_row(
                "SELECT id,content_json FROM messages WHERE session_id=?1 AND native_item_id=?2",
                params![session_id, native_item_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        if let Some((id, content)) = existing {
            let mut value: Value = serde_json::from_str(&content)
                .unwrap_or_else(|_| serde_json::json!({"type":"text","text":""}));
            let current = value["text"].as_str().unwrap_or_default().to_owned();
            value["text"] = Value::String(format!("{current}{text}"));
            transaction.execute(
                "UPDATE messages SET content_json=?1 WHERE id=?2 AND session_id=?3",
                params![serde_json::to_string(&value)?, id, session_id],
            )?;
            transaction.commit()?;
            return Ok(id);
        }
        let id = opaque_id()?;
        let sequence: i64 = transaction.query_row(
            "SELECT COALESCE(MAX(sequence),0)+1 FROM messages WHERE session_id=?1",
            params![session_id],
            |row| row.get(0),
        )?;
        transaction.execute(
            "INSERT INTO messages(id,session_id,turn_id,native_item_id,role,content_json,sequence,created_at) VALUES(?1,?2,?3,?4,'assistant',?5,?6,?7)",
            params![id, session_id, turn_id, native_item_id, serde_json::to_string(&serde_json::json!({"type":"text","text":text}))?, sequence, now()],
        )?;
        transaction.commit()?;
        Ok(id)
    }

    pub fn messages(&self, session_id: &str, after: i64, limit: usize) -> Result<Vec<Value>> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("universal store unavailable"))?;
        Ok(message_page_query(&connection, session_id, Some(after), None, limit)?.items)
    }

    pub fn message_page(
        &self,
        session_id: &str,
        after: Option<i64>,
        before: Option<&str>,
        limit: usize,
    ) -> Result<MessagePage> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("universal store unavailable"))?;
        let before = before.map(decode_message_cursor).transpose()?;
        message_page_query(&connection, session_id, after, before, limit)
    }

    pub fn update_turn(
        &self,
        turn_id: &str,
        state: &str,
        native_turn_id: Option<&str>,
    ) -> Result<()> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("universal store unavailable"))?;
        connection.execute("UPDATE turns SET state=?1,native_turn_id=COALESCE(?2,native_turn_id),finished_at=CASE WHEN ?1 IN ('completed','failed','cancelled','unknown_outcome') THEN ?3 ELSE finished_at END WHERE id=?4", params![state, native_turn_id, now(), turn_id])?;
        Ok(())
    }

    pub fn update_turn_scoped(
        &self,
        session_id: &str,
        turn_id: &str,
        state: &str,
        native_turn_id: Option<&str>,
    ) -> Result<bool> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("universal store unavailable"))?;
        let changed = connection.execute(
            "UPDATE turns SET state=?1,native_turn_id=COALESCE(?2,native_turn_id),finished_at=CASE WHEN ?1 IN ('completed','failed','cancelled','unknown_outcome') THEN ?3 ELSE finished_at END WHERE id=?4 AND session_id=?5",
            params![state, native_turn_id, now(), turn_id, session_id],
        )?;
        Ok(changed == 1)
    }

    pub fn transition_turn_to_cancelling(&self, session_id: &str, turn_id: &str) -> Result<bool> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("universal store unavailable"))?;
        let changed = connection.execute(
            "UPDATE turns SET state='cancelling' WHERE id=?1 AND session_id=?2 AND state IN ('queued','running','awaiting_permission')",
            params![turn_id, session_id],
        )?;
        Ok(changed == 1)
    }

    pub fn add_permission(&self, input: PermissionInput<'_>) -> Result<Value> {
        let id = opaque_id()?;
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("universal store unavailable"))?;
        connection.execute(
            "INSERT INTO pending_permissions(id,session_id,turn_id,runtime_generation,native_request_id_json,options_json,tool_call_json,state,created_at,expires_at) VALUES(?1,?2,?3,?4,?5,?6,?7,'pending',?8,?9)",
            params![id, input.session_id, input.turn_id, input.runtime_generation, serde_json::to_string(input.native_request_id)?, serde_json::to_string(input.options)?, serde_json::to_string(input.tool_call)?, now(), input.expires_at],
        )?;
        connection.execute(
            "UPDATE turns SET state='awaiting_permission' WHERE id=?1 AND state='running'",
            params![input.turn_id],
        )?;
        Ok(
            serde_json::json!({"id":id,"sessionId":input.session_id,"turnId":input.turn_id,"runtimeGeneration":input.runtime_generation,"nativeRequestId":input.native_request_id,"options":input.options,"toolCall":input.tool_call,"state":"pending","expiresAt":input.expires_at}),
        )
    }

    pub fn permissions(&self, session_id: &str) -> Result<Vec<Value>> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("universal store unavailable"))?;
        let mut statement = connection.prepare("SELECT id,turn_id,runtime_generation,native_request_id_json,options_json,tool_call_json,state,created_at,expires_at FROM pending_permissions WHERE session_id=?1 ORDER BY created_at")?;
        let rows = statement.query_map(params![session_id], |row| {
            let request: String = row.get(3)?;
            let options: String = row.get(4)?;
            let tool_call: String = row.get(5)?;
            Ok(serde_json::json!({"id":row.get::<_,String>(0)?,"sessionId":session_id,"turnId":row.get::<_,String>(1)?,"runtimeGeneration":row.get::<_,String>(2)?,"nativeRequestId":serde_json::from_str::<Value>(&request).unwrap_or(Value::Null),"options":serde_json::from_str::<Value>(&options).unwrap_or(Value::Null),"toolCall":serde_json::from_str::<Value>(&tool_call).unwrap_or(Value::Null),"state":row.get::<_,String>(6)?,"createdAt":row.get::<_,i64>(7)?,"expiresAt":row.get::<_,i64>(8)?}))
        })?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn consume_permission(
        &self,
        session_id: &str,
        permission_id: &str,
    ) -> Result<Option<PermissionRecord>> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("universal store unavailable"))?;
        let transaction = connection.unchecked_transaction()?;
        let row = transaction.query_row("SELECT turn_id,runtime_generation,native_request_id_json,options_json,expires_at FROM pending_permissions WHERE id=?1 AND session_id=?2 AND state='pending'", params![permission_id, session_id], |row| {
            let request: String = row.get(2)?;
            let options: String = row.get(3)?;
            Ok((row.get::<_,String>(0)?,row.get::<_,String>(1)?,serde_json::from_str::<Value>(&request).unwrap_or(Value::Null),serde_json::from_str::<Value>(&options).unwrap_or(Value::Null),row.get::<_,i64>(4)?))
        }).optional()?;
        if row.is_some() {
            transaction.execute("UPDATE pending_permissions SET state='consumed' WHERE id=?1 AND session_id=?2 AND state='pending'", params![permission_id, session_id])?;
        }
        transaction.commit()?;
        Ok(row)
    }

    pub fn resolve_permission(&self, session_id: &str, permission_id: &str) -> Result<bool> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("universal store unavailable"))?;
        Ok(connection.execute(
            "UPDATE pending_permissions SET state='resolved' WHERE id=?1 AND session_id=?2 AND state='consumed'",
            params![permission_id, session_id],
        )? == 1)
    }

    pub fn mark_permission_unknown(&self, session_id: &str, permission_id: &str) -> Result<bool> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("universal store unavailable"))?;
        Ok(connection.execute(
            "UPDATE pending_permissions SET state='unknown' WHERE id=?1 AND session_id=?2 AND state='consumed'",
            params![permission_id, session_id],
        )? == 1)
    }

    pub fn permission(
        &self,
        session_id: &str,
        permission_id: &str,
    ) -> Result<Option<PermissionRecord>> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("universal store unavailable"))?;
        connection
            .query_row("SELECT turn_id,runtime_generation,native_request_id_json,options_json,expires_at FROM pending_permissions WHERE id=?1 AND session_id=?2 AND state='pending'", params![permission_id, session_id], |row| {
                let request: String = row.get(2)?;
                let options: String = row.get(3)?;
                Ok((row.get::<_,String>(0)?,row.get::<_,String>(1)?,serde_json::from_str::<Value>(&request).unwrap_or(Value::Null),serde_json::from_str::<Value>(&options).unwrap_or(Value::Null),row.get::<_,i64>(4)?))
            })
            .optional()
            .map_err(Into::into)
    }

    pub fn append_event(
        &self,
        session_id: &str,
        turn_id: Option<&str>,
        kind: &str,
        payload: &Value,
    ) -> Result<i64> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("universal store unavailable"))?;
        let transaction = connection.unchecked_transaction()?;
        let sequence = next_event_sequence(&transaction, session_id)?;
        transaction.execute(
            "INSERT INTO session_events(session_id,sequence,turn_id,kind,payload_json,created_at) VALUES(?1,?2,?3,?4,?5,?6)",
            params![session_id, sequence, turn_id, kind, serde_json::to_string(payload)?, now()],
        )?;
        transaction.execute(
            "DELETE FROM session_events
             WHERE session_id=?1 AND sequence < ?2 - 10000
               AND kind <> 'permission.requested'",
            params![session_id, sequence],
        )?;
        transaction.commit()?;
        Ok(sequence)
    }

    pub fn last_event_sequence(&self, session_id: &str) -> Result<i64> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("universal store unavailable"))?;
        connection
            .query_row(
                "SELECT next_sequence - 1 FROM session_counters WHERE session_id=?1",
                params![session_id],
                |row| row.get(0),
            )
            .optional()
            .map(|value| value.unwrap_or(0))
            .map_err(Into::into)
    }

    pub fn events(&self, session_id: &str, after: i64, limit: usize) -> Result<Vec<Value>> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("universal store unavailable"))?;
        let mut statement = connection.prepare("SELECT sequence,turn_id,kind,payload_json,created_at FROM session_events WHERE session_id=?1 AND sequence>?2 ORDER BY sequence LIMIT ?3")?;
        let rows = statement.query_map(params![session_id, after, limit.clamp(1, 500) as i64], |row| {
            let payload: String = row.get(3)?;
            Ok(serde_json::json!({"schemaVersion":1,"sessionId":session_id,"turnId":row.get::<_,Option<String>>(1)?,"sequence":row.get::<_,i64>(0)?,"kind":row.get::<_,String>(2)?,"timestamp":row.get::<_,i64>(4)?,"payload":serde_json::from_str::<Value>(&payload).unwrap_or(Value::Null)}))
        })?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn event(&self, session_id: &str, sequence: i64) -> Result<Option<Value>> {
        Ok(self
            .events(session_id, sequence.saturating_sub(1), 1)?
            .into_iter()
            .next())
    }
}

fn message_page_query(
    connection: &Connection,
    session_id: &str,
    after: Option<i64>,
    before: Option<i64>,
    limit: usize,
) -> Result<MessagePage> {
    let limit = limit.clamp(1, 100) as i64;
    let mut statement;
    let mut rows;
    let mut descending = false;
    if let Some(before) = before {
        descending = true;
        statement = connection.prepare("SELECT id,turn_id,native_item_id,role,content_json,sequence,created_at FROM messages WHERE session_id=?1 AND sequence<?2 ORDER BY sequence DESC LIMIT ?3")?;
        rows = statement
            .query_map(params![session_id, before, limit + 1], message_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
    } else {
        let after = after.unwrap_or(0);
        statement = connection.prepare("SELECT id,turn_id,native_item_id,role,content_json,sequence,created_at FROM messages WHERE session_id=?1 AND sequence>?2 ORDER BY sequence ASC LIMIT ?3")?;
        rows = statement
            .query_map(params![session_id, after, limit + 1], message_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
    }
    let has_more = rows.len() > limit as usize;
    rows.truncate(limit as usize);
    if descending {
        rows.reverse();
    }
    let older_cursor = if descending && has_more {
        rows.first()
            .and_then(|row| row["sequence"].as_i64())
            .map(encode_message_cursor)
    } else if before.is_none() {
        let first_sequence = rows.first().and_then(|row| row["sequence"].as_i64());
        if has_more {
            first_sequence.map(encode_message_cursor)
        } else {
            None
        }
    } else {
        None
    };
    let next_cursor = if !descending && has_more {
        rows.last().and_then(|row| row["sequence"].as_i64())
    } else {
        None
    };
    let has_older = has_more || (before.is_some() && older_cursor.is_some());
    Ok(MessagePage {
        items: rows,
        next_cursor,
        older_cursor,
        has_older,
    })
}

fn message_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    let content: String = row.get(4)?;
    Ok(serde_json::json!({
        "id": row.get::<_, String>(0)?,
        "turnId": row.get::<_, Option<String>>(1)?,
        "nativeItemId": row.get::<_, Option<String>>(2)?,
        "role": row.get::<_, String>(3)?,
        "content": serde_json::from_str::<Value>(&content).unwrap_or(Value::Null),
        "sequence": row.get::<_, i64>(5)?,
        "createdAt": row.get::<_, i64>(6)?
    }))
}

fn active_turn_query(connection: &Connection, session_id: &str) -> Result<Option<Value>> {
    connection
        .query_row(
            "SELECT id,session_id,client_request_id,state,started_at,finished_at,native_turn_id FROM turns WHERE session_id=?1 AND state IN ('queued','running','awaiting_permission','cancelling')",
            params![session_id],
            turn_value,
        )
        .optional()
        .map_err(Into::into)
}

fn latest_turn_query(connection: &Connection, session_id: &str) -> Result<Option<Value>> {
    connection
        .query_row(
            "SELECT id,session_id,client_request_id,state,started_at,finished_at,native_turn_id FROM turns WHERE session_id=?1 ORDER BY started_at DESC,rowid DESC LIMIT 1",
            params![session_id],
            turn_value,
        )
        .optional()
        .map_err(Into::into)
}

fn permissions_query(connection: &Connection, session_id: &str) -> Result<Vec<Value>> {
    let mut statement = connection.prepare("SELECT p.id,p.turn_id,p.runtime_generation,p.native_request_id_json,p.options_json,p.tool_call_json,CASE WHEN p.state='pending' AND (p.expires_at<=?2 OR t.state NOT IN ('queued','running','awaiting_permission','cancelling')) THEN 'expired' ELSE p.state END,p.created_at,p.expires_at FROM pending_permissions p JOIN turns t ON t.id=p.turn_id AND t.session_id=p.session_id WHERE p.session_id=?1 ORDER BY p.created_at")?;
    let rows = statement
        .query_map(params![session_id, now()], |row| {
            let request: String = row.get(3)?;
            let options: String = row.get(4)?;
            let tool_call: String = row.get(5)?;
            Ok(serde_json::json!({
                "id": row.get::<_, String>(0)?,
                "sessionId": session_id,
                "turnId": row.get::<_, String>(1)?,
                "runtimeGeneration": row.get::<_, String>(2)?,
                "nativeRequestId": serde_json::from_str::<Value>(&request).unwrap_or(Value::Null),
                "options": serde_json::from_str::<Value>(&options).unwrap_or(Value::Null),
                "toolCall": serde_json::from_str::<Value>(&tool_call).unwrap_or(Value::Null),
                "state": row.get::<_, String>(6)?,
                "createdAt": row.get::<_, i64>(7)?,
                "expiresAt": row.get::<_, i64>(8)?
            }))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

fn encode_message_cursor(sequence: i64) -> String {
    format!("m{:x}", sequence)
}

fn decode_message_cursor(cursor: &str) -> Result<i64> {
    let value = cursor.strip_prefix('m').context("invalid message cursor")?;
    i64::from_str_radix(value, 16).context("invalid message cursor")
}

fn turn_value(row: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    Ok(serde_json::json!({
        "id": row.get::<_, String>(0)?,
        "sessionId": row.get::<_, String>(1)?,
        "clientRequestId": row.get::<_, String>(2)?,
        "state": row.get::<_, String>(3)?,
        "startedAt": row.get::<_, i64>(4)?,
        "finishedAt": row.get::<_, Option<i64>>(5)?,
        "nativeTurnId": row.get::<_, Option<String>>(6)?,
    }))
}

fn next_event_sequence(transaction: &rusqlite::Transaction<'_>, session_id: &str) -> Result<i64> {
    transaction.execute(
        "INSERT OR IGNORE INTO session_counters(session_id,next_sequence) VALUES(?1,1)",
        params![session_id],
    )?;
    let sequence: i64 = transaction.query_row(
        "SELECT next_sequence FROM session_counters WHERE session_id=?1",
        params![session_id],
        |row| row.get(0),
    )?;
    transaction.execute(
        "UPDATE session_counters SET next_sequence=next_sequence+1 WHERE session_id=?1",
        params![session_id],
    )?;
    Ok(sequence)
}

fn session_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    Ok(serde_json::json!({
        "id": row.get::<_, String>(0)?, "internalSessionId": row.get::<_, String>(0)?,
        "instanceId": row.get::<_, String>(1)?, "providerId": row.get::<_, String>(2)?,
        "displayName": row.get::<_, String>(3)?, "protocol": row.get::<_, String>(4)?,
        "nativeSessionId": row.get::<_, String>(5)?, "workspace": row.get::<_, String>(6)?,
        "title": row.get::<_, Option<String>>(7)?, "state": row.get::<_, String>(8)?,
        "createdAt": row.get::<_, i64>(9)?, "updatedAt": row.get::<_, i64>(10)?,
        "archivedAt": row.get::<_, Option<i64>>(11)?
    }))
}

fn json_session(connection: &Connection, id: &str) -> Result<Option<Value>> {
    connection.query_row("SELECT s.id,s.instance_id,i.provider_id,i.display_name,i.protocol,s.native_session_id,s.workspace,s.title,s.state,s.created_at,s.updated_at,s.archived_at FROM sessions s JOIN agent_instances i ON i.instance_id=s.instance_id WHERE s.id=?1", params![id], session_row).optional().map_err(Into::into)
}

fn opaque_id() -> Result<String> {
    let mut bytes = [0_u8; 24];
    random_fill(&mut bytes)?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_secs() as i64)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durable_session_identity_and_event_sequences() {
        let store = UniversalStore::open(":memory:").unwrap();
        store
            .register_instance("opencode-main", "opencode", "OpenCode", "acp")
            .unwrap();
        let session = store
            .create_session("opencode-main", "same-native-id", "/tmp/workspace")
            .unwrap();
        let id = session["id"].as_str().unwrap();
        assert_eq!(
            store.session(id).unwrap().unwrap()["nativeSessionId"],
            "same-native-id"
        );
        assert_eq!(
            store
                .append_event(id, None, "session.created", &serde_json::json!({}))
                .unwrap(),
            1
        );
        assert_eq!(
            store
                .append_event(id, None, "connection.changed", &serde_json::json!({}))
                .unwrap(),
            2
        );
    }

    #[test]
    fn turn_reservation_is_idempotent_and_single_active() {
        let store = UniversalStore::open(":memory:").unwrap();
        store
            .register_instance("fixture", "custom-acp", "Fixture", "acp")
            .unwrap();
        let session = store
            .create_session("fixture", "native", "/tmp/workspace")
            .unwrap();
        let id = session["id"].as_str().unwrap();
        let (first, turn) = store
            .reserve_turn(id, "request-1", "fingerprint-1", "hello")
            .unwrap();
        assert_eq!(first, TurnReservation::Created);
        let (repeat, same_turn) = store
            .reserve_turn(id, "request-1", "fingerprint-1", "hello")
            .unwrap();
        assert_eq!(repeat, TurnReservation::Existing);
        assert_eq!(same_turn["id"], turn["id"]);
        assert_eq!(
            store
                .reserve_turn(id, "request-1", "fingerprint-2", "different")
                .unwrap()
                .0,
            TurnReservation::PayloadConflict
        );
        assert_eq!(
            store
                .reserve_turn(id, "request-2", "fingerprint-2", "different")
                .unwrap()
                .0,
            TurnReservation::ActiveConflict
        );
    }

    #[test]
    fn snapshot_returns_newest_messages_and_opaque_backward_pages() {
        let store = UniversalStore::open(":memory:").unwrap();
        store
            .register_instance("fixture", "custom-acp", "Fixture", "acp")
            .unwrap();
        let session = store
            .create_session("fixture", "native", "/tmp/workspace")
            .unwrap();
        let id = session["id"].as_str().unwrap();
        for index in 0..550 {
            store
                .append_message(
                    id,
                    None,
                    "assistant",
                    &serde_json::json!({"type":"text","text":format!("message-{index}")}),
                )
                .unwrap();
        }
        let snapshot = store.conversation_snapshot(id, 100).unwrap().unwrap();
        assert_eq!(snapshot["messages"].as_array().unwrap().len(), 100);
        assert_eq!(snapshot["messages"][0]["content"]["text"], "message-450");
        assert_eq!(snapshot["messages"][99]["content"]["text"], "message-549");
        assert_eq!(snapshot["hasOlder"], true);
        let cursor = snapshot["olderCursor"].as_str().unwrap();
        assert!(cursor.starts_with('m'));
        let older = store.message_page(id, None, Some(cursor), 100).unwrap();
        assert_eq!(older.items.len(), 100);
        assert_eq!(older.items[0]["content"]["text"], "message-350");
        assert!(older.has_older);
    }
}
