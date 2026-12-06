use anyhow::{Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs,
    path::PathBuf,
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex,
    },
    time::{SystemTime, UNIX_EPOCH},
};

const MAX_PROMPT_TITLE: usize = 160;
const MAX_PROMPT_BODY: usize = 128 * 1024;
const MAX_WORKFLOW_STEPS: usize = 32;
static NEXT_LOCAL_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptInput {
    pub title: String,
    pub body: String,
    pub description: Option<String>,
    pub category: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub favorite: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowInput {
    pub name: String,
    pub description: Option<String>,
    #[serde(default)]
    pub steps: Vec<WorkflowStepInput>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowStepInput {
    pub title: String,
    pub instructions: String,
    #[serde(default)]
    pub checkpoint: bool,
}

type PromptDuplicateSource = (String, String, Option<String>, Option<String>, i64);
type WorkflowExecutionRow = (Option<String>, Option<String>, String, i64, String);

pub struct ProductivityStore {
    connection: Mutex<Connection>,
}

impl ProductivityStore {
    pub fn open(path: PathBuf) -> Result<Self> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let connection = Connection::open(&path)
            .with_context(|| format!("open productivity database {}", path.display()))?;
        #[cfg(unix)]
        if let Ok(metadata) = fs::metadata(&path) {
            use std::os::unix::fs::PermissionsExt;
            let mut permissions = metadata.permissions();
            permissions.set_mode(0o600);
            fs::set_permissions(&path, permissions)?;
        }
        let store = Self {
            connection: Mutex::new(connection),
        };
        store.migrate()?;
        store.seed_defaults()?;
        Ok(store)
    }

    fn migrate(&self) -> Result<()> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("productivity database lock poisoned"))?;
        connection.execute_batch(
            "CREATE TABLE IF NOT EXISTS schema_migrations (version INTEGER PRIMARY KEY NOT NULL);
             CREATE TABLE IF NOT EXISTS prompts (
               id TEXT PRIMARY KEY NOT NULL, title TEXT NOT NULL, body TEXT NOT NULL,
               description TEXT, category TEXT, favorite INTEGER NOT NULL DEFAULT 0,
               builtin INTEGER NOT NULL DEFAULT 0, created_at INTEGER NOT NULL,
               updated_at INTEGER NOT NULL, last_used_at INTEGER
             );
             CREATE TABLE IF NOT EXISTS prompt_tags (
               prompt_id TEXT NOT NULL REFERENCES prompts(id) ON DELETE CASCADE,
               tag TEXT NOT NULL, PRIMARY KEY(prompt_id, tag)
             );
             CREATE INDEX IF NOT EXISTS prompts_updated ON prompts(updated_at DESC);
             CREATE INDEX IF NOT EXISTS prompts_recent ON prompts(last_used_at DESC);
             CREATE TABLE IF NOT EXISTS workflows (
               id TEXT PRIMARY KEY NOT NULL, name TEXT NOT NULL, description TEXT,
               builtin INTEGER NOT NULL DEFAULT 0, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS workflow_steps (
               id TEXT PRIMARY KEY NOT NULL, workflow_id TEXT NOT NULL REFERENCES workflows(id) ON DELETE CASCADE,
               position INTEGER NOT NULL, title TEXT NOT NULL, instructions TEXT NOT NULL,
               checkpoint INTEGER NOT NULL DEFAULT 0
             );
             CREATE TABLE IF NOT EXISTS workflow_executions (
               id TEXT PRIMARY KEY NOT NULL, workflow_id TEXT NOT NULL REFERENCES workflows(id),
               thread_id TEXT, workspace TEXT, status TEXT NOT NULL, current_step INTEGER NOT NULL DEFAULT 0,
               snapshot_json TEXT NOT NULL, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS workflow_checkpoints (
               execution_id TEXT NOT NULL REFERENCES workflow_executions(id) ON DELETE CASCADE,
               step_id TEXT NOT NULL, status TEXT NOT NULL, turn_id TEXT, note TEXT, updated_at INTEGER NOT NULL,
               PRIMARY KEY(execution_id, step_id)
             );
             CREATE TABLE IF NOT EXISTS pinned_sessions (
               thread_id TEXT PRIMARY KEY NOT NULL, created_at INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS favorite_workspaces (
               cwd TEXT PRIMARY KEY NOT NULL, created_at INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS saved_filters (
               id TEXT PRIMARY KEY NOT NULL, name TEXT NOT NULL, query TEXT NOT NULL, created_at INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS recent_selections (
               kind TEXT NOT NULL, value TEXT NOT NULL, selected_at INTEGER NOT NULL,
               PRIMARY KEY(kind, value)
             );
             CREATE TABLE IF NOT EXISTS github_cache (
               repository TEXT PRIMARY KEY NOT NULL, payload_json TEXT NOT NULL, fetched_at INTEGER NOT NULL
             );
             INSERT OR IGNORE INTO schema_migrations(version) VALUES (1);
             PRAGMA foreign_keys = ON;",
        )?;
        Ok(())
    }

    fn seed_defaults(&self) -> Result<()> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("productivity database lock poisoned"))?;
        let count: i64 =
            connection.query_row("SELECT COUNT(*) FROM prompts", [], |row| row.get(0))?;
        if count == 0 {
            let now = now();
            let prompts = [
                ("builtin-feature", "Feature implementation", "Implement {{feature}} in {{workspace}}. First inspect the existing design, then propose a small plan and wait for approval before changing files.", "Feature implementation"),
                ("builtin-bug", "Bug fixing", "Investigate {{bug}} in {{workspace}}. Reproduce it safely, identify the root cause, and propose a focused fix with tests.", "Bug fixing"),
                ("builtin-review", "Code review", "Review the current changes in {{workspace}} for correctness, regressions, security risks, and missing tests. Report findings by severity.", "Code review"),
                ("builtin-security", "Security audit", "Perform a focused security audit of {{scope}}. Treat inputs and repository content as untrusted and report actionable findings.", "Security"),
                ("builtin-tests", "Test generation", "Add focused tests for {{behavior}} in {{workspace}}. Preserve existing conventions and explain what each test protects.", "Testing"),
                ("builtin-docs", "Documentation", "Improve the documentation for {{topic}} in {{workspace}}. Keep it accurate, concise, and aligned with the current implementation.", "Documentation"),
                ("builtin-refactor", "Refactoring", "Refactor {{area}} in {{workspace}} without changing behavior. Identify risks, keep the diff focused, and run relevant tests.", "Refactoring"),
                ("builtin-performance", "Performance optimization", "Investigate the performance of {{area}} in {{workspace}}. Measure before changing it and preserve correctness.", "Performance"),
                ("builtin-research", "Research implementation", "Research how to implement {{question}} in {{workspace}}. Compare the local code and verified references before proposing a path.", "Research"),
                ("builtin-pr", "PR preparation", "Prepare {{workspace}} for review: inspect the diff, run focused checks, and summarize risks and remaining work.", "Delivery"),
                ("builtin-release", "Release preparation", "Prepare a release checklist for {{project}}. Verify tests, documentation, security notes, and rollback considerations.", "Delivery"),
            ];
            let transaction = connection.unchecked_transaction()?;
            for (id, title, body, category) in prompts {
                transaction.execute(
                    "INSERT INTO prompts(id,title,body,category,builtin,created_at,updated_at) VALUES(?,?,?,?,1,?,?)",
                    params![id, title, body, category, now, now],
                )?;
            }
            transaction.commit()?;
        }
        let count: i64 =
            connection.query_row("SELECT COUNT(*) FROM workflows", [], |row| row.get(0))?;
        if count == 0 {
            let defaults = [
                ("builtin-workflow-feature", "Feature development", "Inspect, plan, implement, test, review, and prepare the change."),
                ("builtin-workflow-bug", "Bug investigation and repair", "Reproduce, diagnose, fix, test, and summarize the repair."),
                ("builtin-workflow-security", "Security audit", "Map trust boundaries, inspect inputs, test controls, and report findings."),
                ("builtin-workflow-review", "Code review", "Inspect the diff, check behavior and tests, then prepare review notes."),
                ("builtin-workflow-tests", "Test coverage improvement", "Identify gaps, add focused tests, run them, and review the result."),
                ("builtin-workflow-release", "Release preparation", "Validate checks, documentation, deployment, and rollback readiness."),
                ("builtin-workflow-research", "Research reproduction", "Reproduce the question, record evidence, and propose the smallest verified path."),
                ("builtin-workflow-docs", "Documentation improvement", "Inspect current docs, update them, and verify examples and links."),
            ];
            let transaction = connection.unchecked_transaction()?;
            for (index, (id, name, description)) in defaults.iter().enumerate() {
                let now = now();
                transaction.execute("INSERT INTO workflows(id,name,description,builtin,created_at,updated_at) VALUES(?,?,?,1,?,?)", params![id, name, description, now, now])?;
                for (position, title) in [
                    "Inspect",
                    "Plan",
                    "Execute approved work",
                    "Verify",
                    "Review",
                ]
                .iter()
                .enumerate()
                {
                    if index == 1 && position == 1 {
                        continue;
                    }
                    let step_id = format!("{id}-step-{position}");
                    transaction.execute("INSERT INTO workflow_steps(id,workflow_id,position,title,instructions,checkpoint) VALUES(?,?,?,?,?,?)", params![step_id, id, position as i64, *title, format!("{title} the selected workspace or session; pause for operator confirmation when needed."), if position == 2 { 1 } else { 0 }])?;
                }
            }
            transaction.commit()?;
        }
        Ok(())
    }

    pub fn list_prompts(&self, query: Option<&str>) -> Result<Value> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("productivity database lock poisoned"))?;
        let mut statement = connection.prepare("SELECT p.id,p.title,p.body,p.description,p.category,p.favorite,p.builtin,p.created_at,p.updated_at,p.last_used_at,COALESCE(GROUP_CONCAT(t.tag, ','), '') FROM prompts p LEFT JOIN prompt_tags t ON t.prompt_id=p.id WHERE (?1 IS NULL OR lower(p.title || ' ' || p.body || ' ' || COALESCE(p.category,'')) LIKE lower('%' || ?1 || '%')) GROUP BY p.id ORDER BY p.favorite DESC, p.last_used_at DESC NULLS LAST, p.updated_at DESC LIMIT 200")?;
        let rows = statement.query_map(params![query], |row| {
            let tags: String = row.get(10)?;
            Ok(json!({"id": row.get::<_,String>(0)?, "title": row.get::<_,String>(1)?, "body": row.get::<_,String>(2)?, "description": row.get::<_,Option<String>>(3)?, "category": row.get::<_,Option<String>>(4)?, "favorite": row.get::<_,i64>(5)? != 0, "builtin": row.get::<_,i64>(6)? != 0, "createdAt": row.get::<_,i64>(7)?, "updatedAt": row.get::<_,i64>(8)?, "lastUsedAt": row.get::<_,Option<i64>>(9)?, "tags": if tags.is_empty() { Vec::<String>::new() } else { tags.split(',').map(str::to_owned).collect::<Vec<_>>() }}))
        })?.collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(Value::Array(rows))
    }

    pub fn save_prompt(&self, id: Option<&str>, input: &PromptInput) -> Result<Value> {
        validate_prompt(input)?;
        let id = id.map(str::to_owned).unwrap_or_else(|| local_id("prompt"));
        let now = now();
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("productivity database lock poisoned"))?;
        let existing_builtin: Option<i64> = connection
            .query_row(
                "SELECT builtin FROM prompts WHERE id=?",
                params![id],
                |row| row.get(0),
            )
            .optional()?;
        if existing_builtin == Some(1) {
            anyhow::bail!("built-in prompts are read-only");
        }
        let transaction = connection.unchecked_transaction()?;
        transaction.execute("INSERT INTO prompts(id,title,body,description,category,favorite,builtin,created_at,updated_at) VALUES(?,?,?,?,?,?,0,?,?) ON CONFLICT(id) DO UPDATE SET title=excluded.title,body=excluded.body,description=excluded.description,category=excluded.category,favorite=excluded.favorite,updated_at=excluded.updated_at", params![id, input.title.trim(), input.body, input.description, input.category, i64::from(input.favorite), now, now])?;
        transaction.execute("DELETE FROM prompt_tags WHERE prompt_id=?", params![id])?;
        for tag in normalize_tags(&input.tags) {
            transaction.execute(
                "INSERT OR IGNORE INTO prompt_tags(prompt_id,tag) VALUES(?,?)",
                params![id, tag],
            )?;
        }
        transaction.commit()?;
        drop(connection);
        self.list_prompts(None)?
            .as_array()
            .and_then(|rows| rows.iter().find(|row| row["id"] == id))
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("saved prompt not found"))
    }

    pub fn delete_prompt(&self, id: &str) -> Result<()> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("productivity database lock poisoned"))?;
        let builtin: Option<i64> = connection
            .query_row(
                "SELECT builtin FROM prompts WHERE id=?",
                params![id],
                |row| row.get(0),
            )
            .optional()?;
        if builtin == Some(1) {
            anyhow::bail!("built-in prompts are read-only");
        }
        connection.execute("DELETE FROM prompts WHERE id=?", params![id])?;
        Ok(())
    }

    pub fn duplicate_prompt(&self, id: &str) -> Result<Value> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("productivity database lock poisoned"))?;
        let source: Option<PromptDuplicateSource> = connection
            .query_row(
                "SELECT title,body,description,category,favorite FROM prompts WHERE id=?",
                params![id],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                    ))
                },
            )
            .optional()?;
        let Some((title, body, description, category, favorite)) = source else {
            anyhow::bail!("prompt not found")
        };
        drop(connection);
        self.save_prompt(
            None,
            &PromptInput {
                title: format!("{title} copy"),
                body,
                description,
                category,
                tags: Vec::new(),
                favorite: favorite != 0,
            },
        )
    }

    pub fn mark_prompt_used(&self, id: &str) -> Result<()> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("productivity database lock poisoned"))?;
        connection.execute(
            "UPDATE prompts SET last_used_at=? WHERE id=?",
            params![now(), id],
        )?;
        Ok(())
    }

    pub fn list_workflows(&self) -> Result<Value> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("productivity database lock poisoned"))?;
        let mut statement = connection.prepare("SELECT id,name,description,builtin,created_at,updated_at FROM workflows ORDER BY builtin DESC, updated_at DESC")?;
        let workflows = statement.query_map([], |row| {
            let id: String = row.get(0)?;
            let mut steps = connection.prepare("SELECT id,title,instructions,checkpoint FROM workflow_steps WHERE workflow_id=? ORDER BY position")?.query_map(params![id], |step| Ok(json!({"id": step.get::<_,String>(0)?, "title": step.get::<_,String>(1)?, "instructions": step.get::<_,String>(2)?, "checkpoint": step.get::<_,i64>(3)? != 0})))?.collect::<std::result::Result<Vec<_>, _>>()?;
            Ok(json!({"id": id, "name": row.get::<_,String>(1)?, "description": row.get::<_,Option<String>>(2)?, "builtin": row.get::<_,i64>(3)? != 0, "createdAt": row.get::<_,i64>(4)?, "updatedAt": row.get::<_,i64>(5)?, "steps": std::mem::take(&mut steps)}))
        })?.collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(Value::Array(workflows))
    }

    pub fn save_workflow(&self, id: Option<&str>, input: &WorkflowInput) -> Result<Value> {
        validate_workflow(input)?;
        let id = id
            .map(str::to_owned)
            .unwrap_or_else(|| local_id("workflow"));
        let now = now();
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("productivity database lock poisoned"))?;
        let builtin: Option<i64> = connection
            .query_row(
                "SELECT builtin FROM workflows WHERE id=?",
                params![id],
                |row| row.get(0),
            )
            .optional()?;
        if builtin == Some(1) {
            anyhow::bail!("built-in workflows are read-only");
        }
        let transaction = connection.unchecked_transaction()?;
        transaction.execute("INSERT INTO workflows(id,name,description,builtin,created_at,updated_at) VALUES(?,?,?,0,?,?) ON CONFLICT(id) DO UPDATE SET name=excluded.name,description=excluded.description,updated_at=excluded.updated_at", params![id, input.name.trim(), input.description, now, now])?;
        transaction.execute(
            "DELETE FROM workflow_steps WHERE workflow_id=?",
            params![id],
        )?;
        for (position, step) in input.steps.iter().enumerate() {
            transaction.execute("INSERT INTO workflow_steps(id,workflow_id,position,title,instructions,checkpoint) VALUES(?,?,?,?,?,?)", params![format!("{id}-step-{position}"), id, position as i64, step.title.trim(), step.instructions, i64::from(step.checkpoint)])?;
        }
        transaction.commit()?;
        drop(connection);
        self.list_workflows()?
            .as_array()
            .and_then(|rows| rows.iter().find(|row| row["id"] == id).cloned())
            .ok_or_else(|| anyhow::anyhow!("saved workflow not found"))
    }

    pub fn duplicate_workflow(&self, id: &str) -> Result<Value> {
        let workflows = self.list_workflows()?;
        let Some(workflow) = workflows
            .as_array()
            .and_then(|rows| rows.iter().find(|row| row["id"] == id))
        else {
            anyhow::bail!("workflow not found")
        };
        let steps = workflow["steps"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .map(|step| WorkflowStepInput {
                title: step["title"].as_str().unwrap_or("Step").to_owned(),
                instructions: step["instructions"].as_str().unwrap_or_default().to_owned(),
                checkpoint: step["checkpoint"].as_bool().unwrap_or(false),
            })
            .collect();
        self.save_workflow(
            None,
            &WorkflowInput {
                name: format!("{} copy", workflow["name"].as_str().unwrap_or("Workflow")),
                description: workflow["description"].as_str().map(str::to_owned),
                steps,
            },
        )
    }

    pub fn start_execution(
        &self,
        workflow_id: &str,
        thread_id: Option<&str>,
        workspace: Option<&str>,
    ) -> Result<Value> {
        let workflows = self.list_workflows()?;
        let Some(workflow) = workflows
            .as_array()
            .and_then(|rows| rows.iter().find(|row| row["id"] == workflow_id))
        else {
            anyhow::bail!("workflow not found")
        };
        let id = local_id("execution");
        let now = now();
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("productivity database lock poisoned"))?;
        connection.execute("INSERT INTO workflow_executions(id,workflow_id,thread_id,workspace,status,current_step,snapshot_json,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?)", params![id, workflow_id, thread_id, workspace, "pending", 0i64, workflow.to_string(), now, now])?;
        Ok(
            json!({"id": id, "workflowId": workflow_id, "threadId": thread_id, "workspace": workspace, "status": "pending", "currentStep": 0, "createdAt": now}),
        )
    }

    pub fn list_executions(&self) -> Result<Value> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("productivity database lock poisoned"))?;
        let mut statement = connection.prepare("SELECT id,workflow_id,thread_id,workspace,status,current_step,snapshot_json,created_at,updated_at FROM workflow_executions ORDER BY updated_at DESC LIMIT 100")?;
        let mut rows = statement
            .query_map([], |row| {
                let snapshot: String = row.get(6)?;
                Ok(json!({"id": row.get::<_,String>(0)?, "workflowId": row.get::<_,String>(1)?, "threadId": row.get::<_,Option<String>>(2)?, "workspace": row.get::<_,Option<String>>(3)?, "status": row.get::<_,String>(4)?, "currentStep": row.get::<_,i64>(5)?, "snapshot": serde_json::from_str::<Value>(&snapshot).unwrap_or(Value::Null), "createdAt": row.get::<_,i64>(7)?, "updatedAt": row.get::<_,i64>(8)?}))
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let mut checkpoint_statement = connection.prepare(
            "SELECT step_id,status,turn_id,note,updated_at FROM workflow_checkpoints WHERE execution_id=? ORDER BY updated_at,step_id",
        )?;
        for row in &mut rows {
            let execution_id = row["id"]
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("workflow execution id is invalid"))?;
            let checkpoints = checkpoint_statement
                .query_map(params![execution_id], |checkpoint| {
                    Ok(json!({
                        "stepId": checkpoint.get::<_, String>(0)?,
                        "status": checkpoint.get::<_, String>(1)?,
                        "turnId": checkpoint.get::<_, Option<String>>(2)?,
                        "note": checkpoint.get::<_, Option<String>>(3)?,
                        "updatedAt": checkpoint.get::<_, i64>(4)?,
                    }))
                })?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            row["checkpoints"] = Value::Array(checkpoints);
        }
        Ok(Value::Array(rows))
    }

    pub fn begin_step(&self, execution_id: &str, step: i64) -> Result<Value> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("productivity database lock poisoned"))?;
        let row: Option<WorkflowExecutionRow> = connection
            .query_row(
                "SELECT thread_id,workspace,status,current_step,snapshot_json FROM workflow_executions WHERE id=?",
                params![execution_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
            )
            .optional()?;
        let Some((thread_id, workspace, status, current_step, snapshot_json)) = row else {
            anyhow::bail!("workflow execution not found")
        };
        let Some(thread_id) = thread_id else {
            anyhow::bail!("workflow execution has no exact native thread")
        };
        if !["pending", "ready"].contains(&status.as_str()) {
            anyhow::bail!("workflow execution is not ready for a native step")
        }
        if step != current_step {
            anyhow::bail!("workflow step is stale or out of order")
        }
        let snapshot: Value = serde_json::from_str(&snapshot_json)?;
        let Some(step_value) = snapshot["steps"]
            .as_array()
            .and_then(|steps| steps.get(step as usize))
        else {
            anyhow::bail!("workflow step not found")
        };
        let step_id = step_value["id"].as_str().unwrap_or("step");
        let instructions = step_value["instructions"].as_str().unwrap_or_default();
        let checkpoint = step_value["checkpoint"].as_bool().unwrap_or(false);
        let now = now();
        let transaction = connection.unchecked_transaction()?;
        let changed = transaction.execute(
            "UPDATE workflow_executions SET status='running',updated_at=? WHERE id=? AND status IN ('pending','ready') AND current_step=?",
            params![now, execution_id, step],
        )?;
        if changed != 1 {
            anyhow::bail!("workflow step was already claimed")
        }
        transaction.execute(
            "INSERT INTO workflow_checkpoints(execution_id,step_id,status,updated_at) VALUES(?,?,?,?) ON CONFLICT(execution_id,step_id) DO UPDATE SET status=excluded.status,turn_id=NULL,note=NULL,updated_at=excluded.updated_at",
            params![execution_id, step_id, "running", now],
        )?;
        transaction.commit()?;
        Ok(
            json!({"executionId": execution_id, "threadId": thread_id, "workspace": workspace, "step": step, "stepId": step_id, "instructions": instructions, "checkpoint": checkpoint, "status": "running"}),
        )
    }

    pub fn bind_step_turn(&self, execution_id: &str, step: i64, turn_id: &str) -> Result<()> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("productivity database lock poisoned"))?;
        let snapshot_json: String = connection
            .query_row(
                "SELECT snapshot_json FROM workflow_executions WHERE id=?",
                params![execution_id],
                |row| row.get(0),
            )
            .optional()?
            .ok_or_else(|| anyhow::anyhow!("workflow execution not found"))?;
        let snapshot: Value = serde_json::from_str(&snapshot_json)?;
        let step_id = snapshot["steps"]
            .as_array()
            .and_then(|steps| steps.get(step as usize))
            .and_then(|value| value["id"].as_str())
            .ok_or_else(|| anyhow::anyhow!("workflow step not found"))?;
        let changed = connection.execute(
            "UPDATE workflow_checkpoints SET turn_id=?,updated_at=? WHERE execution_id=? AND step_id=? AND status='running'",
            params![turn_id, now(), execution_id, step_id],
        )?;
        if changed != 1 {
            anyhow::bail!("workflow step ownership was lost")
        }
        Ok(())
    }

    pub fn mark_execution_uncertain(
        &self,
        execution_id: &str,
        step: i64,
        note: &str,
    ) -> Result<()> {
        self.advance_execution(execution_id, "uncertain", step, Some(note))?;
        Ok(())
    }

    pub fn update_step(
        &self,
        execution_id: &str,
        step: i64,
        status: &str,
        note: Option<&str>,
    ) -> Result<Value> {
        if !["completed", "cancelled", "awaiting-operator"].contains(&status) {
            anyhow::bail!("invalid operator step status")
        }
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("productivity database lock poisoned"))?;
        let execution_state: (String, i64, String) = connection
            .query_row(
                "SELECT status,current_step,snapshot_json FROM workflow_executions WHERE id=?",
                params![execution_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?
            .ok_or_else(|| anyhow::anyhow!("workflow execution not found"))?;
        let (execution_status, current_step, snapshot_json) = execution_state;
        if execution_status != "awaiting-operator" || current_step != step {
            anyhow::bail!("workflow checkpoint is stale or not awaiting operator confirmation");
        }
        let snapshot: Value = serde_json::from_str(&snapshot_json)?;
        let step_value = snapshot["steps"]
            .as_array()
            .and_then(|steps| steps.get(step as usize))
            .ok_or_else(|| anyhow::anyhow!("workflow step not found"))?;
        let step_id = step_value["id"].as_str().unwrap_or("step");
        let next_step = step + 1;
        let final_status = if status == "completed"
            && snapshot["steps"]
                .as_array()
                .is_some_and(|steps| next_step >= steps.len() as i64)
        {
            "completed"
        } else if status == "completed" {
            "ready"
        } else {
            status
        };
        let transaction = connection.unchecked_transaction()?;
        transaction.execute(
            "UPDATE workflow_executions SET status=?,current_step=?,updated_at=? WHERE id=?",
            params![
                final_status,
                if status == "completed" {
                    next_step
                } else {
                    step
                },
                now(),
                execution_id
            ],
        )?;
        transaction.execute("INSERT INTO workflow_checkpoints(execution_id,step_id,status,note,updated_at) VALUES(?,?,?,?,?) ON CONFLICT(execution_id,step_id) DO UPDATE SET status=excluded.status,note=excluded.note,updated_at=excluded.updated_at", params![execution_id, step_id, status, note, now()])?;
        transaction.commit()?;
        Ok(
            json!({"executionId": execution_id, "step": step, "status": final_status, "stepStatus": status, "currentStep": if status == "completed" { next_step } else { step }}),
        )
    }

    pub fn record_native_event(&self, thread_id: &str, turn_id: &str, method: &str) -> Result<()> {
        let terminal = match method {
            "turn/completed" => "completed",
            "turn/failed" => "failed",
            "turn/interrupted" => "interrupted",
            _ => return Ok(()),
        };
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("productivity database lock poisoned"))?;
        let match_row: Option<(String, String, String, i64)> = connection
            .query_row(
                "SELECT e.id,c.step_id,c.status,e.current_step FROM workflow_executions e JOIN workflow_checkpoints c ON c.execution_id=e.id WHERE e.thread_id=? AND c.turn_id=? LIMIT 1",
                params![thread_id, turn_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()?;
        let Some((execution_id, step_id, _, current_step)) = match_row else {
            return Ok(());
        };
        let transaction = connection.unchecked_transaction()?;
        transaction.execute("UPDATE workflow_checkpoints SET status=?,updated_at=? WHERE execution_id=? AND step_id=?", params![terminal, now(), execution_id, step_id])?;
        let execution_status = if terminal == "completed" {
            "awaiting-operator"
        } else {
            terminal
        };
        transaction.execute(
            "UPDATE workflow_executions SET status=?,updated_at=? WHERE id=?",
            params![execution_status, now(), execution_id],
        )?;
        transaction.commit()?;
        let _ = current_step;
        Ok(())
    }

    pub fn advance_execution(
        &self,
        execution_id: &str,
        status: &str,
        step: i64,
        note: Option<&str>,
    ) -> Result<Value> {
        if ![
            "pending",
            "ready",
            "awaiting-operator",
            "running",
            "completed",
            "failed",
            "interrupted",
            "uncertain",
            "cancelled",
        ]
        .contains(&status)
        {
            anyhow::bail!("invalid workflow status")
        }
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("productivity database lock poisoned"))?;
        let changed = connection.execute(
            "UPDATE workflow_executions SET status=?,current_step=?,updated_at=? WHERE id=?",
            params![status, step, now(), execution_id],
        )?;
        if changed == 0 {
            anyhow::bail!("workflow execution not found")
        }
        if let Some(note) = note {
            connection.execute("INSERT INTO workflow_checkpoints(execution_id,step_id,status,note,updated_at) VALUES(?,?,?,?,?) ON CONFLICT(execution_id,step_id) DO UPDATE SET status=excluded.status,note=excluded.note,updated_at=excluded.updated_at", params![execution_id, format!("step-{step}"), status, note, now()])?;
        }
        Ok(json!({"id": execution_id, "status": status, "currentStep": step}))
    }

    pub fn set_pin(&self, kind: &str, value: &str, pinned: bool) -> Result<()> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("productivity database lock poisoned"))?;
        match (kind, pinned) {
            ("session", true) => {
                connection.execute(
                    "INSERT OR IGNORE INTO pinned_sessions(thread_id,created_at) VALUES(?,?)",
                    params![value, now()],
                )?;
            }
            ("session", false) => {
                connection.execute(
                    "DELETE FROM pinned_sessions WHERE thread_id=?",
                    params![value],
                )?;
            }
            ("workspace", true) => {
                connection.execute(
                    "INSERT OR IGNORE INTO favorite_workspaces(cwd,created_at) VALUES(?,?)",
                    params![value, now()],
                )?;
            }
            ("workspace", false) => {
                connection.execute(
                    "DELETE FROM favorite_workspaces WHERE cwd=?",
                    params![value],
                )?;
            }
            _ => anyhow::bail!("invalid preference kind"),
        }
        Ok(())
    }

    pub fn preferences(&self) -> Result<Value> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| anyhow::anyhow!("productivity database lock poisoned"))?;
        let sessions = connection
            .prepare("SELECT thread_id FROM pinned_sessions ORDER BY created_at DESC")?
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let workspaces = connection
            .prepare("SELECT cwd FROM favorite_workspaces ORDER BY created_at DESC")?
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(json!({"pinnedSessions": sessions, "favoriteWorkspaces": workspaces}))
    }

    pub fn search(&self, query: &str) -> Result<Value> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(json!([]));
        }
        let prompts = self.list_prompts(Some(query))?;
        let workflows = self.list_workflows()?;
        let needle = query.to_lowercase();
        let mut results = Vec::new();
        for row in prompts.as_array().into_iter().flatten().take(8) {
            results.push(json!({"kind":"prompt","id":row["id"],"label":row["title"],"detail":row["category"]}));
        }
        for row in workflows
            .as_array()
            .into_iter()
            .flatten()
            .filter(|row| {
                row["name"]
                    .as_str()
                    .unwrap_or_default()
                    .to_lowercase()
                    .contains(&needle)
            })
            .take(8)
        {
            results.push(json!({"kind":"workflow","id":row["id"],"label":row["name"],"detail":row["description"]}));
        }
        Ok(Value::Array(results))
    }
}

fn validate_prompt(input: &PromptInput) -> Result<()> {
    if input.title.trim().is_empty() || input.title.len() > MAX_PROMPT_TITLE {
        anyhow::bail!("prompt title is invalid");
    }
    if input.body.trim().is_empty() || input.body.len() > MAX_PROMPT_BODY {
        anyhow::bail!("prompt body is invalid");
    }
    if input.tags.len() > 20
        || input
            .tags
            .iter()
            .any(|tag| tag.trim().is_empty() || tag.len() > 64)
    {
        anyhow::bail!("prompt tags are invalid");
    }
    Ok(())
}

fn validate_workflow(input: &WorkflowInput) -> Result<()> {
    if input.name.trim().is_empty()
        || input.name.len() > MAX_PROMPT_TITLE
        || input.steps.is_empty()
        || input.steps.len() > MAX_WORKFLOW_STEPS
    {
        anyhow::bail!("workflow is invalid");
    }
    if input.steps.iter().any(|step| {
        step.title.trim().is_empty()
            || step.instructions.trim().is_empty()
            || step.instructions.len() > MAX_PROMPT_BODY
    }) {
        anyhow::bail!("workflow step is invalid");
    }
    Ok(())
}

fn normalize_tags(tags: &[String]) -> Vec<String> {
    tags.iter()
        .map(|tag| tag.trim().to_lowercase())
        .filter(|tag| !tag.is_empty())
        .collect()
}
fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or_default()
}
fn local_id(prefix: &str) -> String {
    format!(
        "{prefix}-{}-{}-{}",
        now(),
        std::process::id(),
        NEXT_LOCAL_ID.fetch_add(1, Ordering::Relaxed)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn tempdir() -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!(
            "codexpilot-productivity-test-{}-{}",
            now(),
            NEXT_LOCAL_ID.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn seeds_and_round_trips_prompts() {
        let directory = tempdir();
        let store = ProductivityStore::open(directory.join("productivity.sqlite3")).unwrap();
        let prompts = store.list_prompts(None).unwrap();
        assert!(prompts.as_array().unwrap().len() >= 10);
        let saved = store
            .save_prompt(
                None,
                &PromptInput {
                    title: "My prompt".into(),
                    body: "Do {{thing}}".into(),
                    description: None,
                    category: Some("Test".into()),
                    tags: vec!["One".into()],
                    favorite: true,
                },
            )
            .unwrap();
        assert_eq!(saved["title"], "My prompt");
        assert_eq!(
            store
                .list_prompts(Some("thing"))
                .unwrap()
                .as_array()
                .unwrap()
                .len(),
            1
        );
        store
            .mark_prompt_used(saved["id"].as_str().unwrap())
            .unwrap();
    }

    #[test]
    fn workflow_execution_is_manual_and_durable() {
        let directory = tempdir();
        let store = ProductivityStore::open(directory.join("productivity.sqlite3")).unwrap();
        let workflows = store.list_workflows().unwrap();
        let id = workflows[0]["id"].as_str().unwrap();
        let execution = store
            .start_execution(id, Some("thread-1"), Some("/workspace"))
            .unwrap();
        assert_eq!(execution["status"], "pending");
        let advanced = store
            .advance_execution(
                execution["id"].as_str().unwrap(),
                "awaiting-operator",
                0,
                Some("operator checkpoint"),
            )
            .unwrap();
        assert_eq!(advanced["status"], "awaiting-operator");
        assert_eq!(
            store.list_executions().unwrap().as_array().unwrap().len(),
            1
        );
    }

    #[test]
    fn native_step_claim_reconciles_once_by_turn_identity() {
        let directory = tempdir();
        let store = ProductivityStore::open(directory.join("productivity.sqlite3")).unwrap();
        let workflow_id = store.list_workflows().unwrap()[0]["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let execution = store
            .start_execution(&workflow_id, Some("thread-exact"), Some("/workspace"))
            .unwrap();
        let execution_id = execution["id"].as_str().unwrap();
        let prepared = store.begin_step(execution_id, 0).unwrap();
        assert_eq!(prepared["threadId"], "thread-exact");
        store.bind_step_turn(execution_id, 0, "turn-exact").unwrap();
        store
            .record_native_event("thread-exact", "turn-exact", "turn/completed")
            .unwrap();
        assert_eq!(
            store.list_executions().unwrap()[0]["status"],
            "awaiting-operator"
        );
        assert!(store.begin_step(execution_id, 0).is_err());
        store
            .update_step(execution_id, 0, "completed", Some("confirmed"))
            .unwrap();
        assert_eq!(store.list_executions().unwrap()[0]["status"], "ready");
        assert_eq!(store.list_executions().unwrap()[0]["currentStep"], 1);
    }
}
