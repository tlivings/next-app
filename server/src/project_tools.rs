use super::*;
use gtd_core::{CloseProject, CreateProject, SetProjectArea};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Create {
    operation_id: String,
    name: String,
    area_id: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Rename {
    operation_id: String,
    project_id: String,
    expected: String,
    name: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Move {
    operation_id: String,
    project_id: String,
    expected_area_id: String,
    area_id: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Close {
    operation_id: String,
    project_id: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Reopen {
    operation_id: String,
    project_id: String,
    completion_id: String,
}

impl Server {
    async fn project_write(
        &self,
        tool: &'static str,
        project: String,
        write: LibraryWrite,
    ) -> CallToolResult {
        let reply = self.command(tool, move |commands, _| {
            let output = json!({"project_id":project,"next_read":{"tool":"list_projects","arguments":{}}});
            admission(output, commands.manage_project(write, now())?)
        }).await;
        if reply.is_error == Some(true)
            && let Some(mut error) = reply.structured_content.clone()
            && matches!(
                error["error"].as_str(),
                Some("Stale" | "Completed" | "OpenTasks" | "Missing" | "NameTaken")
            )
        {
            error["next_read"] = json!({"tool":"list_projects","arguments":{}});
            error["hint"] = "Review current projects and open tasks before deciding.".into();
            return CallToolResult::structured_error(error);
        }
        reply
    }
}

#[tool_router(router = library_writes, vis = "pub(super)")]
impl Server {
    #[tool(
        description = "Create a project, optionally in an existing area from list_projects. Returns its project_id."
    )]
    async fn create_project(&self, Parameters(a): Parameters<Create>) -> CallToolResult {
        let id = format!("agent-project-{}", a.operation_id);
        self.project_write(
            "create_project",
            id.clone(),
            LibraryWrite::CreateProject(CreateProject {
                id,
                operation_id: a.operation_id,
                name: a.name,
                area_id: a.area_id,
            }),
        )
        .await
    }

    #[tool(
        description = "Rename an open project. Supply its exact current name from list_projects as expected."
    )]
    async fn rename_project(&self, Parameters(a): Parameters<Rename>) -> CallToolResult {
        self.project_write(
            "rename_project",
            a.project_id.clone(),
            LibraryWrite::Manage(
                a.operation_id,
                Management::RenameProject {
                    project: a.project_id,
                    expected: a.expected,
                    name: a.name,
                },
            ),
        )
        .await
    }

    #[tool(
        description = "Change an open project's area. Use an empty string for no area in either field. Setting an area clears individual task areas in this project."
    )]
    async fn set_project_area(&self, Parameters(a): Parameters<Move>) -> CallToolResult {
        self.project_write(
            "set_project_area",
            a.project_id.clone(),
            LibraryWrite::SetProjectArea(SetProjectArea {
                operation_id: a.operation_id,
                project_id: a.project_id,
                expected: (!a.expected_area_id.is_empty()).then_some(a.expected_area_id),
                destination: (!a.area_id.is_empty()).then_some(a.area_id),
            }),
        )
        .await
    }

    #[tool(
        description = "Close a project with no open tasks. Project-scoped access pauses while closed."
    )]
    async fn close_project(&self, Parameters(a): Parameters<Close>) -> CallToolResult {
        self.project_write(
            "close_project",
            a.project_id.clone(),
            LibraryWrite::CloseProject(CloseProject {
                operation_id: a.operation_id,
                project_id: a.project_id,
            }),
        )
        .await
    }

    #[tool(
        description = "Reopen a completed project using its completion_id from list_projects. Completed tasks stay completed."
    )]
    async fn reopen_project(&self, Parameters(a): Parameters<Reopen>) -> CallToolResult {
        self.project_write(
            "reopen_project",
            a.project_id.clone(),
            LibraryWrite::Manage(
                a.operation_id,
                Management::ReopenProject {
                    project: a.project_id,
                    completion: a.completion_id,
                },
            ),
        )
        .await
    }
}
