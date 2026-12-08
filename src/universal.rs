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
        json_session(&connection, &id)?.context("created universal session disappeared")
    }

    pub fn session(&self, id: &str) -> Result<Option<Value>> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("universal store unavailable"))?;
        json_session(&connection, id)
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
            let mut statement = connection.prepare("SELECT id,instance_id,native_session_id,workspace,title,state,created_at,updated_at,archived_at FROM sessions WHERE (updated_at < ?1 OR (updated_at = ?1 AND id < ?2)) ORDER BY updated_at DESC,id DESC LIMIT ?3")?;
            let rows = statement
                .query_map(params![updated, id, limit], session_row)?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            rows
        } else {
            let mut statement = connection.prepare("SELECT id,instance_id,native_session_id,workspace,title,state,created_at,updated_at,archived_at FROM sessions ORDER BY updated_at DESC,id DESC LIMIT ?1")?;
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

    pub fn messages(&self, session_id: &str, after: i64, limit: usize) -> Result<Vec<Value>> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("universal store unavailable"))?;
        let mut statement = connection.prepare("SELECT id,turn_id,native_item_id,role,content_json,sequence,created_at FROM messages WHERE session_id=?1 AND sequence>?2 ORDER BY sequence LIMIT ?3")?;
        let rows = statement.query_map(params![session_id, after, limit.clamp(1, 500) as i64], |row| {
            let content: String = row.get(4)?;
            Ok(serde_json::json!({"id":row.get::<_,String>(0)?,"turnId":row.get::<_,Option<String>>(1)?,"nativeItemId":row.get::<_,Option<String>>(2)?,"role":row.get::<_,String>(3)?,"content":serde_json::from_str::<Value>(&content).unwrap_or(Value::Null),"sequence":row.get::<_,i64>(5)?,"createdAt":row.get::<_,i64>(6)?}))
        })?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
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

    pub fn add_permission(
        &self,
        session_id: &str,
        turn_id: &str,
        runtime_generation: &str,
        native_request_id: &Value,
        options: &Value,
        expires_at: i64,
    ) -> Result<Value> {
        let id = opaque_id()?;
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("universal store unavailable"))?;
        connection.execute(
            "INSERT INTO pending_permissions(id,session_id,turn_id,runtime_generation,native_request_id_json,options_json,state,created_at,expires_at) VALUES(?1,?2,?3,?4,?5,?6,'pending',?7,?8)",
            params![id, session_id, turn_id, runtime_generation, serde_json::to_string(native_request_id)?, serde_json::to_string(options)?, now(), expires_at],
        )?;
        connection.execute(
            "UPDATE turns SET state='awaiting_permission' WHERE id=?1 AND state='running'",
            params![turn_id],
        )?;
        Ok(
            serde_json::json!({"id":id,"sessionId":session_id,"turnId":turn_id,"runtimeGeneration":runtime_generation,"nativeRequestId":native_request_id,"options":options,"state":"pending","expiresAt":expires_at}),
        )
    }

    pub fn permissions(&self, session_id: &str) -> Result<Vec<Value>> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("universal store unavailable"))?;
        let mut statement = connection.prepare("SELECT id,turn_id,runtime_generation,native_request_id_json,options_json,state,created_at,expires_at FROM pending_permissions WHERE session_id=?1 ORDER BY created_at")?;
        let rows = statement.query_map(params![session_id], |row| {
            let request: String = row.get(3)?;
            let options: String = row.get(4)?;
            Ok(serde_json::json!({"id":row.get::<_,String>(0)?,"sessionId":session_id,"turnId":row.get::<_,String>(1)?,"runtimeGeneration":row.get::<_,String>(2)?,"nativeRequestId":serde_json::from_str::<Value>(&request).unwrap_or(Value::Null),"options":serde_json::from_str::<Value>(&options).unwrap_or(Value::Null),"state":row.get::<_,String>(5)?,"createdAt":row.get::<_,i64>(6)?,"expiresAt":row.get::<_,i64>(7)?}))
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
        let sequence: i64 = connection.query_row(
            "SELECT COALESCE(MAX(sequence),0)+1 FROM session_events WHERE session_id=?1",
            params![session_id],
            |row| row.get(0),
        )?;
        connection.execute("INSERT INTO session_events(session_id,sequence,turn_id,kind,payload_json,created_at) VALUES(?1,?2,?3,?4,?5,?6)", params![session_id, sequence, turn_id, kind, serde_json::to_string(payload)?, now()])?;
        Ok(sequence)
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
}

fn session_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    Ok(serde_json::json!({
        "id": row.get::<_, String>(0)?, "instanceId": row.get::<_, String>(1)?, "nativeSessionId": row.get::<_, String>(2)?,
        "workspace": row.get::<_, String>(3)?, "title": row.get::<_, Option<String>>(4)?, "state": row.get::<_, String>(5)?,
        "createdAt": row.get::<_, i64>(6)?, "updatedAt": row.get::<_, i64>(7)?, "archivedAt": row.get::<_, Option<i64>>(8)?
    }))
}

fn json_session(connection: &Connection, id: &str) -> Result<Option<Value>> {
    connection.query_row("SELECT id,instance_id,native_session_id,workspace,title,state,created_at,updated_at,archived_at FROM sessions WHERE id=?1", params![id], session_row).optional().map_err(Into::into)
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
}
